//! Installing, updating and removing downloaded packages in the game's `src\system` folder.
//!
//! What was installed is recorded in `<system>\.sccmodmanager\state.json`: version, the files written,
//! files that were there before (backed up to `.sccmodmanager\backup\` and put back on removal) and
//! INI values changed (`set`), so removal undoes exactly what installing did.
//!
//! Rules that keep a setup working:
//! - an `.ini` that already exists is merged, never replaced: the player's values are kept;
//! - a mod that is switched off (`X.asi.disabled`) stays off when updated;
//! - the ASI loader is never overwritten by another package: if a package needs the loader's file
//!   name, the loader moves to version.dll;
//! - Fusion Fix and scc-lan-fix, which older managers installed, are removed before anything else
//!   is installed: the mods do their work now (`DROPPED`);
//! - nothing outside the system folder is written (archive paths are sanitised in `archive`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::archive;
use crate::catalog::{Item, Kind};
use crate::github::{glob, Asset, Release};
use crate::i18n::{tr, trf};
use crate::ini::{self, IniFile};

pub(crate) const STATE_DIR: &str = ".sccmodmanager";
const LOADER_DEFAULT: &str = "version.dll";
/// The catalog id of the Ultimate ASI Loader package.
pub const LOADER_ID: &str = "asi-loader";
const LOADER_MARKER: &str = "Ultimate-ASI-Loader";
const LOADER_NAMES: &[&str] = &["version.dll", "dinput8.dll", "winmm.dll", "dsound.dll", "d3d9.dll", "xinput1_3.dll"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SetUndo {
    pub file: String,
    pub section: String,
    pub key: String,
    pub old: String,
    pub new: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Installed {
    pub version: String,
    pub asset_id: u64,
    #[serde(default)]
    pub asset_updated: String,
    /// Paths relative to the system folder, `/`-separated.
    pub files: Vec<String>,
    #[serde(default)]
    pub backups: Vec<String>,
    #[serde(default)]
    pub sets: Vec<SetUndo>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct State {
    pub packages: BTreeMap<String, Installed>,
}

fn state_path(system: &Path) -> PathBuf {
    system.join(STATE_DIR).join("state.json")
}

fn rel(system: &Path, r: &str) -> PathBuf {
    let mut p = system.to_path_buf();
    p.extend(r.split('/'));
    p
}

impl State {
    /// For display: a missing or damaged file reads as empty.
    pub fn load(system: &Path) -> State {
        fs::read(state_path(system)).ok().and_then(|b| Self::parse(&b).ok()).unwrap_or_default()
    }

    fn parse(b: &[u8]) -> serde_json::Result<State> {
        serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b))
    }

    /// For changes: a damaged file is set aside as `state.json.bad` and reported, never read as
    /// empty (the next install would take the packages' own files for someone else's).
    fn read(system: &Path) -> Result<State, String> {
        let p = state_path(system);
        let b = match fs::read(&p) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // A failed attempt already set a damaged record aside. Retrying must not
                // mistake installed package files for foreign files and replace their backups.
                let bad = p.with_extension("json.bad");
                return match fs::read(&bad) {
                    Ok(b) => Self::parse(&b).map_err(|e| trf("{0} IS DAMAGED ({1})", &[&bad.display(), &e])),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
                    Err(e) => Err(trf("CAN'T READ {0}: {1}", &[&bad.display(), &e])),
                };
            }
            Err(e) => return Err(trf("CAN'T READ {0}: {1}", &[&format!("{STATE_DIR}\\state.json"), &e])),
        };
        Self::parse(&b).map_err(|e| match fs::rename(&p, p.with_extension("json.bad")) {
            Ok(()) => trf("{0} WAS DAMAGED ({1}): MOVED TO {2}", &[&format!("{STATE_DIR}\\state.json"), &e, &"state.json.bad"]),
            Err(_) => trf("{0} IS DAMAGED ({1})", &[&format!("{STATE_DIR}\\state.json"), &e]),
        })
    }

    fn save(&self, system: &Path) -> Result<(), String> {
        let p = state_path(system);
        fs::create_dir_all(p.parent().unwrap()).map_err(|e| trf("CAN'T WRITE {0}: {1}", &[&STATE_DIR, &e]))?;
        write_atomic(&p, &serde_json::to_vec_pretty(self).unwrap())
    }

    /// The package that installed `file` (switched on or off), if any.
    fn owner(&self, file: &str) -> Option<&str> {
        self.packages.iter().find(|(_, p)| p.files.iter().any(|f| same_file(f, file))).map(|(k, _)| k.as_str())
    }

    /// A package other than `me` that also installed `file`.
    fn other_owner(&self, file: &str, me: &str) -> Option<String> {
        self.packages.iter().find(|(k, p)| *k != me && p.files.iter().any(|f| same_file(f, file))).map(|(k, _)| k.clone())
    }
}

/// Whether `a` and `b` are one file, a mod's off switch (`X.asi.disabled`) aside.
fn same_file(a: &str, b: &str) -> bool {
    let on = |s: &str| {
        let l = s.to_ascii_lowercase();
        l.strip_suffix(".disabled").map(str::to_string).unwrap_or(l)
    };
    on(a) == on(b)
}

pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d).map_err(|e| trf("CAN'T CREATE {0}: {1}", &[&d.display(), &e]))?;
    }
    // A short name: a suffix on a long legal name could pass the 255-character limit.
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let tmp = path.with_file_name(format!("~sccmm{:x}-{}.tmp", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    fs::write(&tmp, data).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        trf("CAN'T WRITE {0}: {1}", &[&path.display(), &e])
    })?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        replace_error(path, &e)
    })
}

fn replace_error(path: &Path, e: &std::io::Error) -> String {
    match fs::metadata(path) {
        Ok(m) if m.is_dir() => trf("CAN'T REPLACE {0} ({1}): A FOLDER IS IN THE WAY", &[&path.display(), &e]),
        Ok(m) if m.permissions().readonly() => trf("CAN'T REPLACE {0} ({1}): IT IS READ-ONLY", &[&path.display(), &e]),
        _ => trf("CAN'T REPLACE {0} ({1}): IS THE GAME RUNNING?", &[&path.display(), &e]),
    }
}

/// Fails, with the reason, when the existing `path` can't be replaced. A read-only file a package
/// installed loses the flag first.
fn check_replace(path: &Path, ours: bool) -> Result<(), String> {
    if ours {
        clear_read_only(path);
    }
    if !path.exists() {
        return Ok(());
    }
    fs::OpenOptions::new().write(true).open(path).map(drop).map_err(|e| replace_error(path, &e))
}

fn clear_read_only(path: &Path) {
    if let Ok(m) = fs::metadata(path) {
        if m.is_file() && m.permissions().readonly() {
            let mut p = m.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            let _ = fs::set_permissions(path, p);
        }
    }
}

/// The INI at `path` if its values can be read back: not too big, not UTF-16, not CR-only lines.
fn readable_ini(path: &Path) -> Option<IniFile> {
    let f = IniFile::load(path).ok()?;
    let b = fs::read(path).ok()?;
    (!b.contains(&0) && (b.contains(&b'\n') || !b.contains(&b'\r'))).then_some(f)
}

/// Removes the folders above `path` left empty, never the system folder or its top folders.
fn prune(system: &Path, path: &Path) {
    let mut d = path.parent();
    while let Some(dir) = d {
        if !dir.starts_with(system) || dir == system || dir.parent() == Some(system) || fs::remove_dir(dir).is_err() {
            break;
        }
        d = dir.parent();
    }
}

/// What an install changed so far, put back if a later step fails.
struct Undo {
    system: PathBuf,
    dir: PathBuf,
    steps: Vec<Step>,
}

