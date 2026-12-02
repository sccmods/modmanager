//! Save backups and the controller-type fix.
//!
//! Before every PLAY (and every install, update or removal) the save folder and the game's
//! `ConvictionUserPC.ini` are copied to `<system>\.sccmodmanager\saves\<N>_<YYYY-MM-DD_HHMMSS>\`
//! (N counts up, the time is only shown), but only when something changed since the newest backup. Each backup holds the save folder's files under
//! `saves\`, the user INI next to them and `backup.txt` (a hash of all of it and where it came
//! from). The newest `KEEP` are kept.
//!
//! On PLAY, after the backup: if an XInput pad is connected and the user INI names another pad
//! type, the two [Inputs] keys are set to the Xbox ones (other pad types map the buttons wrong).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::i18n::{tr, trf};
use crate::ini::IniFile;
use crate::install::{write_atomic, STATE_DIR};

const KEEP: usize = 20;
const USER_INI: &str = "ConvictionUserPC.ini";
const MANIFEST: &str = "backup.txt";
const PAD_KEYS: [(&str, &str); 2] = [("ControllerType", "KT_X360"), ("UseXInputByDefault", "True")];

/// Where the game keeps the player's files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paths {
    /// The folder holding `1.save`, `2.save`, ...
    pub saves: Option<PathBuf>,
    /// The game's `ConvictionUserPC.ini` (pad type, video settings).
    pub user_ini: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Backup {
    /// Folder name: `<N>_YYYY-MM-DD_HHMMSS`, or `YYYY-MM-DD_HHMMSS[-N]` from older versions.
    pub name: String,
    pub files: usize,
}

impl Backup {
    /// "2026-11-13 01:15:30".
    pub fn date(&self) -> String {
        let n = self.name.split_once('_').filter(|(s, _)| s.bytes().all(|c| c.is_ascii_digit())).map_or(self.name.as_str(), |(_, t)| t);
        format!("{} {}:{}:{}", &n[..10], &n[11..13], &n[13..15], &n[15..17])
    }
}

