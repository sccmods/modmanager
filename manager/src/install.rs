//! Installing, updating and removing downloaded packages in the game's `src\system` folder.
//!
//! What was installed is recorded in `<system>\.sccmodmanager\state.json`: version, the files written,
//! files that were there before (backed up to `.sccmodmanager\backup\` and put back on removal) and
//! INI values changed (`set`), so removal undoes exactly what installing did.
//!
//! Rules that keep a setup working:
//! - an `.ini` that already exists is merged, never replaced: the player's values are kept;
//! - a mod that is switched off (`X.asi.disabled`) stays off when updated;
//! - the ASI loader is never overwritten by another package (e.g. Fusion Fix ships Xidi as
//!   dinput8.dll): if a package needs the loader's file name, the loader moves to version.dll;
//! - nothing outside the system folder is written (archive paths are sanitised in `archive`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::archive;
use crate::catalog::{Item, Kind};
use crate::github::{glob, Asset, Release};
use crate::ini::{self, IniFile};

pub(crate) const STATE_DIR: &str = ".sccmodmanager";
const LOADER_DEFAULT: &str = "version.dll";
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
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(State::default()),
            Err(e) => return Err(format!("CAN'T READ {STATE_DIR}\\state.json: {e}")),
        };
        Self::parse(&b).map_err(|e| match fs::rename(&p, p.with_extension("json.bad")) {
            Ok(()) => format!("{STATE_DIR}\\state.json WAS DAMAGED ({e}): MOVED TO state.json.bad"),
            Err(_) => format!("{STATE_DIR}\\state.json IS DAMAGED ({e})"),
        })
    }

    fn save(&self, system: &Path) -> Result<(), String> {
        let p = state_path(system);
        fs::create_dir_all(p.parent().unwrap()).map_err(|e| format!("CAN'T WRITE {STATE_DIR}: {e}"))?;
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
        fs::create_dir_all(d).map_err(|e| format!("CAN'T CREATE {}: {e}", d.display()))?;
    }
    // A short name: a suffix on a long legal name could pass the 255-character limit.
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let tmp = path.with_file_name(format!("~sccmm{:x}-{}.tmp", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    fs::write(&tmp, data).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("CAN'T WRITE {}: {e}", path.display())
    })?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        match fs::metadata(path) {
            Ok(m) if m.is_dir() => format!("CAN'T REPLACE {} ({e}): A FOLDER IS IN THE WAY", path.display()),
            Ok(m) if m.permissions().readonly() => format!("CAN'T REPLACE {} ({e}): IT IS READ-ONLY", path.display()),
            _ => format!("CAN'T REPLACE {} ({e}): IS THE GAME RUNNING?", path.display()),
        }
    })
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