enum Step {
    /// `.0` was written; what it held before is at `.1`.
    Wrote(PathBuf, Option<PathBuf>),
    Moved(PathBuf, PathBuf),
    /// A backup made.
    Copied(PathBuf),
}

impl Undo {
    fn new(system: &Path) -> Undo {
        let dir = system.join(STATE_DIR).join("undo");
        let _ = fs::remove_dir_all(&dir);
        Undo { system: system.to_path_buf(), dir, steps: Vec::new() }
    }

    /// Keeps a copy of `path` (if it exists) before it is changed.
    fn keep(&mut self, path: &Path) -> Result<(), String> {
        let mut was = None;
        if path.is_file() {
            fs::create_dir_all(&self.dir).map_err(|e| trf("CAN'T WRITE {0}: {1}", &[&STATE_DIR, &e]))?;
            let s = self.dir.join(self.steps.len().to_string());
            fs::copy(path, &s).map_err(|e| trf("CAN'T BACK UP {0}: {1}", &[&path.display(), &e]))?;
            was = Some(s);
        }
        self.steps.push(Step::Wrote(path.to_path_buf(), was));
        Ok(())
    }

    fn write(&mut self, path: &Path, data: &[u8]) -> Result<(), String> {
        self.keep(path)?;
        write_atomic(path, data)
    }

    fn rename(&mut self, from: &Path, to: &Path) -> std::io::Result<()> {
        fs::rename(from, to)?;
        self.steps.push(Step::Moved(from.to_path_buf(), to.to_path_buf()));
        Ok(())
    }