impl Paths {
    /// `SCC_SAVE_DIR` / `SCC_USER_INI`, else `SaveDir=` / `UserIni=` in [Game] of `settings`
    /// (SCCModManager.ini; SaveDir is what PICK FOLDER sets), else where the game keeps them.
    pub fn find(settings: Option<&Path>) -> Paths {
        let cfg = settings.and_then(|p| IniFile::load_utf8(p).ok());
        let pick = |env: &str, key: &str| {
            std::env::var_os(env).filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| {
                let v = cfg.as_ref()?.get("Game", key)?.trim();
                (!v.is_empty()).then(|| PathBuf::from(v))
            })
        };
        let saves = pick("SCC_SAVE_DIR", "SaveDir").or_else(find_save_dir);
        let user_ini = pick("SCC_USER_INI", "UserIni")
            .or_else(|| std::env::var_os("PROGRAMDATA").map(|d| PathBuf::from(d).join("Ubisoft").join("Conviction").join(USER_INI)));
        Paths { saves, user_ini }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// `<digits>.save`.
fn is_save_name(name: &str) -> bool {
    let n = name.len();
    n > 5 && name.is_char_boundary(n - 5) && name[n - 5..].eq_ignore_ascii_case(".save") && name[..n - 5].bytes().all(|b| b.is_ascii_digit())
}

/// Time of the newest `<digits>.save` in `dir`, if it has any.
pub fn save_time(dir: &Path) -> Option<SystemTime> {
    let mut best = None;
    for e in fs::read_dir(dir).ok()?.flatten() {
        if !e.file_name().to_str().is_some_and(is_save_name) {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if m.is_file() {
            best = best.max(Some(m.modified().unwrap_or(UNIX_EPOCH)));
        }
    }
    best
}

fn subdirs(d: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path())
}

/// The candidate whose saves were written last.
fn newest(dirs: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    dirs.filter_map(|d| save_time(&d).map(|t| (t, d))).max_by_key(|(t, _)| *t).map(|(_, d)| d)
}

/// Ubisoft Connect keeps the saves in `savegames\<account>\2` under its install folder. Otherwise
/// a `2` folder exactly two levels below %LOCALAPPDATA% (a cheap scan) with saves in it.
fn find_save_dir() -> Option<PathBuf> {
    if let Some(d) = crate::game::launcher_dir().and_then(|l| newest(subdirs(&l.join("savegames")).map(|a| a.join("2")))) {
        return Some(d);
    }
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    newest(subdirs(&local).flat_map(|a| subdirs(&a).collect::<Vec<_>>()).map(|b| b.join("2")))
}

// ---------------------------------------------------------------------------------------------
// Backups
// ---------------------------------------------------------------------------------------------

fn root(system: &Path) -> PathBuf {
    system.join(STATE_DIR).join("saves")
}

/// `YYYY-MM-DD_HHMMSS`.
fn is_time(t: &str) -> bool {
    let shape = b"dddd-dd-dd_dddddd";
    t.len() == 17 && t.bytes().zip(shape).all(|(c, &s)| if s == b'd' { c.is_ascii_digit() } else { c == s })
}

fn digits(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.bytes().all(|c| c.is_ascii_digit())
}

/// Sort key of a backup folder name, None if it isn't one. `<N>_<time>` sorts by N, after every
/// `<time>[-N]` (the naming before: by local time, then N), as the clock can't be trusted.
fn order(n: &str) -> Option<(u64, &str, u32)> {
    if let Some((seq, _)) = n.split_once('_').filter(|(s, t)| digits(s, 18) && is_time(t)) {
        return Some((seq.parse::<u64>().ok()? + 1, "", 0));
    }
    let (t, tail) = (n.get(..17)?, n.get(17..)?);
    if !is_time(t) {
        return None;
    }
    match tail.strip_prefix('-') {
        _ if tail.is_empty() => Some((0, t, 0)),
        Some(k) if digits(k, 9) => Some((0, t, k.parse().ok()?)),
        _ => None,
    }
}

fn is_stamp(n: &str) -> bool {
    order(n).is_some()
}

fn now_stamp() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02}_{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Files of a folder (not its subfolders), sorted by name.
fn read_files(dir: &Path) -> std::io::Result<Vec<(String, Vec<u8>)>> {
    let mut v = Vec::new();
    for e in fs::read_dir(dir)? {
        let e = e?;
        if !e.file_type()?.is_file() {
            continue;
        }
        let Ok(name) = e.file_name().into_string() else { continue };
        v.push((name, fs::read(e.path())?));
    }
    v.sort();
    Ok(v)
}

/// What a backup holds: the save files and the user INI, and a hash of both.
struct Snapshot {
    saves: Vec<(String, Vec<u8>)>,
    user_ini: Option<Vec<u8>>,
    hash: String,
}

fn snapshot(p: &Paths) -> Result<Snapshot, String> {
    let saves = match &p.saves {
        Some(d) => match read_files(d) {
            Ok(files) => files,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(trf("CAN'T READ THE SAVES: {0}", &[&e])),
        },
        _ => Vec::new(),
    };
    let user_ini = match &p.user_ini {
        Some(f) => match fs::read(f) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(trf("CAN'T READ {0}: {1}", &[&f.display(), &e])),
        },
        None => None,
    };
    let mut h = blake3::Hasher::new();
    let mut add = |name: &str, data: &[u8]| {
        h.update(name.as_bytes());
        h.update(&[0]);
        h.update(&(data.len() as u64).to_le_bytes());
        h.update(data);
    };
    for (n, d) in &saves {
        add(&format!("saves/{n}"), d);
    }
    if let Some(d) = &user_ini {
        add(USER_INI, d);
    }
    Ok(Snapshot { saves, user_ini, hash: h.finalize().to_hex().to_string() })
}

/// `Key=Value` lines of a backup's `backup.txt`.
fn manifest(dir: &Path, key: &str) -> Option<String> {
    let text = fs::read_to_string(dir.join(MANIFEST)).ok()?;
    text.lines().find_map(|l| l.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v.to_string()))
}

/// Backups, newest first.
pub fn list(system: &Path) -> Vec<Backup> {
    let root = root(system);
    let mut v: Vec<Backup> = subdirs(&root)
        .filter_map(|d| {
            let name = d.file_name()?.to_str()?.to_string();
            if !is_stamp(&name) {
                return None;
            }
            let saves = fs::read_dir(d.join("saves")).map(|r| r.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).count()).unwrap_or(0);
            Some(Backup { name, files: saves + d.join(USER_INI).is_file() as usize })
        })
        .collect();
    v.sort_by(|a, b| order(&b.name).cmp(&order(&a.name)));
    v
}

/// Copies the saves and the user INI into a new backup, unless nothing changed since the newest
/// one (or there is nothing to copy). Returns the new backup's name.
pub fn backup(system: &Path, p: &Paths) -> Result<Option<String>, String> {
    backup_of(system, p, &snapshot(p)?, None)
}