/// Installs (or updates to) `release` of `item` from the downloaded `bytes` of `asset`.
pub fn install(system: &Path, item: &Item, release: &Release, asset: &Asset, bytes: &[u8]) -> Result<Outcome, String> {
    let mut state = State::read(system)?;
    let files = archive::read(&asset.name, bytes)?;
    let current_loader = loader(system);
    let is_loader_pkg = item.id == "asi-loader";
    let loader_name = current_loader.unwrap_or(LOADER_DEFAULT);
    let mapped = map_files(item, files, loader_name);
    if mapped.is_empty() {
        return Err(format!("{}: NOTHING TO INSTALL IN {}", item.title, asset.name));
    }
    let mut seen = std::collections::HashSet::new();
    if let Some((d, _)) = mapped.iter().find(|(d, _)| !seen.insert(d.to_ascii_lowercase())) {
        return Err(format!("{}: {d} IS IN {} TWICE", item.title, asset.name));
    }
    let mut notes = Vec::new();

    // Keep the loader out of other packages' way.
    if let (false, Some(l)) = (is_loader_pkg, current_loader) {
        if mapped.iter().any(|(d, _)| d.eq_ignore_ascii_case(l)) {
            let alt = LOADER_NAMES.iter().find(|n| !n.eq_ignore_ascii_case(l) && !system.join(n).exists() && !mapped.iter().any(|(d, _)| d.eq_ignore_ascii_case(n)));
            let Some(alt) = alt else { return Err(format!("{l} IS YOUR ASI LOADER AND {} NEEDS THAT NAME", item.title)) };
            fs::rename(system.join(l), system.join(alt)).map_err(|e| format!("CAN'T MOVE THE ASI LOADER: {e}"))?;
            if let Some(p) = state.packages.get_mut("asi-loader") {
                for f in p.files.iter_mut().filter(|f| f.eq_ignore_ascii_case(l)) {
                    *f = alt.to_string();
                }
            }
            notes.push(format!("ASI LOADER MOVED TO {}", alt.to_uppercase()));
        }
    }

    let prev = state.packages.get(&item.id).cloned().unwrap_or_default();
    let mut rec = Installed {
        version: release.tag.clone(),
        asset_id: asset.id,
        asset_updated: asset.updated.clone(),
        files: Vec::new(),
        backups: prev.backups.clone(),
        sets: prev.sets.clone(),
    };
    for (dest, data) in mapped {
        let mut target = dest.clone();
        // A mod switched off stays off.
        if matches!(item.kind, Kind::Mod { .. }) && dest.to_ascii_lowercase().ends_with(".asi") && rel(system, &format!("{dest}.disabled")).exists() {
            target = format!("{dest}.disabled");
        }
        let path = rel(system, &target);
        if path.exists() && item.keep.iter().any(|k| glob(k, &target)) {
            continue; // the player's own file
        }
        let is_ini = target.to_ascii_lowercase().ends_with(".ini");
        let mut out = data;
        if path.exists() {
            if is_ini {
                if let Ok(old) = IniFile::load(&path) {
                    out = ini::merge(&out, &old);
                }
            } else if state.owner(&target).is_none_or(|o| o == item.id) && !prev.files.iter().any(|f| same_file(f, &target)) {
                // Someone else's file (the game's own, or a manual install): keep it to put back later.
                let b = rel(&system.join(STATE_DIR).join("backup"), &target);
                if !b.exists() {
                    fs::create_dir_all(b.parent().unwrap()).map_err(|e| e.to_string())?;
                    fs::copy(&path, &b).map_err(|e| format!("CAN'T BACK UP {target}: {e}"))?;
                }
                if !rec.backups.iter().any(|f| f.eq_ignore_ascii_case(&target)) {
                    rec.backups.push(target.clone());
                }
            }
        }
        write_atomic(&path, &out)?;
        rec.files.push(target);
    }
    let retired = retire(system, &item.obsolete)?;
    if retired > 0 {
        notes.push(format!("{retired} OLD FILES RETIRED"));
    }
    // Files the previous version had and this one doesn't.
    for old in &prev.files {
        if !rec.files.iter().any(|f| f.eq_ignore_ascii_case(old)) && !old.to_ascii_lowercase().ends_with(".ini") && state.other_owner(old, &item.id).is_none() {
            let _ = fs::remove_file(rel(system, old));
        }
    }
    for s in &item.set {
        let path = rel(system, &s.file);
        let Ok(mut f) = IniFile::load(&path) else { continue };
        let Some(i) = f.entries.iter().position(|e| e.section.eq_ignore_ascii_case(&s.section) && e.key.eq_ignore_ascii_case(&s.key)) else { continue };
        if f.entries[i].value.trim() != s.value {
            let old = f.entries[i].value.clone();
            f.set(i, &s.value);
            f.save().map_err(|e| format!("CAN'T EDIT {}: {e}", s.file))?;
            rec.sets.retain(|u| !(u.file == s.file && u.section == s.section && u.key == s.key));
            rec.sets.push(SetUndo { file: s.file.clone(), section: s.section.clone(), key: s.key.clone(), old, new: s.value.clone() });
            notes.push(format!("{} {} = {}", s.file.rsplit('/').next().unwrap_or(&s.file).to_uppercase(), s.key.to_uppercase(), s.value));
        }
    }
    state.packages.insert(item.id.clone(), rec);
    state.save(system)?;
    let mut summary = format!("{} {} INSTALLED", item.title, release.tag.to_uppercase());
    for n in notes {
        summary.push_str(" · ");
        summary.push_str(&n);
    }
    Ok(Outcome { summary })
}

/// Moves files matching `globs` (relative to the system folder) to `.sccmodmanager\obsolete\`.
fn retire(system: &Path, globs: &[String]) -> Result<usize, String> {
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
            fs::rename(e.path(), &to).map_err(|e| format!("CAN'T RETIRE {r} ({e}): IS THE GAME RUNNING?"))?;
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
        return Err(format!("{} WASN'T INSTALLED FROM HERE", item.title));
    };
    // A file another package also installed stays, and that package takes over its backup.
    for f in &rec.files {
        if item.keep.iter().any(|k| glob(k, f)) || state.other_owner(f, &item.id).is_some() {
            continue;
        }
        let p = rel(system, f);
        if p.exists() {
            fs::remove_file(&p).map_err(|e| format!("CAN'T REMOVE {f} ({e}): IS THE GAME RUNNING?"))?;
        }
        // The mod may have been switched on or off since.
        for alt in [f.strip_suffix(".disabled").map(str::to_string), Some(format!("{f}.disabled"))].into_iter().flatten() {
            if matches!(item.kind, Kind::Mod { .. }) && alt.to_ascii_lowercase().contains(".asi") {
                let _ = fs::remove_file(rel(system, &alt));
            }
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
        if from.exists() {
            let _ = fs::rename(&from, rel(system, b)).or_else(|_| fs::copy(&from, rel(system, b)).map(|_| ()));
        }
    }
    for u in &rec.sets {
        let path = rel(system, &u.file);
        let Ok(mut f) = IniFile::load(&path) else { continue };
        if let Some(i) = f.entries.iter().position(|e| e.section.eq_ignore_ascii_case(&u.section) && e.key.eq_ignore_ascii_case(&u.key)) {
            if f.entries[i].value.trim() == u.new {
                f.set(i, &u.old);
                let _ = f.save();
            }
        }
    }
    state.save(system)?;
    Ok(format!("{} REMOVED", item.title))
}