    /// Puts everything back; returns the new files (relative) that couldn't be deleted.
    fn rollback(self) -> Vec<String> {
        let mut left = Vec::new();
        for s in self.steps.into_iter().rev() {
            match s {
                Step::Wrote(p, Some(was)) => {
                    let _ = fs::rename(&was, &p);
                }
                Step::Copied(p) => {
                    let _ = fs::remove_file(&p);
                    prune(&self.system, &p);
                }
                Step::Wrote(p, None) => match fs::remove_file(&p) {
                    Err(_) if fs::symlink_metadata(&p).is_ok() => {
                        if let Ok(r) = p.strip_prefix(&self.system) {
                            left.push(r.iter().map(|c| c.to_string_lossy()).collect::<Vec<_>>().join("/"));
                        }
                    }
                    _ => prune(&self.system, &p),
                },
                Step::Moved(from, to) => {
                    let _ = fs::rename(&to, &from);
                }
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
        left
    }

    fn done(self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn contains(hay: &[u8], needle: &str) -> bool {
    let a = needle.as_bytes();
    let w: Vec<u8> = needle.encode_utf16().flat_map(u16::to_le_bytes).collect();
    hay.windows(a.len()).any(|x| x == a) || hay.windows(w.len()).any(|x| x == w.as_slice())
}

/// File name (in the system folder) of the installed Ultimate ASI Loader.
pub fn loader(system: &Path) -> Option<&'static str> {
    LOADER_NAMES.iter().copied().find(|n| fs::read(system.join(n)).is_ok_and(|b| contains(&b, LOADER_MARKER)))
}

/// The first detect file present (and holding the marker, if one is given).
pub fn detect(system: &Path, item: &Item) -> Option<String> {
    item.detect.files.iter().find_map(|f| {
        let p = rel(system, f);
        let ok = match &item.detect.marker {
            Some(m) => has_marker(&p, m),
            None => p.is_file(),
        };
        ok.then(|| f.clone())
    })
}

/// Whether `p` holds `marker`. Runs every frame (update badge), so a file is only read again when
/// its modified time or size changes.
fn has_marker(p: &Path, marker: &str) -> bool {
    use std::collections::HashMap;
    use std::sync::Mutex;
    type Stamp = (Option<std::time::SystemTime>, u64);
    static SEEN: Mutex<Option<HashMap<(PathBuf, String), (Stamp, bool)>>> = Mutex::new(None);
    let Ok(md) = fs::metadata(p) else { return false };
    let stamp = (md.modified().ok(), md.len());
    let key = (p.to_path_buf(), marker.to_string());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let map = seen.get_or_insert_with(HashMap::new);
    if let Some((s, hit)) = map.get(&key) {
        if *s == stamp {
            return *hit;
        }
    }
    let hit = fs::read(p).is_ok_and(|b| contains(&b, marker));
    map.insert(key, (stamp, hit));
    hit
}

/// Where each archive file goes, by the item's rules (first matching rule wins).
fn map_files(item: &Item, files: Vec<archive::File>, loader_name: &str) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for f in files {
        let base = f.path.rsplit('/').next().unwrap_or(&f.path).to_string();
        let dest = item.files.iter().find_map(|r| {
            let to = r.to.replace("{loader}", loader_name);
            if r.from.ends_with('/') || r.from.is_empty() {
                let rest = f.path.strip_prefix(r.from.as_str()).or_else(|| {
                    f.path.to_ascii_lowercase().starts_with(&r.from.to_ascii_lowercase()).then(|| &f.path[r.from.len()..])
                })?;
                Some(format!("{to}{rest}"))
            } else if glob(&r.from, &f.path) {
                Some(if to.ends_with('/') { format!("{to}{base}") } else { to })
            } else {
                None
            }
        });
        if let Some(d) = dest.and_then(|d| archive::clean_path(&d)) {
            out.push((d, f.data));
        }
    }
    out
}

pub struct Outcome {
    pub summary: String,
}

/// Packages older managers installed whose work the mods do now. They have no row any more, so
/// `install` removes them first, the way the player would have: their files go, what they replaced
/// comes back and their INI changes are undone. The LAN fix goes first: it changed a value in
/// Fusion Fix's INI.
const DROPPED: &[(&str, &str, &str)] = &[("lan-fix", "LAN FIX", ""), ("fusionfix", "FUSION FIX", FUSION_FIX)];

/// Fusion Fix's ASI (file stem). Installed by hand it gets a CLASH tag in the mod list.
pub const FUSION_FIX: &str = "SplinterCellConviction.FusionFix";

fn remove_dropped(system: &Path) -> Result<Vec<String>, String> {
    let state = State::read(system)?;
    let mut done = Vec::new();
    for &(id, title, stem) in DROPPED {
        if !state.packages.contains_key(id) {
            continue;
        }
        // As a mod, so an ASI the player switched off (.asi.disabled) goes too.
        let item = Item {
            id: id.into(),
            kind: Kind::Mod { stem: stem.into(), hash: String::new(), server: false, experimental: false },
            title: title.into(),
            tip: "",
            repo: String::new(),
            tag: None,
            asset: String::new(),
            skip_asset: None,
            files: Vec::new(),
            set: Vec::new(),
            detect: Default::default(),
            keep: Vec::new(),
            obsolete: Vec::new(),
        };
        done.push(remove(system, &item)?);
    }
    Ok(done)
}

/// Installs (or updates to) `release` of `item` from the downloaded `bytes` of `asset`.
pub fn install(system: &Path, item: &Item, release: &Release, asset: &Asset, bytes: &[u8]) -> Result<Outcome, String> {
    let dropped = remove_dropped(system)?;
    let mut state = State::read(system)?;
    let files = archive::read(&asset.name, bytes)?;
    let current_loader = loader(system);
    let is_loader_pkg = item.id == LOADER_ID;
    let loader_name = current_loader.unwrap_or(LOADER_DEFAULT);
    let mapped = map_files(item, files, loader_name);
    if mapped.is_empty() {
        return Err(trf("{0}: NOTHING TO INSTALL IN {1}", &[&item.title, &asset.name]));
    }
    let mut seen = std::collections::HashSet::new();
    if let Some((d, _)) = mapped.iter().find(|(d, _)| !seen.insert(d.to_ascii_lowercase())) {
        return Err(trf("{0}: {1} IS IN {2} TWICE", &[&item.title, &d, &asset.name]));
    }
    let mut notes = Vec::new();
    let before = state.clone();
    let prev = state.packages.get(&item.id).cloned().unwrap_or_default();
    let mut rec = Installed {
        version: release.tag.clone(),
        asset_id: asset.id,
        asset_updated: asset.updated.clone(),
        files: Vec::new(),
        backups: prev.backups.clone(),
        sets: prev.sets.clone(),
    };
    // A step that fails puts back everything this attempt changed.
    let mut undo = Undo::new(system);
    let res = (|| -> Result<(), String> {
        // Keep the loader out of other packages' way.
        if let (false, Some(l)) = (is_loader_pkg, current_loader) {
            if mapped.iter().any(|(d, _)| d.eq_ignore_ascii_case(l)) {
                let alt = LOADER_NAMES.iter().find(|n| !n.eq_ignore_ascii_case(l) && !system.join(n).exists() && !mapped.iter().any(|(d, _)| d.eq_ignore_ascii_case(n)));
                let Some(alt) = alt else { return Err(trf("{0} IS YOUR ASI LOADER AND {1} NEEDS THAT NAME", &[&l, &item.title])) };
                undo.rename(&system.join(l), &system.join(alt)).map_err(|e| trf("CAN'T MOVE THE ASI LOADER: {0}", &[&e]))?;
                if let Some(p) = state.packages.get_mut(LOADER_ID) {
                    for f in p.files.iter_mut().filter(|f| f.eq_ignore_ascii_case(l)) {
                        *f = alt.to_string();
                    }
                }
                notes.push(trf("ASI LOADER MOVED TO {0}", &[&alt.to_uppercase()]));
            }
        }

        // Every target is checked before the first one is written.
        let mut plan = Vec::new();
        for (dest, data) in mapped {
            let mut target = dest.clone();
            // A mod switched off stays off.
            if matches!(item.kind, Kind::Mod { .. }) && dest.to_ascii_lowercase().ends_with(".asi") && rel(system, &format!("{dest}.disabled")).exists() {
                target = format!("{dest}.disabled");
            }
            // A mod from someone's GitHub never takes over another package's files.
            if item.id.starts_with("ext:") && state.other_owner(&target, &item.id).is_some() {
                return Err(trf("{0}: {1} BELONGS TO ANOTHER MOD", &[&item.title, &target]));
            }
            let path = rel(system, &target);
            if path.exists() && item.keep.iter().any(|k| glob(k, &target)) {
                continue; // the player's own file
            }
            let is_ini = target.to_ascii_lowercase().ends_with(".ini");
            let mut out = data;
            // Someone else's file (the game's own, or a manual install) is kept to put back later.
            let mut foreign = false;
            if path.exists() {
                let owned = state.owner(&target).is_some();
                if is_ini {
                    match readable_ini(&path) {
                        Some(old) if !out.is_empty() => out = ini::merge(&out, &old),
                        // Settings that can't be read, or an empty INI in the release: the player's file stays.
                        old => {
                            if old.is_none() {
                                notes.push(trf("{0} KEPT AS IT WAS", &[&target.rsplit('/').next().unwrap_or(&target).to_uppercase()]));
                            }
                            if prev.files.iter().any(|f| same_file(f, &target)) {
                                rec.files.push(target);
                            }
                            continue;
                        }
                    }
                } else {
                    foreign = !owned;
                }
                check_replace(&path, owned)?;
            }
            plan.push((target, path, out, foreign));
        }
        for (target, path, out, foreign) in plan {
            if foreign {
                let b = rel(&system.join(STATE_DIR).join("backup"), &target);
                if !b.exists() {
                    fs::create_dir_all(b.parent().unwrap()).map_err(|e| e.to_string())?;
                    undo.steps.push(Step::Copied(b.clone()));
                    fs::copy(&path, &b).map_err(|e| trf("CAN'T BACK UP {0}: {1}", &[&target, &e]))?;
                }
                if !rec.backups.iter().any(|f| f.eq_ignore_ascii_case(&target)) {
                    rec.backups.push(target.clone());
                }
            }
            undo.write(&path, &out)?;
            rec.files.push(target);
        }
        let retired = retire(system, &item.obsolete, &mut undo)?;
        if retired > 0 {
            notes.push(trf("{0} OLD FILES RETIRED", &[&retired]));
        }
        let exe = crate::game::read_exe_id(system);
        for s in item.set.iter().filter(|s| s.applies(exe)) {
            let path = rel(system, &s.file);
            let Ok(mut f) = IniFile::load(&path) else { continue };
            let Some(i) = f.entries.iter().position(|e| e.section.eq_ignore_ascii_case(&s.section) && e.key.eq_ignore_ascii_case(&s.key)) else { continue };
            if f.entries[i].value.trim() != s.value {
                let old = f.entries[i].value.clone();
                f.set(i, &s.value);
                undo.keep(&path)?;
                f.save().map_err(|e| trf("CAN'T EDIT {0}: {1}", &[&s.file, &e]))?;
                rec.sets.retain(|u| !(u.file == s.file && u.section == s.section && u.key == s.key));
                rec.sets.push(SetUndo { file: s.file.clone(), section: s.section.clone(), key: s.key.clone(), old, new: s.value.clone() });
                notes.push(format!("{} {} = {}", s.file.rsplit('/').next().unwrap_or(&s.file).to_uppercase(), s.key.to_uppercase(), s.value));
            }
        }
        state.packages.insert(item.id.clone(), rec.clone());
        state.save(system)
    })();
    if let Err(e) = res {
        let left = undo.rollback();
        if !left.is_empty() {
            // New files that couldn't be deleted are this package's, not someone else's, next time.
            let mut st = before;
            let p = st.packages.entry(item.id.clone()).or_insert(prev);
            p.files.extend(left.into_iter().filter(|f| !p.files.iter().any(|x| x.eq_ignore_ascii_case(f))).collect::<Vec<_>>());
            let _ = st.save(system);
        }
        return Err(e);
    }
    undo.done();
    // Files the previous version had and this one doesn't.
    for old in &prev.files {
        if !rec.files.iter().any(|f| f.eq_ignore_ascii_case(old)) && !old.to_ascii_lowercase().ends_with(".ini") && state.other_owner(old, &item.id).is_none() {
            let p = rel(system, old);
            if fs::remove_file(&p).is_ok() {
                prune(system, &p);
            }
        }
    }
    let mut summary = trf("{0} {1} INSTALLED", &[&item.title, &release.tag.to_uppercase()]);
    for n in notes.into_iter().chain(dropped) {
        summary.push_str(" · ");
        summary.push_str(&n);
    }
    Ok(Outcome { summary })
}

/// Moves files matching `globs` (relative to the system folder) to `.sccmodmanager\obsolete\`.
fn retire(system: &Path, globs: &[String], undo: &mut Undo) -> Result<usize, String> {
    let mut n = 0;
    for g in globs {
        let (dir, pat) = g.rsplit_once('/').unwrap_or(("", g.as_str()));
        let Ok(rd) = fs::read_dir(rel(system, dir)) else { continue };
        for e in rd.flatten() {
            let Ok(name) = e.file_name().into_string() else { continue };
            if !e.file_type().is_ok_and(|t| t.is_file()) || !glob(pat, &name) {
                continue;
            }
            let r = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
            let to = rel(&system.join(STATE_DIR).join("obsolete"), &r);
            fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
            let _ = fs::remove_file(&to);
            undo.rename(&e.path(), &to).map_err(|e| trf("CAN'T RETIRE {0} ({1}): IS THE GAME RUNNING?", &[&r, &e]))?;
            n += 1;
        }
    }
    Ok(n)
}

/// Removes a package: its files, puts back what it replaced, undoes its INI changes (unless the
/// player has changed that value since).
pub fn remove(system: &Path, item: &Item) -> Result<String, String> {
    let mut state = State::read(system)?;
    let Some(rec) = state.packages.remove(&item.id) else {
        return Err(trf("{0} WASN'T INSTALLED FROM HERE", &[&item.title]));
    };
    let mut undo = Undo::new(system);
    let mut emptied = Vec::new();
    let mut used_backups = Vec::new();
    let mut notes = Vec::new();
    let result = (|| -> Result<(), String> {
        // Keep every changed file until the new ownership record is safely on disk.
        for f in &rec.files {
            if item.keep.iter().any(|k| glob(k, f)) || state.other_owner(f, &item.id).is_some() {
                continue;
            }
            let mut targets = vec![rel(system, f)];
            if matches!(item.kind, Kind::Mod { .. }) {
                if f.to_ascii_lowercase().ends_with(".asi.disabled") {
                    targets.push(rel(system, &f[..f.len() - ".disabled".len()]));
                } else if f.to_ascii_lowercase().ends_with(".asi") {
                    targets.push(rel(system, &format!("{f}.disabled")));
                }
            }
            for p in targets {
                if p.is_file() {
                    clear_read_only(&p);
                    undo.keep(&p)?;
                    fs::remove_file(&p).map_err(|e| trf("CAN'T REMOVE {0} ({1}): IS THE GAME RUNNING?", &[&p.display(), &e]))?;
                }
                emptied.push(p);
            }
        }
        let backup_root = system.join(STATE_DIR).join("backup");
        for b in &rec.backups {
            if let Some(o) = state.other_owner(b, &item.id) {
                let p = state.packages.get_mut(&o).unwrap();
                if !p.backups.iter().any(|x| x.eq_ignore_ascii_case(b)) {
                    p.backups.push(b.clone());
                }
                continue;
            }
            let from = rel(&backup_root, b);
            let bytes = match fs::read(&from) {
                Ok(bytes) => bytes,
                // A deleted original cannot be recovered by retrying removal. Report it,
                // but let the player remove the package instead of trapping it in the UI.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    notes.push(trf("CAN'T READ {0}: {1}", &[&from.display(), &e]));
                    continue;
                }
                Err(e) => return Err(trf("CAN'T READ {0}: {1}", &[&from.display(), &e])),
            };
            undo.write(&rel(system, b), &bytes)?;
            used_backups.push(from);
        }
        for u in &rec.sets {
            let path = rel(system, &u.file);
            let mut f = match IniFile::load(&path) {
                Ok(f) => f,
                Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData) => continue,
                Err(e) => return Err(trf("CAN'T READ {0}: {1}", &[&u.file, &e])),
            };
            if let Some(i) = f.entries.iter().position(|e| e.section.eq_ignore_ascii_case(&u.section) && e.key.eq_ignore_ascii_case(&u.key)) {
                if f.entries[i].value.trim() == u.new {
                    f.set(i, &u.old);
                    undo.write(&path, &f.to_bytes())?;
                }
            }
        }
        state.save(system)
    })();
    if let Err(e) = result {
        undo.rollback();
        return Err(e);
    }
    undo.done();
    for p in used_backups {
        if fs::remove_file(&p).is_ok() {
            emptied.push(p);
        }
    }
    for p in &emptied {
        prune(system, p);
    }
    let mut summary = trf("{0} REMOVED", &[&item.title]);
    for note in notes {
        summary.push_str(" · ");
        summary.push_str(&note);
    }
    Ok(summary)
}