/// `backup` of `snap` (read from `p`), never pruning the backup called `keep`.
fn backup_of(system: &Path, p: &Paths, snap: &Snapshot, keep: Option<&str>) -> Result<Option<String>, String> {
    if snap.saves.is_empty() && snap.user_ini.is_none() {
        return Ok(None);
    }
    let root = root(system);
    let existing = list(system);
    if existing.first().is_some_and(|b| {
        let dir = root.join(&b.name);
        manifest(&dir, "Hash").as_deref() == Some(snap.hash.as_str())
            && snapshot(&Paths { saves: Some(dir.join("saves")), user_ini: Some(dir.join(USER_INI)) }).is_ok_and(|saved| saved.hash == snap.hash)
    }) {
        return Ok(None);
    }
    fs::create_dir_all(&root).map_err(|e| trf("CAN'T CREATE {0}: {1}", &[&root.display(), &e]))?;
    // Numbered above every backup there is, so it is the newest whatever the clock says. Written
    // under a temporary name, so a half-written backup never shows up as one.
    let stamp = now_stamp();
    let mut seq = existing.iter().filter_map(|b| order(&b.name)).map(|k| k.0).max().unwrap_or(0).max(1);
    let mut tries = 0;
    let (name, tmp) = loop {
        let name = format!("{seq:06}_{stamp}");
        let t = root.join(format!("{name}.tmp"));
        if !root.join(&name).exists() && fs::create_dir(&t).is_ok() {
            break (name, t);
        }
        seq += 1;
        tries += 1;
        if tries > 99 {
            return Err(trf("CAN'T CREATE A BACKUP IN {0}", &[&root.display()]));
        }
    };
    let write = || -> std::io::Result<()> {
        if !snap.saves.is_empty() {
            fs::create_dir(tmp.join("saves"))?;
            for (f, d) in &snap.saves {
                fs::write(tmp.join("saves").join(f), d)?;
            }
        }
        if let Some(d) = &snap.user_ini {
            fs::write(tmp.join(USER_INI), d)?;
        }
        let show = |o: &Option<PathBuf>| o.as_ref().map(|x| x.display().to_string()).unwrap_or_default();
        fs::write(tmp.join(MANIFEST), format!("Hash={}\r\nSaveDir={}\r\nUserIni={}\r\n", snap.hash, show(&p.saves), show(&p.user_ini)))?;
        fs::rename(&tmp, root.join(&name))
    };
    if let Err(e) = write() {
        let _ = fs::remove_dir_all(&tmp);
        return Err(trf("CAN'T WRITE THE BACKUP: {0}", &[&e]));
    }
    for old in list(system).iter().skip(KEEP).filter(|b| b.name != name && Some(b.name.as_str()) != keep) {
        let _ = fs::remove_dir_all(root.join(&old.name));
    }
    Ok(Some(name))
}

/// `<path>.sccmm-restore`: a file written in full before it replaces `path`.
fn staged(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".sccmm-restore");
    s.into()
}

/// Puts `before` (what the save folder `t` held) back after a restore failed halfway. False if
/// some of it couldn't be.
fn roll_back(t: &Path, before: &Snapshot) -> bool {
    let mut ok = true;
    for (f, d) in &before.saves {
        if fs::read(t.join(f)).ok().as_ref() != Some(d) {
            ok &= write_atomic(&t.join(f), d).is_ok();
        }
    }
    for e in fs::read_dir(t).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if is_save_name(&n) && !before.saves.iter().any(|(f, _)| f.eq_ignore_ascii_case(&n)) {
            ok &= fs::remove_file(e.path()).is_ok();
        }
    }
    ok
}