/// Replaces the running exe with `bytes` and starts the new one. The old exe is renamed (Windows
/// lets a running exe be renamed, not overwritten) and deleted on the next start.
pub fn self_update(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 2 || &bytes[..2] != b"MZ" {
        return Err("THE DOWNLOAD IS NOT A PROGRAM".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let old = exe.with_extension("exe.old");
    let new = exe.with_extension("exe.new");
    fs::write(&new, bytes).map_err(|e| format!("CAN'T SAVE THE UPDATE: {e}"))?;
    let _ = fs::remove_file(&old);
    fs::rename(&exe, &old).map_err(|e| format!("CAN'T REPLACE THE PROGRAM: {e}"))?;
    if let Err(e) = fs::rename(&new, &exe) {
        let _ = fs::rename(&old, &exe);
        return Err(format!("CAN'T REPLACE THE PROGRAM: {e}"));
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::Command::new(&exe).args(args).spawn().map_err(|e| format!("UPDATED, BUT CAN'T RESTART: {e}"))?;
    Ok(())
}

/// Deletes the exe left behind by a self-update.
pub fn clean_after_update() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(exe.with_extension("exe.old"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Catalog, ModInfo};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sccmm-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("scripts")).unwrap();
        d
    }

    fn release(tag: &str, asset: &str, id: u64) -> (Release, Asset) {
        let a = Asset { id, name: asset.into(), size: 0, url: String::new(), updated: String::new() };
        (Release { tag: tag.into(), date: String::new(), prerelease: false, assets: vec![a.clone()] }, a)
    }

    fn mod_item(stem: &str) -> Item {
        let info = ModInfo { stem: stem.into(), title: stem.to_uppercase(), tip: String::new(), server: false, hash: String::new(), repo: String::new() };
        Catalog::builtin().items(&[info]).into_iter().find(|i| i.id == format!("mod:{stem}")).unwrap()
    }

    fn put(sys: &Path, item: &Item, tag: &str, files: &[(&str, &[u8])]) -> Result<Outcome, String> {
        let (r, a) = release(tag, &format!("{}.zip", item.id.trim_start_matches("mod:")), 1);
        install(sys, item, &r, &a, &crate::archive::tests::zip(files))
    }

    fn read(sys: &Path, f: &str) -> Option<String> {
        fs::read(sys.join(f)).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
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

    #[test]
    fn package_backup_and_restore() {
        let sys = tmp("pkg");
        fs::write(sys.join("systemdetection.dll"), b"original").unwrap();
        fs::write(sys.join("scripts/SplinterCellConviction.FusionFix.ini"), "[LAN]\nFixLAN = 1\n").unwrap();
        let c = Catalog::builtin();
        let item = c.items(&[]).into_iter().find(|i| i.id == "lan-fix").unwrap();
        let (r, a) = release("v1.4", "systemdetection.dll", 7);
        let out = install(&sys, &item, &r, &a, b"MZ lan fix FusionFix").unwrap();
        assert!(out.summary.contains("FIXLAN = 0"), "{}", out.summary);
        assert_eq!(fs::read(sys.join("systemdetection.dll")).unwrap(), b"MZ lan fix FusionFix");
        assert!(fs::read_to_string(sys.join("scripts/SplinterCellConviction.FusionFix.ini")).unwrap().contains("FixLAN = 0"));
        assert_eq!(detect(&sys, &item).as_deref(), Some("systemdetection.dll"));
        remove(&sys, &item).unwrap();
        assert_eq!(fs::read(sys.join("systemdetection.dll")).unwrap(), b"original");
        assert!(fs::read_to_string(sys.join("scripts/SplinterCellConviction.FusionFix.ini")).unwrap().contains("FixLAN = 1"));
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn mod_update_keeps_settings_and_off_state() {
        let sys = tmp("mod");
        let c = Catalog::builtin();
        let info = ModInfo { stem: "ConvictionX".into(), title: "X".into(), tip: String::new(), server: false, hash: String::new(), repo: String::new() };
        let item = c.items(&[info]).into_iter().find(|i| i.id == "mod:ConvictionX").unwrap();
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
        let info = ModInfo { stem: "ConvictionINI".into(), title: "INI".into(), tip: String::new(), server: true, hash: String::new(), repo: String::new() };
        let item = c.items(&[info]).into_iter().find(|i| i.id == "mod:ConvictionINI").unwrap();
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
        let mut item = c.items(&[]).into_iter().find(|i| i.id == "dxvk").unwrap();
        item.files = vec![crate::catalog::FileRule { from: "*".into(), to: "dinput8.dll".into() }];
        let (r, a) = release("v1", "xidi.dll", 3);
        let out = install(&sys, &item, &r, &a, b"MZ xidi").unwrap();
        assert!(out.summary.contains("ASI LOADER MOVED TO VERSION.DLL"), "{}", out.summary);
        assert_eq!(loader(&sys), Some("version.dll"));
        assert_eq!(fs::read(sys.join("dinput8.dll")).unwrap(), b"MZ xidi");
        let _ = fs::remove_dir_all(&sys);
    }
}