/// Replaces the running exe with `bytes` and starts the new one. The old exe is renamed (Windows
/// lets a running exe be renamed, not overwritten) and deleted on the next start.
pub fn self_update(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 2 || &bytes[..2] != b"MZ" {
        return Err(tr("THE DOWNLOAD IS NOT A PROGRAM").into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let old = exe.with_extension("exe.old");
    let new = exe.with_extension("exe.new");
    fs::write(&new, bytes).map_err(|e| trf("CAN'T SAVE THE UPDATE: {0}", &[&e]))?;
    let _ = fs::remove_file(&old);
    fs::rename(&exe, &old).map_err(|e| trf("CAN'T REPLACE THE PROGRAM: {0}", &[&e]))?;
    if let Err(e) = fs::rename(&new, &exe) {
        let _ = fs::rename(&old, &exe);
        return Err(trf("CAN'T REPLACE THE PROGRAM: {0}", &[&e]));
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::Command::new(&exe).args(args).spawn().map_err(|e| trf("UPDATED, BUT CAN'T RESTART: {0}", &[&e]))?;
    Ok(())
}

/// Deletes the exe left behind by a self-update.
pub fn clean_after_update() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = discard_old_exe(exe.with_extension("exe.old"));
    }
}

/// The replacement can start before its parent exits. Retry a locked image without delaying UI.
fn discard_old_exe(path: PathBuf) -> Option<std::thread::JoinHandle<()>> {
    let locked = |e: &std::io::Error| matches!(e.raw_os_error(), Some(5 | 32 | 33));
    let error = fs::remove_file(&path).err()?;
    if !locked(&error) { return None; }
    Some(std::thread::spawn(move || {
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            match fs::remove_file(&path) {
                Ok(()) => break,
                Err(e) if locked(&e) => {}
                Err(_) => break,
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Catalog, ModInfo};

    #[test]
    fn old_executable_is_removed_after_its_process_releases_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tmp("old-exe-cleanup");
        let old = dir.join("manager.exe.old");
        fs::write(&old, b"previous manager").unwrap();
        let image = fs::OpenOptions::new().read(true).share_mode(3).open(&old).unwrap();
        let cleanup = discard_old_exe(old.clone()).expect("locked image should retry in background");
        assert!(old.exists(), "startup must return while the parent still holds its image");
        drop(image);
        cleanup.join().unwrap();
        assert!(!old.exists());
        assert!(discard_old_exe(old).is_none(), "no work when already gone");
        fs::remove_dir_all(dir).unwrap();
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sccmm-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("scripts")).unwrap();
        d
    }

    fn release(tag: &str, asset: &str, id: u64) -> (Release, Asset) {
        let a = Asset { id, name: asset.into(), size: 0, url: String::new(), browser: String::new(), updated: String::new() };
        (Release { tag: tag.into(), date: String::new(), prerelease: false, assets: vec![a.clone()] }, a)
    }

    fn mod_item(stem: &str) -> Item {
        let info = ModInfo { stem: stem.into(), title: stem.to_uppercase(), tip: String::new(), server: false, hash: String::new(), experimental: false, repo: String::new(), tr: Default::default() };
        Catalog::builtin().items(&[info], &[]).into_iter().find(|i| i.id == format!("mod:{stem}")).unwrap()
    }

    fn put(sys: &Path, item: &Item, tag: &str, files: &[(&str, &[u8])]) -> Result<Outcome, String> {
        let (r, a) = release(tag, &format!("{}.zip", item.id.trim_start_matches("mod:")), 1);
        install(sys, item, &r, &a, &crate::archive::tests::zip(files))
    }

    fn read(sys: &Path, f: &str) -> Option<String> {
        fs::read(sys.join(f)).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    #[test]
    fn source_mods_keep_off_other_mods_files() {
        let sys = tmp("extfiles");
        let ours = mod_item("ConvictionC");
        put(&sys, &ours, "v1", &[("ConvictionC.asi", b"MZ ours")]).unwrap();
        let info = ModInfo { stem: "ConvictionE".into(), title: "E".into(), tip: String::new(), server: false, hash: String::new(), experimental: false, repo: String::new(), tr: Default::default() };
        let found = crate::catalog::Found { repo: "someone/scc-e".into(), info };
        let ext = Catalog::builtin().items(&[], &[found]).into_iter().find(|i| i.id.starts_with("ext:")).unwrap();
        let (r, a) = release("v1", "ConvictionE.zip", 2);
        let before = fs::read(state_path(&sys)).unwrap();
        let Err(err) = install(&sys, &ext, &r, &a, &crate::archive::tests::zip(&[("ConvictionE.asi", b"MZ e"), ("ConvictionC.asi", b"MZ theirs")])) else { panic!("took another mod's file") };
        assert!(err.contains("ConvictionC.asi"), "{err}");
        assert_eq!(read(&sys, "scripts/ConvictionC.asi").as_deref(), Some("MZ ours"));
        assert!(!sys.join("scripts/ConvictionE.asi").exists());
        assert_eq!(fs::read(state_path(&sys)).unwrap(), before);
        install(&sys, &ext, &r, &a, &crate::archive::tests::zip(&[("ConvictionE.asi", b"MZ e")])).unwrap();
        assert_eq!(read(&sys, "scripts/ConvictionE.asi").as_deref(), Some("MZ e"));
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn damaged_state_is_set_aside() {
        let sys = tmp("badstate");
        let item = mod_item("ConvictionC");
        put(&sys, &item, "v1", &[("ConvictionC.asi", b"MZ v1")]).unwrap();
        let p = state_path(&sys);
        let good = fs::read(&p).unwrap();
        fs::write(&p, [b"\xEF\xBB\xBF".as_slice(), &good].concat()).unwrap();
        put(&sys, &item, "v2", &[("ConvictionC.asi", b"MZ v2")]).unwrap();
        assert!(State::load(&sys).packages[&item.id].backups.is_empty(), "a BOM is fine");
        let good = fs::read(&p).unwrap();
        fs::write(&p, &good[..good.len() / 2]).unwrap();
        let e = put(&sys, &item, "v3", &[("ConvictionC.asi", b"MZ v3")]).err().unwrap();
        assert!(e.contains("state.json.bad"), "{e}");
        assert!(!p.exists() && p.with_extension("json.bad").exists());
        let damaged = fs::read(p.with_extension("json.bad")).unwrap();
        assert!(put(&sys, &item, "v3", &[("ConvictionC.asi", b"MZ v3")]).is_err());
        assert!(remove(&sys, &item).is_err());
        assert_eq!(fs::read(p.with_extension("json.bad")).unwrap(), damaged);
        assert_eq!(read(&sys, "scripts/ConvictionC.asi").as_deref(), Some("MZ v2"));
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn switched_off_mod_is_not_foreign_on_update() {
        let sys = tmp("toggle");
        let item = mod_item("ConvictionX");
        let (on, off) = ("scripts/ConvictionX.asi", "scripts/ConvictionX.asi.disabled");
        for (n, v) in ["v1", "v2", "v3", "v4"].into_iter().enumerate() {
            put(&sys, &item, v, &[("ConvictionX.asi", format!("MZ {v}").as_bytes())]).unwrap();
            assert!(State::load(&sys).packages[&item.id].backups.is_empty(), "{v}");
            let (from, to) = if n % 2 == 0 { (on, off) } else { (off, on) };
            fs::rename(sys.join(from), sys.join(to)).unwrap();
        }
        remove(&sys, &item).unwrap();
        assert!(!sys.join(on).exists() && !sys.join(off).exists());
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn duplicate_paths_are_refused() {
        let sys = tmp("dup");
        let item = mod_item("ConvictionD");
        for second in ["Dup.dll", "dup.DLL"] {
            let e = put(&sys, &item, "v1", &[("Dup.dll", b"first"), (second, b"second"), ("ConvictionD.asi", b"MZ")]).err().unwrap();
            assert!(e.contains("TWICE"), "{e}");
            assert!(!sys.join("scripts/Dup.dll").exists() && !state_path(&sys).exists());
        }
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn shared_file_survives_until_the_last_package_goes() {
        let (a, b) = (mod_item("ConvictionA"), mod_item("ConvictionB"));
        for a_first in [true, false] {
            let sys = tmp(&format!("shared-{a_first}"));
            fs::write(sys.join("scripts/shared.dll"), b"ORIGINAL").unwrap();
            put(&sys, &a, "v1", &[("ConvictionA.asi", b"MZ"), ("shared.dll", b"FROM A")]).unwrap();
            put(&sys, &b, "v1", &[("ConvictionB.asi", b"MZ"), ("shared.dll", b"FROM B")]).unwrap();
            let (first, second) = if a_first { (&a, &b) } else { (&b, &a) };
            remove(&sys, first).unwrap();
            assert_eq!(read(&sys, "scripts/shared.dll").as_deref(), Some("FROM B"));
            remove(&sys, second).unwrap();
            assert_eq!(read(&sys, "scripts/shared.dll").as_deref(), Some("ORIGINAL"));
            let _ = fs::remove_dir_all(&sys);
        }
        // An update that drops the file leaves it to the other package.
        let sys = tmp("shared-drop");
        put(&sys, &a, "v1", &[("ConvictionA.asi", b"MZ"), ("shared.dll", b"FROM A")]).unwrap();
        put(&sys, &b, "v1", &[("ConvictionB.asi", b"MZ"), ("shared.dll", b"FROM B")]).unwrap();
        put(&sys, &a, "v2", &[("ConvictionA.asi", b"MZ")]).unwrap();
        assert_eq!(read(&sys, "scripts/shared.dll").as_deref(), Some("FROM B"));
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn atomic_write_names_and_errors() {
        let sys = tmp("atomic");
        let long = sys.join(format!("{}.txt", "a".repeat(251)));
        write_atomic(&long, b"x").unwrap();
        assert_eq!(fs::read(&long).unwrap(), b"x");
        fs::create_dir_all(sys.join("dir.ini/inner")).unwrap();
        let e = write_atomic(&sys.join("dir.ini"), b"x").unwrap_err();
        assert!(e.contains("FOLDER"), "{e}");
        let ro = sys.join("ro.bin");
        fs::write(&ro, b"old").unwrap();
        let mut p = fs::metadata(&ro).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(&ro, p.clone()).unwrap();
        let e = write_atomic(&ro, b"x").unwrap_err();
        assert!(e.contains("READ-ONLY"), "{e}");
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        fs::set_permissions(&ro, p).unwrap();
        let left: Vec<_> = fs::read_dir(&sys).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
        assert!(left.is_empty(), "temp files left");
        let _ = fs::remove_dir_all(&sys);
    }

    fn set_ro(p: &Path, on: bool) {
        let mut perm = fs::metadata(p).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(on);
        fs::set_permissions(p, perm).unwrap();
    }

    #[test]
    fn failed_install_puts_everything_back() {
        let item = mod_item("ConvictionK");
        let long = format!("{}.bin", "b".repeat(300));
        let sys = tmp("fail-dir");
        fs::create_dir_all(sys.join("scripts/zz.bin/inner")).unwrap();
        let e = put(&sys, &item, "v1", &[("ConvictionK.asi", b"MZ"), ("zz.bin", b"x")]).err().unwrap();
        assert!(e.contains("FOLDER"), "{e}");
        assert!(!sys.join("scripts/ConvictionK.asi").exists() && !state_path(&sys).exists());
        // A read-only file: refused if someone else's, updated if the package's own.
        fs::remove_dir_all(sys.join("scripts/zz.bin")).unwrap();
        fs::write(sys.join("scripts/zz.bin"), b"foreign").unwrap();
        set_ro(&sys.join("scripts/zz.bin"), true);
        let e = put(&sys, &item, "v1", &[("ConvictionK.asi", b"MZ"), ("zz.bin", b"x")]).err().unwrap();
        assert!(e.contains("READ-ONLY"), "{e}");
        assert!(!sys.join("scripts/ConvictionK.asi").exists());
        set_ro(&sys.join("scripts/zz.bin"), false);
        put(&sys, &item, "v1", &[("ConvictionK.asi", b"MZ"), ("zz.bin", b"x")]).unwrap();
        set_ro(&sys.join("scripts/zz.bin"), true);
        put(&sys, &item, "v2", &[("ConvictionK.asi", b"MZ"), ("zz.bin", b"y")]).unwrap();
        assert_eq!(read(&sys, "scripts/zz.bin").as_deref(), Some("y"));
        remove(&sys, &item).unwrap();
        assert_eq!(read(&sys, "scripts/zz.bin").as_deref(), Some("foreign"));
        let _ = fs::remove_dir_all(&sys);

        // An update failing on its last file leaves the old version as it was.
        let sys = tmp("fail-update");
        put(&sys, &item, "v1", &[("ConvictionK.asi", b"MZ v1"), ("data.bin", b"d1"), ("ConvictionK.ini", b"[K]\r\nA=1\r\n")]).unwrap();
        let state1 = fs::read(state_path(&sys)).unwrap();
        let v2: [(&str, &[u8]); 4] = [("ConvictionK.asi", b"MZ v2"), ("sub/new.bin", b"n"), ("ConvictionK.ini", b"[K]\r\nA=1\r\nB=2\r\n"), (&long, b"x")];
        assert!(put(&sys, &item, "v2", &v2).is_err());
        assert_eq!(read(&sys, "scripts/ConvictionK.asi").as_deref(), Some("MZ v1"));
        assert_eq!(read(&sys, "scripts/data.bin").as_deref(), Some("d1"));
        assert_eq!(read(&sys, "scripts/ConvictionK.ini").as_deref(), Some("[K]\r\nA=1\r\n"));
        assert!(!sys.join("scripts/sub").exists());
        assert_eq!(fs::read(state_path(&sys)).unwrap(), state1);
        assert!(!sys.join(STATE_DIR).join("undo").exists() && !sys.join(STATE_DIR).join("backup").exists());
        // A file the game holds open is found before anything is written.
        let lock = {
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new().read(true).share_mode(0).open(sys.join("scripts/data.bin")).unwrap()
        };
        let e = put(&sys, &item, "v2", &[("ConvictionK.asi", b"MZ v2"), ("data.bin", b"d2")]).err().unwrap();
        assert!(e.contains("GAME RUNNING"), "{e}");
        assert_eq!(read(&sys, "scripts/ConvictionK.asi").as_deref(), Some("MZ v1"));
        drop(lock);
        let _ = fs::remove_dir_all(&sys);

        // A manual install is put back when the first install fails, and is not taken for the mod's.
        let sys = tmp("fail-foreign");
        fs::write(sys.join("scripts/ConvictionK.asi"), b"MANUAL").unwrap();
        assert!(put(&sys, &item, "v1", &[("ConvictionK.asi", b"MZ"), (&long, b"x")]).is_err());
        assert_eq!(read(&sys, "scripts/ConvictionK.asi").as_deref(), Some("MANUAL"));
        assert!(!state_path(&sys).exists() && !sys.join(STATE_DIR).join("backup/scripts/ConvictionK.asi").exists());
        put(&sys, &item, "v1", &[("ConvictionK.asi", b"MZ")]).unwrap();
        remove(&sys, &item).unwrap();
        assert_eq!(read(&sys, "scripts/ConvictionK.asi").as_deref(), Some("MANUAL"));
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn unreadable_or_empty_ini_is_not_overwritten() {
        let item = mod_item("ConvictionE");
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("[E]\r\nSpeed=9\r\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let big = [b"[E]\r\nSpeed=9\r\n".to_vec(), vec![b';'; 5 << 20]].concat();
        let cases: [(&[u8], &[u8]); 4] = [(&utf16, b"[E]\r\nSpeed=1\r\n"), (b"[E]\rSpeed=9\r", b"[E]\rSpeed=1\rNew=2\r"), (&big, b"[E]\r\nSpeed=1\r\n"), (b"[E]\r\nSpeed=9\r\n", b"")];
        for (i, (old, new)) in cases.into_iter().enumerate() {
            let sys = tmp(&format!("ini-keep-{i}"));
            put(&sys, &item, "v1", &[("ConvictionE.asi", b"MZ"), ("ConvictionE.ini", b"[E]\r\nSpeed=1\r\n")]).unwrap();
            fs::write(sys.join("scripts/ConvictionE.ini"), old).unwrap();
            let out = put(&sys, &item, "v2", &[("ConvictionE.asi", b"MZ"), ("ConvictionE.ini", new)]).unwrap();
            assert_eq!(fs::read(sys.join("scripts/ConvictionE.ini")).unwrap(), old, "case {i}");
            assert_eq!(out.summary.contains("CONVICTIONE.INI KEPT"), !new.is_empty(), "case {i}: {}", out.summary);
            remove(&sys, &item).unwrap();
            assert!(!sys.join("scripts/ConvictionE.ini").exists(), "case {i}: still the mod's file");
            let _ = fs::remove_dir_all(&sys);
        }
    }

    #[test]
    fn failed_removal_keeps_files_backups_and_ownership() {
        use std::os::windows::fs::OpenOptionsExt;
        for locked in ["scripts/extra.bin", ".sccmodmanager/state.json", ".sccmodmanager/backup/scripts/ConvictionR.asi"] {
            let sys = tmp(&format!("remove-{}", locked.replace(['/', '.'], "-")));
            let item = mod_item("ConvictionR");
            fs::write(sys.join("scripts/ConvictionR.asi"), b"original").unwrap();
            put(&sys, &item, "v1", &[("ConvictionR.asi", b"MZ installed"), ("extra.bin", b"extra")]).unwrap();
            let state = fs::read(state_path(&sys)).unwrap();
            let handle = fs::OpenOptions::new().read(true).share_mode(0).open(sys.join(locked)).unwrap();
            assert!(remove(&sys, &item).is_err(), "{locked}");
            drop(handle);
            assert_eq!(fs::read(state_path(&sys)).unwrap(), state, "{locked}");
            assert_eq!(read(&sys, "scripts/ConvictionR.asi").as_deref(), Some("MZ installed"), "{locked}");
            assert_eq!(read(&sys, "scripts/extra.bin").as_deref(), Some("extra"), "{locked}");
            assert_eq!(read(&sys, ".sccmodmanager/backup/scripts/ConvictionR.asi").as_deref(), Some("original"), "{locked}");
            // Retrying after the lock is gone restores the original file.
            remove(&sys, &item).unwrap();
            assert_eq!(read(&sys, "scripts/ConvictionR.asi").as_deref(), Some("original"));
            assert!(!sys.join("scripts/extra.bin").exists());
            assert!(!State::load(&sys).packages.contains_key(&item.id));
            let _ = fs::remove_dir_all(&sys);
        }
    }

    #[test]
    fn missing_original_does_not_trap_a_package_in_the_manager() {
        let sys = tmp("remove-missing-backup");
        let item = mod_item("ConvictionMissing");
        let asi = "scripts/ConvictionMissing.asi";
        fs::write(sys.join(asi), b"original").unwrap();
        put(&sys, &item, "v1", &[("ConvictionMissing.asi", b"installed")]).unwrap();
        fs::remove_file(sys.join(STATE_DIR).join("backup").join(asi)).unwrap();
        let summary = remove(&sys, &item).unwrap();
        assert!(summary.contains("REMOVED") && summary.contains("CAN'T READ") && summary.contains("ConvictionMissing.asi"), "{summary}");
        assert!(!sys.join(asi).exists());
        assert!(!State::load(&sys).packages.contains_key(&item.id));
        let _ = fs::remove_dir_all(sys);
    }

    #[test]
    fn removal_keeps_unsupported_settings_but_rolls_back_for_locked_settings() {
        use std::os::windows::fs::OpenOptionsExt;
        let item = fixture_catalog().items(&[], &[]).into_iter().find(|i| i.id == "test-dll").unwrap();
        let ini = "scripts/TestPack.ini";
        for (name, bytes) in [("wide", b"\xFF\xFE[\0L\0A\0N\0]\0".as_slice()), ("binary", b"\0settings"), ("missing", b""), ("locked", b"[LAN]\nFix=0\n")] {
            let sys = tmp(&format!("remove-settings-{name}"));
            let path = sys.join(ini);
            fs::write(&path, b"[LAN]\nFix=1\n").unwrap();
            let (release, asset) = release("v1", "systemdetection.dll", 1);
            install(&sys, &item, &release, &asset, b"MZ installed").unwrap();
            assert_eq!(State::load(&sys).packages[&item.id].sets.len(), 1);
            if name == "missing" { fs::remove_file(&path).unwrap(); } else { fs::write(&path, bytes).unwrap(); }
            if name == "locked" {
                let lock = fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
                assert!(remove(&sys, &item).is_err());
                drop(lock);
                assert!(State::load(&sys).packages.contains_key(&item.id));
                assert_eq!(fs::read(sys.join("systemdetection.dll")).unwrap(), b"MZ installed");
                remove(&sys, &item).unwrap();
                assert_eq!(IniFile::load(&path).unwrap().get("LAN", "Fix"), Some("1"));
            } else {
                remove(&sys, &item).unwrap();
                if name == "missing" { assert!(!path.exists()); } else { assert_eq!(fs::read(&path).unwrap(), bytes); }
            }
            assert!(!State::load(&sys).packages.contains_key(&item.id));
            assert!(!sys.join("systemdetection.dll").exists());
            let _ = fs::remove_dir_all(sys);
        }
    }

    #[test]
    fn remove_takes_read_only_files_and_emptied_folders() {
        let sys = tmp("prune");
        let item = mod_item("ConvictionP");
        fs::create_dir_all(sys.join("scripts/keep")).unwrap();
        fs::write(sys.join("scripts/keep/mine.txt"), b"player").unwrap();
        put(&sys, &item, "v1", &[("ConvictionP.asi", b"MZ"), ("a/b/c.bin", b"x"), ("old/x.bin", b"x"), ("keep/p.bin", b"x")]).unwrap();
        put(&sys, &item, "v2", &[("ConvictionP.asi", b"MZ"), ("a/b/c.bin", b"x"), ("keep/p.bin", b"x")]).unwrap();
        assert!(!sys.join("scripts/old").exists(), "dropped file's folder");
        set_ro(&sys.join("scripts/a/b/c.bin"), true);
        remove(&sys, &item).unwrap();
        assert!(!sys.join("scripts/a").exists() && !sys.join("scripts/keep/p.bin").exists());
        assert!(sys.join("scripts/keep/mine.txt").exists() && sys.join("scripts").is_dir());
        let _ = fs::remove_dir_all(&sys);
    }

    /// The built-in catalog plus two test packages: one with INI sets (one of them for one game
    /// build only), one that replaces a game file and changes a value in the first one's INI.
    fn fixture_catalog() -> Catalog {
        let mut v: serde_json::Value = serde_json::from_str(crate::catalog::BUILTIN).unwrap();
        let ini = "scripts/TestPack.ini";
        v["packages"].as_array_mut().unwrap().extend([
            serde_json::json!({ "id": "test-pack", "title": "TEST PACK", "tip": "test", "repo": "someone/test-pack",
                "tag": "rolling", "asset": "TestPack.zip", "files": [{ "from": "src/system/", "to": "" }],
                "set": [{ "file": ini, "section": "SPLITSCREEN", "key": "Enable", "value": "0" },
                        { "file": ini, "section": "UNLOCKS", "key": "UnlockDLC", "value": "0", "build": "ubi2015" }],
                "detect": { "files": ["scripts/TestPack.asi"] } }),
            serde_json::json!({ "id": "test-dll", "title": "TEST DLL", "tip": "test", "repo": "someone/test-dll",
                "asset": "systemdetection.dll", "files": [{ "from": "systemdetection.dll", "to": "systemdetection.dll" }],
                "set": [{ "file": ini, "section": "LAN", "key": "Fix", "value": "0" }],
                "detect": { "files": ["systemdetection.dll"], "marker": "TestMarker" } }),
        ]);
        Catalog::parse(v.to_string().as_bytes()).unwrap()
    }

    /// A set limited to one game build (here: only on Ubisoft Connect).
    #[test]
    fn set_by_game_build() {
        use crate::game;
        let exe = |id: game::ExeId| {
            let mut b = vec![0u8; 0x400];
            b[..2].copy_from_slice(b"MZ");
            b[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
            b[0x80..0x84].copy_from_slice(b"PE\0\0");
            b[0x88..0x8C].copy_from_slice(&id.stamp.to_le_bytes());
            b[0x98..0x9A].copy_from_slice(&0x10Bu16.to_le_bytes());
            b[0xD0..0xD4].copy_from_slice(&id.image_size.to_le_bytes());
            b
        };
        let item = fixture_catalog().items(&[], &[]).into_iter().find(|i| i.id == "test-pack").unwrap();
        let ini = "[UNLOCKS]\r\nUnlockDLC = 1 // Unlocks all DLC\r\n[SPLITSCREEN]\r\nEnable = 1\r\n";
        let path = "scripts/TestPack.ini";
        for (name, id, dlc) in [("ubi", Some(game::UBI2015), "0"), ("retail", Some(game::RETAIL), "1"), ("steam", Some(game::STEAM), "1"), ("noexe", None, "1")] {
            let sys = tmp(name);
            if let Some(id) = id {
                fs::write(sys.join(game::GAME_EXE), exe(id)).unwrap();
            }
            let (r, a) = release("v1", "TestPack.zip", 5);
            install(&sys, &item, &r, &a, &crate::archive::tests::zip(&[("src/system/scripts/TestPack.ini", ini.as_bytes())])).unwrap();
            let f = IniFile::load(&sys.join(path)).unwrap();
            let get = |k: &str| f.entries.iter().find(|e| e.key == k).map(|e| e.value.trim().to_string());
            assert_eq!(get("UnlockDLC").as_deref(), Some(dlc), "{name}");
            assert_eq!(get("Enable").as_deref(), Some("0"), "{name}: unconditional set");
            let rec = &State::load(&sys).packages["test-pack"];
            assert_eq!(rec.sets.iter().any(|u| u.key == "UnlockDLC"), dlc == "0", "{name}: undo recorded");
            remove(&sys, &item).unwrap();
            let _ = fs::remove_dir_all(&sys);
        }
    }

    #[test]
    fn package_backup_and_restore() {
        let sys = tmp("pkg");
        fs::write(sys.join("systemdetection.dll"), b"original").unwrap();
        fs::write(sys.join("scripts/TestPack.ini"), "[LAN]\nFix = 1\n").unwrap();
        let item = fixture_catalog().items(&[], &[]).into_iter().find(|i| i.id == "test-dll").unwrap();
        let (r, a) = release("v1.4", "systemdetection.dll", 7);
        let out = install(&sys, &item, &r, &a, b"MZ test dll TestMarker").unwrap();
        assert!(out.summary.contains("FIX = 0"), "{}", out.summary);
        assert_eq!(fs::read(sys.join("systemdetection.dll")).unwrap(), b"MZ test dll TestMarker");
        assert!(fs::read_to_string(sys.join("scripts/TestPack.ini")).unwrap().contains("Fix = 0"));
        assert_eq!(detect(&sys, &item).as_deref(), Some("systemdetection.dll"));
        remove(&sys, &item).unwrap();
        assert_eq!(fs::read(sys.join("systemdetection.dll")).unwrap(), b"original");
        assert!(fs::read_to_string(sys.join("scripts/TestPack.ini")).unwrap().contains("Fix = 1"));
        let _ = fs::remove_dir_all(&sys);
    }

    /// Fusion Fix and scc-lan-fix from an older manager go before the next install, the LAN fix
    /// first: the game's own file comes back and nothing of theirs is left.
    #[test]
    fn dropped_packages_go_before_an_install() {
        let sys = tmp("dropped");
        fs::write(sys.join("systemdetection.dll"), b"original").unwrap();
        let items = fixture_catalog().items(&[], &[]);
        let pack = items.iter().find(|i| i.id == "test-pack").unwrap();
        let dll = items.iter().find(|i| i.id == "test-dll").unwrap();
        let (r, a) = release("v1", "TestPack.zip", 5);
        let zip = crate::archive::tests::zip(&[("src/system/scripts/TestPack.asi", b"MZ pack"), ("src/system/scripts/TestPack.ini", b"[LAN]\nFix = 1\n")]);
        install(&sys, pack, &r, &a, &zip).unwrap();
        let (r, a) = release("v1", "systemdetection.dll", 7);
        install(&sys, dll, &r, &a, b"MZ test dll TestMarker").unwrap();
        // Recorded under the ids older managers used.
        let mut st = State::read(&sys).unwrap();
        let p = st.packages.remove("test-pack").unwrap();
        st.packages.insert("fusionfix".into(), p);
        let d = st.packages.remove("test-dll").unwrap();
        st.packages.insert("lan-fix".into(), d);
        st.save(&sys).unwrap();
        fs::rename(sys.join("scripts/TestPack.asi"), sys.join("scripts/TestPack.asi.disabled")).unwrap();
        let out = put(&sys, &mod_item("ConvictionY"), "v1", &[("ConvictionY.asi", b"MZ y")]).unwrap();
        let lan = out.summary.find("LAN FIX REMOVED").expect(&out.summary);
        let fusion = out.summary.find("FUSION FIX REMOVED").expect(&out.summary);
        assert!(lan < fusion, "{}", out.summary);
        assert_eq!(fs::read(sys.join("systemdetection.dll")).unwrap(), b"original");
        for f in ["scripts/TestPack.asi", "scripts/TestPack.asi.disabled", "scripts/TestPack.ini"] {
            assert!(!sys.join(f).exists(), "{f}");
        }
        assert_eq!(State::load(&sys).packages.keys().collect::<Vec<_>>(), ["mod:ConvictionY"]);
        assert!(sys.join("scripts/ConvictionY.asi").exists());
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn mod_update_keeps_settings_and_off_state() {
        let sys = tmp("mod");
        let c = Catalog::builtin();
        let info = ModInfo { stem: "ConvictionX".into(), title: "X".into(), tip: String::new(), server: false, hash: String::new(), experimental: false, repo: String::new(), tr: Default::default() };
        let item = c.items(&[info], &[]).into_iter().find(|i| i.id == "mod:ConvictionX").unwrap();
        fs::write(sys.join("scripts/ConvictionX.asi.disabled"), b"old").unwrap();
        fs::write(sys.join("scripts/ConvictionX.ini"), "[X]\nSpeed=9\n").unwrap();
        let zip = {
            // Reuse the archive test's hand-made zip format via a bare-file asset instead.
            b"MZ new".to_vec()
        };
        let (r, a) = release("v2.0.0", "ConvictionX.asi", 1);
        install(&sys, &item, &r, &a, &zip).unwrap();
        assert_eq!(fs::read(sys.join("scripts/ConvictionX.asi.disabled")).unwrap(), b"MZ new");
        assert!(!sys.join("scripts/ConvictionX.asi").exists());
        // INI merge path.
        let ini_item = Item { files: vec![crate::catalog::FileRule { from: "*".into(), to: "scripts/".into() }], ..item.clone() };
        let (r, a) = release("v2.0.0", "ConvictionX.ini", 2);
        install(&sys, &ini_item, &r, &a, b"[X]\nSpeed=1\nNew=2\n").unwrap();
        assert_eq!(fs::read_to_string(sys.join("scripts/ConvictionX.ini")).unwrap(), "[X]\nSpeed=9\nNew=2\n");
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn ini_plugin_retires_old_asis_and_keeps_overrides() {
        let sys = tmp("iniplug");
        fs::create_dir_all(sys.join("scripts/UMDMods")).unwrap();
        fs::write(sys.join("scripts/UMDMods/ConvictionINI_AiConfig.asi"), b"old").unwrap();
        fs::write(sys.join("scripts/ConvictionINI_Echelon.asi.disabled"), b"old").unwrap();
        fs::write(sys.join("scripts/UMDMods/ConvictionINI_AiConfig.ini"), "[A]\nMine=1\n").unwrap();
        let c = Catalog::builtin();
        let info = ModInfo { stem: "ConvictionINI".into(), title: "INI".into(), tip: String::new(), server: true, hash: String::new(), experimental: false, repo: String::new(), tr: Default::default() };
        let item = c.items(&[info], &[]).into_iter().find(|i| i.id == "mod:ConvictionINI").unwrap();
        // A template for the override file, as a bare asset mapped into UMDMods.
        let tpl = Item { files: vec![crate::catalog::FileRule { from: "*".into(), to: "scripts/UMDMods/".into() }], ..item.clone() };
        let (r, a) = release("v1.0.0", "ConvictionINI_AiConfig.ini", 9);
        let out = install(&sys, &tpl, &r, &a, b"; template\n[A]\n").unwrap();
        assert!(out.summary.contains("2 OLD FILES RETIRED"), "{}", out.summary);
        assert!(!sys.join("scripts/UMDMods/ConvictionINI_AiConfig.asi").exists());
        assert!(sys.join(".sccmodmanager/obsolete/scripts/ConvictionINI_Echelon.asi.disabled").exists());
        assert_eq!(fs::read_to_string(sys.join("scripts/UMDMods/ConvictionINI_AiConfig.ini")).unwrap(), "[A]\nMine=1\n");
        remove(&sys, &tpl).unwrap();
        assert!(sys.join("scripts/UMDMods/ConvictionINI_AiConfig.ini").exists(), "override files survive removal");
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn loader_moves_out_of_the_way() {
        let sys = tmp("loader");
        fs::write(sys.join("dinput8.dll"), b"MZ Ultimate-ASI-Loader").unwrap();
        let c = Catalog::builtin();
        let mut item = c.items(&[], &[]).into_iter().find(|i| i.id == "dxvk").unwrap();
        item.files = vec![crate::catalog::FileRule { from: "*".into(), to: "dinput8.dll".into() }];
        let (r, a) = release("v1", "input.dll", 3);
        let out = install(&sys, &item, &r, &a, b"MZ input").unwrap();
        assert!(out.summary.contains("ASI LOADER MOVED TO VERSION.DLL"), "{}", out.summary);
        assert_eq!(loader(&sys), Some("version.dll"));
        assert_eq!(fs::read(sys.join("dinput8.dll")).unwrap(), b"MZ input");
        let _ = fs::remove_dir_all(&sys);
    }
}