/// Puts backup `name` back: the current saves are backed up first, then the backup's files are
/// copied over them (saves made since then are removed: they are in the backup just made). All or
/// nothing: every file is written in full first, and if replacing one fails the ones already
/// replaced are put back.
pub fn restore(system: &Path, name: &str, p: &Paths) -> Result<String, String> {
    let dir = root(system).join(name);
    if !is_stamp(name) || !dir.is_dir() {
        return Err(tr("THAT BACKUP IS GONE").into());
    }
    let Snapshot { saves, user_ini, hash } = snapshot(&Paths { saves: Some(dir.join("saves")), user_ini: Some(dir.join(USER_INI)) })
        .map_err(|e| trf("CAN'T READ THE BACKUP: {0}", &[&e]))?;
    if manifest(&dir, "Hash").is_some_and(|expected| expected != hash) {
        return Err(tr("THAT BACKUP IS DAMAGED: NOTHING WAS CHANGED").into());
    }
    if saves.is_empty() && user_ini.is_none() {
        return Err(tr("THAT BACKUP IS EMPTY").into());
    }
    let target = p.saves.clone().or_else(|| manifest(&dir, "SaveDir").filter(|s| !s.is_empty()).map(PathBuf::from));
    if !saves.is_empty() && target.is_none() {
        return Err(tr("NO SAVE FOLDER: PICK ONE FIRST").into());
    }
    // The folder being overwritten is the one backed up (also when it came from backup.txt).
    let cur = Paths { saves: target.clone(), user_ini: p.user_ini.clone() };
    let not_backed = |e: String| trf("NOT RESTORED: CAN'T BACK UP THE CURRENT SAVES FIRST ({0})", &[&e]);
    let before = snapshot(&cur).map_err(not_backed)?;
    let safety = backup_of(system, &cur, &before, Some(name)).map_err(not_backed)?.or_else(|| list(system).first().map(|b| b.name.clone()));

    // Files to write, the user INI last (a failure before it leaves it as it was).
    let mut files: Vec<(PathBuf, &[u8])> = Vec::new();
    if let (Some(t), false) = (&target, saves.is_empty()) {
        files.extend(saves.iter().map(|(f, d)| (t.join(f), d.as_slice())));
    }
    let n_saves = files.len();
    if let (Some(d), Some(f)) = (&user_ini, &p.user_ini) {
        files.push((f.clone(), d));
    }
    let clean = |from: usize| files[from..].iter().for_each(|(f, _)| drop(fs::remove_file(staged(f))));
    let stage = || -> std::io::Result<()> {
        if let (Some(t), true) = (&target, n_saves > 0) {
            fs::create_dir_all(t)?;
        }
        files.iter().try_for_each(|(f, d)| fs::write(staged(f), d))
    };
    if let Err(e) = stage() {
        clean(0);
        return Err(trf("NOT RESTORED: CAN'T WRITE THE FILES ({0})", &[&e]));
    }
    let put = |i: usize| {
        let to = &files[i].0;
        fs::rename(staged(to), to).map_err(|e| {
            clean(i);
            trf("CAN'T REPLACE {0}: {1}", &[&to.display(), &e])
        })
    };
    let commit = || -> Result<(), String> {
        (0..n_saves).try_for_each(put)?;
        if let (Some(t), true) = (&target, n_saves > 0) {
            for e in fs::read_dir(t).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if is_save_name(&n) && !saves.iter().any(|(f, _)| f.eq_ignore_ascii_case(&n)) {
                    fs::remove_file(e.path()).map_err(|err| {
                        clean(n_saves);
                        trf("CAN'T REMOVE {0}: {1}", &[&e.path().display(), &err])
                    })?;
                }
            }
        }
        (n_saves..files.len()).try_for_each(put)
    };
    if let Err(e) = commit() {
        let undone = match &target {
            Some(t) if n_saves > 0 => roll_back(t, &before),
            _ => true,
        };
        if undone {
            return Err(trf("NOT RESTORED: {0}. NOTHING WAS CHANGED", &[&e]));
        }
        let at = safety.map(|n| Backup { name: n, files: 0 }.date()).unwrap_or_default();
        return Err(trf("RESTORED ONLY IN PART: {0}. THE SAVES FROM BEFORE ARE IN THE BACKUP OF {1}", &[&e, &at]));
    }
    let b = Backup { name: name.to_string(), files: 0 };
    Ok(trf("SAVES RESTORED FROM {0}", &[&b.date()]))
}

// ---------------------------------------------------------------------------------------------
// Controller type
// ---------------------------------------------------------------------------------------------

/// True if an XInput pad (Xbox 360 / One / Series, or one that acts like it) is connected.
pub fn xinput_pad_connected() -> bool {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    type GetState = unsafe extern "system" fn(u32, *mut [u32; 4]) -> u32;
    for dll in ["xinput1_4.dll", "xinput9_1_0.dll"] {
        let name = wide(dll);
        unsafe {
            let h = LoadLibraryW(name.as_ptr());
            if h.is_null() {
                continue;
            }
            let found = GetProcAddress(h, c"XInputGetState".as_ptr().cast()).map(|f| {
                let get: GetState = std::mem::transmute(f);
                // XINPUT_STATE is 16 bytes; 0 = ERROR_SUCCESS = a pad in that slot.
                (0..4).any(|slot| {
                    let mut state = [0u32; 4];
                    get(slot, &mut state) == 0
                })
            });
            FreeLibrary(h);
            if let Some(connected) = found {
                return connected;
            }
        }
    }
    false
}

fn trim(b: &[u8]) -> &[u8] {
    b.trim_ascii()
}

/// `src` (a ConvictionUserPC.ini) with [Inputs] ControllerType=KT_X360 and
/// UseXInputByDefault=True, every other byte as it was. None when they already are (keys and
/// values compared case-insensitively), or there is no [Inputs] section. A key the section lacks
/// is added after its last key.
pub fn fix_controller_bytes(src: &[u8]) -> Option<Vec<u8>> {
    if src.starts_with(&[0xFF, 0xFE]) || src.starts_with(&[0xFE, 0xFF]) {
        return None; // UTF-16: not what the game writes
    }
    let default_eol: &[u8] = if src.windows(2).any(|w| w == b"\r\n") { b"\r\n" } else { b"\n" };
    let mut out = Vec::with_capacity(src.len() + 48);
    let mut in_inputs = false;
    let mut first_done = false;
    let mut seen = false;
    let mut found = [false; 2];
    let mut changed = false;
    // End of the first [Inputs] section's last key line (offset in `out`) and its line break.
    let mut insert_at: Option<(usize, &[u8])> = None;
    let mut pos = 0;
    while pos < src.len() {
        let end = src[pos..].iter().position(|&b| b == b'\n').map_or(src.len(), |i| pos + i + 1);
        let line = &src[pos..end];
        let (body, eol) = if let Some(b) = line.strip_suffix(b"\r\n") {
            (b, &line[b.len()..])
        } else if let Some(b) = line.strip_suffix(b"\n") {
            (b, &line[b.len()..])
        } else {
            (line, &line[line.len()..])
        };
        pos = end;
        let t = trim(if out.is_empty() { body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(body) } else { body });
        if let Some(close) = t.strip_prefix(b"[").and_then(|r| r.iter().position(|&b| b == b']')) {
            if in_inputs {
                first_done = true;
            }
            in_inputs = trim(&t[1..close + 1]).eq_ignore_ascii_case(b"Inputs");
            out.extend_from_slice(line);
            if in_inputs && !first_done && !seen {
                insert_at = Some((out.len(), eol));
            }
            seen |= in_inputs;
            continue;
        }
        let eq = body.iter().position(|&b| b == b'=');
        if let (true, Some(eq)) = (in_inputs, eq) {
            let key = trim(&body[..eq]);
            if let Some(k) = PAD_KEYS.iter().position(|(n, _)| key.eq_ignore_ascii_case(n.as_bytes())) {
                found[k] = true;
                let after = &body[eq + 1..];
                let vs = eq + 1 + (after.len() - after.trim_ascii_start().len());
                let ve = (eq + 1 + after.trim_ascii_end().len()).max(vs);
                let want = PAD_KEYS[k].1.as_bytes();
                if !body[vs..ve].eq_ignore_ascii_case(want) {
                    out.extend_from_slice(&body[..vs]);
                    out.extend_from_slice(want);
                    out.extend_from_slice(&body[ve..]);
                    out.extend_from_slice(eol);
                    changed = true;
                } else {
                    out.extend_from_slice(line);
                }
            } else {
                out.extend_from_slice(line);
            }
            if !first_done && !key.is_empty() {
                insert_at = Some((out.len(), eol));
            }
            continue;
        }
        out.extend_from_slice(line);
    }
    if !seen {
        return None;
    }
    let missing: Vec<_> = PAD_KEYS.iter().zip(found).filter(|(_, f)| !f).map(|(k, _)| k).collect();
    if let (false, Some((at, eol))) = (missing.is_empty(), insert_at) {
        let mut add = Vec::new();
        for (k, v) in missing {
            if eol.is_empty() {
                // The line before has no line break: it is the end of the file.
                add.extend_from_slice(default_eol);
                add.extend_from_slice(format!("{k}={v}").as_bytes());
            } else {
                add.extend_from_slice(format!("{k}={v}").as_bytes());
                add.extend_from_slice(eol);
            }
        }
        out.splice(at..at, add);
        changed = true;
    }
    changed.then_some(out)
}

/// Sets the Xbox pad type in the user INI when an XInput pad is connected and it names another.
/// Ok(true): the file was changed. Does nothing if the file or its [Inputs] section is missing.
pub fn fix_controller(p: &Paths) -> Result<bool, String> {
    let Some(path) = &p.user_ini else { return Ok(false) };
    let Ok(bytes) = fs::read(path) else { return Ok(false) };
    let Some(out) = fix_controller_bytes(&bytes) else { return Ok(false) };
    if !xinput_pad_connected() {
        return Ok(false);
    }
    write_atomic(path, &out).map(|_| true)
}

/// Everything PLAY does before the game starts: back up, then fix the pad type. Never stops the
/// launch: returns a line for the status bar ("" if there is nothing to say) and whether it is an
/// error.
pub fn before_play(system: &Path, p: &Paths) -> (String, bool) {
    let mut notes = Vec::new();
    let mut err = false;
    if let Err(e) = backup(system, p) {
        notes.push(trf("SAVE BACKUP FAILED: {0}", &[&e]));
        err = true;
    }
    match fix_controller(p) {
        Ok(true) => notes.push(tr("CONTROLLER FIXED: SET TO XBOX LAYOUT").to_string()),
        Ok(false) => {}
        Err(e) => {
            notes.push(trf("CAN'T FIX THE CONTROLLER TYPE: {0}", &[&e]));
            err = true;
        }
    }
    (notes.join(" · "), err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sccmm-saves-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn fix(s: &str) -> Option<String> {
        fix_controller_bytes(s.as_bytes()).map(|b| String::from_utf8(b).unwrap())
    }

    #[test]
    fn controller_fix_keeps_everything_else() {
        let src = "[SystemValidation]\r\nRunValidation=False\r\n\r\n[Engine.Odd Name]\r\nControllerType=KT_LOGITECH\r\n\r\n[Inputs]\r\nControllerType=KT_LOGITECH_RUMBLEPAD2\r\nKeyboardLayout=KT_AZERTY\r\nUseXInputByDefault=False\r\n\r\n[ Video ]\r\nRes=1920x1080 \r\n";
        let want = src.replace("ControllerType=KT_LOGITECH_RUMBLEPAD2", "ControllerType=KT_X360").replace("UseXInputByDefault=False", "UseXInputByDefault=True");
        assert_eq!(fix(src).unwrap(), want);
        // Already right: nothing to write.
        assert_eq!(fix(&want), None);
    }

    #[test]
    fn controller_fix_mixed_line_endings_and_case() {
        // The real file can have CRLF at the top and bare LF further down.
        let src = "[SystemValidation]\r\nLastAdapterNumber=0\r\n\r\n[inputs]\ncontrollertype = KT_LOGITECH \nKeyboardLayout=KT_DEFAULT\nusexinputbydefault=false\n";
        let want = "[SystemValidation]\r\nLastAdapterNumber=0\r\n\r\n[inputs]\ncontrollertype = KT_X360 \nKeyboardLayout=KT_DEFAULT\nusexinputbydefault=True\n";
        assert_eq!(fix(src).unwrap(), want);
        assert_eq!(fix("[Inputs]\r\nControllerType=kt_x360\r\nUseXInputByDefault=TRUE\r\n"), None);
    }

    #[test]
    fn controller_fix_missing_section_or_keys() {
        assert_eq!(fix("[Video]\r\nControllerType=KT_LOGITECH\r\n"), None);
        assert_eq!(fix(""), None);
        // Section without the keys: they are added after its last key, with its line breaks.
        assert_eq!(
            fix("[Inputs]\r\nKeyboardLayout=KT_DEFAULT\r\n\r\n[Video]\r\nA=1\r\n").unwrap(),
            "[Inputs]\r\nKeyboardLayout=KT_DEFAULT\r\nControllerType=KT_X360\r\nUseXInputByDefault=True\r\n\r\n[Video]\r\nA=1\r\n"
        );
        // Last line without a line break.
        assert_eq!(fix("[Inputs]\nControllerType=KT_LOGITECH").unwrap(), "[Inputs]\nControllerType=KT_X360\nUseXInputByDefault=True");
        // UTF-8 BOM before the section header stays.
        assert_eq!(fix("\u{feff}[Inputs]\nControllerType=KT_X360\nUseXInputByDefault=False\n").unwrap(), "\u{feff}[Inputs]\nControllerType=KT_X360\nUseXInputByDefault=True\n");
    }

    #[test]
    fn controller_fix_on_file() {
        let d = tmp("pad");
        let p = Paths { saves: None, user_ini: Some(d.join(USER_INI)) };
        // No file: nothing happens.
        assert_eq!(fix_controller(&p), Ok(false));
        assert!(!d.join(USER_INI).exists());
        fs::write(d.join(USER_INI), "[Inputs]\r\nControllerType=KT_X360\r\nUseXInputByDefault=True\r\n").unwrap();
        assert_eq!(fix_controller(&p), Ok(false));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn finds_save_folders() {
        let d = tmp("find");
        fs::create_dir_all(d.join("a/x/2")).unwrap();
        fs::create_dir_all(d.join("b/y/2")).unwrap();
        fs::create_dir_all(d.join("c/z/2")).unwrap();
        fs::write(d.join("a/x/2/1.save"), b"old").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        fs::write(d.join("b/y/2/12.SAVE"), b"new").unwrap();
        fs::write(d.join("c/z/2/notes.save"), b"not a save").unwrap();
        let found = newest(subdirs(&d).flat_map(|a| subdirs(&a).collect::<Vec<_>>()).map(|b| b.join("2")));
        assert_eq!(found, Some(d.join("b").join("y").join("2")));
        assert!(save_time(&d.join("c/z/2")).is_none());
        assert!(is_save_name("1.save") && is_save_name("20.Save") && !is_save_name(".save") && !is_save_name("1a.save"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn backup_dedupe_prune_and_restore() {
        let d = tmp("bk");
        let sys = d.join("system");
        let saves = d.join("2");
        fs::create_dir_all(&sys).unwrap();
        fs::create_dir_all(&saves).unwrap();
        let p = Paths { saves: Some(saves.clone()), user_ini: Some(d.join(USER_INI)) };
        // Nothing there yet: no backup.
        assert_eq!(backup(&sys, &p), Ok(None));
        fs::write(saves.join("1.save"), b"one").unwrap();
        fs::write(d.join(USER_INI), b"[Inputs]\r\nControllerType=KT_LOGITECH\r\n").unwrap();
        let first = backup(&sys, &p).unwrap().expect("first backup");
        assert!(is_stamp(&first), "{first}");
        // Unchanged: no new backup.
        assert_eq!(backup(&sys, &p), Ok(None));
        let l = list(&sys);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].files, 2);
        // Changed: a second one (numbered above the first), newest first.
        fs::write(saves.join("2.save"), b"two").unwrap();
        let second = backup(&sys, &p).unwrap().expect("second backup");
        assert_ne!(first, second);
        assert_eq!(list(&sys)[0].name, second);
        assert_eq!(list(&sys)[0].files, 3);

        // Restore the first: the current state is backed up, 2.save goes, the INI comes back.
        fs::write(saves.join("1.save"), b"changed").unwrap();
        fs::write(d.join(USER_INI), b"[Inputs]\r\nControllerType=KT_X360\r\n").unwrap();
        let msg = restore(&sys, &first, &p).unwrap();
        assert!(msg.starts_with("SAVES RESTORED FROM "), "{msg}");
        assert_eq!(fs::read(saves.join("1.save")).unwrap(), b"one");
        assert!(!saves.join("2.save").exists());
        assert_eq!(fs::read(d.join(USER_INI)).unwrap(), b"[Inputs]\r\nControllerType=KT_LOGITECH\r\n");
        let l = list(&sys);
        assert_eq!(l.len(), 3);
        let pre = &l[0];
        assert_eq!(fs::read(root(&sys).join(&pre.name).join("saves").join("1.save")).unwrap(), b"changed");

        // Only the newest KEEP stay.
        for i in 0..25 {
            fs::write(saves.join("1.save"), format!("v{i}")).unwrap();
            backup(&sys, &p).unwrap().expect("changed");
        }
        let l = list(&sys);
        assert_eq!(l.len(), KEEP);
        assert!(l.windows(2).all(|w| order(&w[0].name) > order(&w[1].name)));
        assert!(!fs::read_dir(root(&sys)).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp")));
        assert_eq!(restore(&sys, "nope", &p), Err("THAT BACKUP IS GONE".into()));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn damaged_backup_is_refused_and_replaced_by_a_fresh_copy() {
        let d = tmp("damaged");
        let sys = d.join("system");
        let saves = d.join("2");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("1.save"), b"original").unwrap();
        fs::write(saves.join("2.save"), b"second").unwrap();
        let p = Paths { saves: Some(saves.clone()), user_ini: None };
        let first = backup(&sys, &p).unwrap().unwrap();
        // A missing file is corruption too; restoring it must not delete that current save.
        fs::remove_file(root(&sys).join(&first).join("saves/2.save")).unwrap();
        assert!(restore(&sys, &first, &p).unwrap_err().contains("DAMAGED"));
        assert_eq!(fs::read(saves.join("2.save")).unwrap(), b"second");
        assert_eq!(list(&sys).len(), 1, "failure must precede safety backup/pruning");
        // Matching manifest hashes alone must not suppress a new, intact backup.
        let fresh = backup(&sys, &p).unwrap().unwrap();
        assert_ne!(first, fresh);
        fs::write(saves.join("1.save"), b"current").unwrap();
        fs::write(root(&sys).join(&fresh).join("saves/1.save"), b"truncated").unwrap();
        assert!(restore(&sys, &fresh, &p).unwrap_err().contains("DAMAGED"));
        assert_eq!(fs::read(saves.join("1.save")).unwrap(), b"current");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn unreadable_player_settings_never_count_as_a_complete_backup() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = tmp("unreadable");
        let sys = d.join("system");
        let ini = d.join(USER_INI);
        fs::write(&ini, b"settings").unwrap();
        let p = Paths { saves: None, user_ini: Some(ini.clone()) };
        let first = backup(&sys, &p).unwrap().unwrap();
        let handle = fs::OpenOptions::new().read(true).share_mode(0).open(&ini).unwrap();
        assert!(backup(&sys, &p).is_err());
        assert!(restore(&sys, &first, &p).unwrap_err().contains("CAN'T BACK UP"));
        drop(handle);
        assert_eq!(fs::read(&ini).unwrap(), b"settings");
        assert_eq!(list(&sys).len(), 1);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn stamps() {
        assert!(is_stamp("2026-11-13_011530"));
        assert!(is_stamp("2026-11-13_011530-12"));
        assert!(!is_stamp("2026-11-13_011530.tmp"));
        assert!(!is_stamp("2026-11-13_01153"));
        assert!(!is_stamp("2026-11-13_011530-"));
        assert!(!is_stamp("2026-11-13_011530-\u{e9}"));
        assert!(!is_stamp("_2026-11-13_011530"));
        assert!(!is_stamp("000012_2026-11-13_011530.tmp"));
        assert!(!is_stamp("../2026-11-13_011530"));
        assert!(is_stamp("000012_2026-11-13_011530"));
        assert!(is_stamp(&now_stamp()));
        assert_eq!(Backup { name: "2026-11-13_011530-2".into(), files: 0 }.date(), "2026-11-13 01:15:30");
        assert_eq!(Backup { name: "000007_2026-11-13_011530".into(), files: 0 }.date(), "2026-11-13 01:15:30");
        // Numbered ones come after every old one, whatever the times; -10 after -9.
        assert!(order("000001_2000-01-01_000000") > order("2099-01-01_000000-5"));
        assert!(order("10_2000-01-01_000000") > order("9_2099-01-01_000000"));
        assert!(order("2026-11-13_011530-10") > order("2026-11-13_011530-9"));
    }

    /// A save the game holds open can't be replaced: nothing changes, nothing is left behind.
    #[test]
    fn restore_is_all_or_nothing() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = tmp("locked");
        let sys = d.join("system");
        let saves = d.join("2");
        fs::create_dir_all(&saves).unwrap();
        let ini = d.join(USER_INI);
        let p = Paths { saves: Some(saves.clone()), user_ini: Some(ini.clone()) };
        for i in 1..=5 {
            fs::write(saves.join(format!("{i}.save")), format!("old{i}")).unwrap();
        }
        fs::write(&ini, b"OLD").unwrap();
        let first = backup(&sys, &p).unwrap().unwrap();
        let now = |i: usize| fs::read_to_string(saves.join(format!("{i}.save"))).unwrap_or_default();
        for i in 1..=6 {
            fs::write(saves.join(format!("{i}.save")), format!("new{i}")).unwrap();
        }
        fs::write(&ini, b"NEW").unwrap();
        // Shared for reading only, like a running game.
        let h = fs::OpenOptions::new().read(true).share_mode(1).open(saves.join("3.save")).unwrap();
        let e = restore(&sys, &first, &p).unwrap_err();
        drop(h);
        assert!(e.starts_with("NOT RESTORED") && e.contains("NOTHING WAS CHANGED"), "{e}");
        assert_eq!((1..=6).map(now).collect::<Vec<_>>(), (1..=6).map(|i| format!("new{i}")).collect::<Vec<_>>());
        assert_eq!(fs::read(&ini).unwrap(), b"NEW");
        let left = |dir: &Path| fs::read_dir(dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".sccmm-restore"));
        assert!(!left(&saves) && !left(&d));
        // The current state was backed up before trying.
        assert_eq!(fs::read(root(&sys).join(&list(&sys)[0].name).join("saves/6.save")).unwrap(), b"new6");
        // Unlocked: it goes through.
        restore(&sys, &first, &p).unwrap();
        assert_eq!((1..=5).map(now).collect::<Vec<_>>(), (1..=5).map(|i| format!("old{i}")).collect::<Vec<_>>());
        assert!(!saves.join("6.save").exists());
        assert_eq!(fs::read(&ini).unwrap(), b"OLD");
        let _ = fs::remove_dir_all(&d);
    }

    /// Old backups named by a clock that was ahead, or many in one second: the new one is still
    /// the newest and is kept; the oldest go.
    #[test]
    fn new_backups_survive_odd_clocks() {
        let d = tmp("clock");
        let sys = d.join("system");
        let saves = d.join("2");
        fs::create_dir_all(&saves).unwrap();
        let p = Paths { saves: Some(saves.clone()), user_ini: None };
        for i in 0..KEEP + 3 {
            let b = root(&sys).join(format!("2099-01-01_0000{i:02}"));
            fs::create_dir_all(b.join("saves")).unwrap();
            fs::write(b.join("saves/1.save"), b"old").unwrap();
        }
        fs::write(saves.join("1.save"), b"a").unwrap();
        let first = backup(&sys, &p).unwrap().unwrap();
        let l = list(&sys);
        assert_eq!(l.len(), KEEP);
        assert_eq!(l[0].name, first);
        assert!(!l.iter().any(|b| b.name == "2099-01-01_000000"));
        // The safety backup restore makes first survives too.
        fs::write(saves.join("1.save"), b"b").unwrap();
        restore(&sys, "2099-01-01_000022", &p).unwrap();
        let l = list(&sys);
        assert_eq!(fs::read(root(&sys).join(&l[0].name).join("saves/1.save")).unwrap(), b"b");
        assert_eq!(fs::read(saves.join("1.save")).unwrap(), b"old");
        // Many in about a second: all distinct, the last is the newest.
        let mut made = Vec::new();
        for i in 0..60 {
            fs::write(saves.join("1.save"), format!("s{i}")).unwrap();
            made.push(backup(&sys, &p).unwrap().unwrap());
        }
        let last = made.last().unwrap().clone();
        made.sort();
        made.dedup();
        assert_eq!(made.len(), 60);
        let l = list(&sys);
        assert_eq!(l.len(), KEEP);
        assert_eq!(l[0].name, last);
        assert_eq!(fs::read(root(&sys).join(&last).join("saves/1.save")).unwrap(), b"s59");
        let _ = fs::remove_dir_all(&d);
    }
}
