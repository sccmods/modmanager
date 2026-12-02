//! Named profiles: which mods are on and every value in their INIs. Kept in
//! `<system>\.sccmodmanager\profiles.json`. The active profile is whatever is on disk; switching
//! stores the disk in it and writes the other one back. Values go onto the INIs as they are now
//! (same section, key and occurrence), so keys a mod update added are kept.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::i18n::{tr, trf};
use crate::ini::IniFile;
use crate::mods;

pub const DEFAULT: &str = crate::i18n::mark("DEFAULT");
pub const MAX_NAME: usize = 24;

/// Shown for a profile with no username of its own (the game's own name is left alone then).
pub const UNSET_USERNAME: &str = "Player";

/// Display names only: never used as a path, command, or account identifier. Empty means the
/// profile has none, so the name already in the game's settings is kept.
pub fn sanitize_username(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        if out.len() >= MAX_NAME { break; }
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
            out.push(c);
        } else if c == ' ' && !out.is_empty() && !out.ends_with(' ') {
            out.push(c);
        }
    }
    out.trim_end().into()
}

fn read_username<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    String::deserialize(d).map(|s| sanitize_username(&s))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModState {
    pub on: bool,
    /// (section, key, value) in file order.
    #[serde(default)]
    pub values: Vec<(String, String, String)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    /// Empty: none chosen, the game keeps the name it has.
    #[serde(default, deserialize_with = "read_username")]
    pub username: String,
    /// Mod file stem -> its state. Empty until the profile is first left.
    #[serde(default)]
    pub mods: BTreeMap<String, ModState>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Store {
    pub active: String,
    pub profiles: Vec<Profile>,
}

impl Default for Store {
    fn default() -> Self {
        Store { active: DEFAULT.into(), profiles: vec![Profile { name: DEFAULT.into(), username: String::new(), mods: BTreeMap::new() }] }
    }
}

fn path(system: &Path) -> PathBuf {
    system.join(crate::install::STATE_DIR).join("profiles.json")
}

/// Applies the selected display name to the game's existing player settings. Does not
/// change account identifiers, save locations, or the remote co-op player's name. Empty (and
/// nothing written) when the active profile has no username of its own.
pub fn prepare_player(system: &Path, user_ini: Option<&Path>) -> Result<String, String> {
    let store = Store::try_load(system)?;
    let username = sanitize_username(&store.profiles[store.active_index()].username);
    if username.is_empty() {
        return Ok(username);
    }
    let mut paths = vec![system.join("ConvictionUser.ini"), system.join("ConvictionUserPC.ini")];
    if let Some(p) = user_ini { if !paths.iter().any(|q| q == p) { paths.push(p.to_path_buf()); } }
    for p in paths {
        let mut ini = match IniFile::load(&p) {
            Ok(ini) => ini,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(trf("CAN'T READ {0}: {1}", &[&p.display(), &e])),
        };
        let indices: Vec<_> = ini.entries.iter().enumerate().filter(|(_, e)|
            e.section.eq_ignore_ascii_case("DefaultPlayer") && e.key.eq_ignore_ascii_case("Name")
        ).map(|(i, _)| i).collect();
        // These files normally have this key. Avoid inventing new sections in an
        // unfamiliar user configuration.
        if indices.is_empty() { continue; }
        if indices.iter().all(|&i| ini.entries[i].value == username) { continue; }
        let backup = p.with_extension("ini.username-original");
        if !backup.exists() {
            std::fs::copy(&p, &backup).map_err(|e| trf("CAN'T READ {0}: {1}", &[&p.display(), &e]))?;
        }
        for i in indices { ini.set(i, &username); }
        ini.save().map_err(|e| trf("CAN'T READ {0}: {1}", &[&p.display(), &e]))?;
    }
    Ok(username)
}

/// The file's JSON, after a UTF-8 BOM or as UTF-16 with a BOM (as some editors save it).
fn parse(b: &[u8]) -> Option<Store> {
    let wide = |be: bool| String::from_utf16(&b[2..].as_chunks().0.iter().map(|&c| if be { u16::from_be_bytes(c) } else { u16::from_le_bytes(c) }).collect::<Vec<_>>()).ok();
    let text = match b {
        [0xFF, 0xFE, ..] => wide(false)?,
        [0xFE, 0xFF, ..] => wide(true)?,
        _ => String::from_utf8(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b).to_vec()).ok()?,
    };
    serde_json::from_str(&text).ok()
}

/// Moves a profiles.json that can't be read to `profiles.json.bad` (`.bad2`... if that is taken),
/// so the next save can't wipe the profiles in it.
fn set_aside(p: &Path) -> Result<PathBuf, String> {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let to = (1..100).map(|n| p.with_file_name(if n == 1 { format!("{name}.bad") } else { format!("{name}.bad{n}") })).find(|b| !b.exists());
    let to = to.ok_or_else(|| trf("{0} IS DAMAGED: DELETE THE OLD .BAD COPIES", &[&p.display()]))?;
    std::fs::rename(p, &to).map_err(|e| trf("{0} IS DAMAGED AND CAN'T BE MOVED ASIDE: {1}", &[&p.display(), &e]))?;
    Ok(to)
}

impl Store {
    /// Like `try_load`, but empty when the file can't be read (it is set aside first, if damaged).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn load(system: &Path) -> Store {
        Store::try_load(system).unwrap_or_default()
    }

    /// The stored profiles (the default ones if there is no file). A damaged file is moved to
    /// `profiles.json.bad` and Err says so.
    pub fn try_load(system: &Path) -> Result<Store, String> {
        let p = path(system);
        let mut s = match std::fs::read(&p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Store::default(),
            Err(e) => return Err(trf("CAN'T READ {0}: {1}", &[&p.display(), &e])),
            Ok(b) => match parse(&b) {
                Some(s) => s,
                None => return Err(trf("PROFILES WERE DAMAGED: KEPT AS {0}", &[&set_aside(&p)?.display()])),
            },
        };
        if s.profiles.is_empty() {
            s = Store::default();
        }
        if s.find(&s.active).is_none() {
            s.active = s.profiles[0].name.clone();
        }
        Ok(s)
    }

    /// Never over a file that couldn't be read: a damaged one is set aside first.
    pub fn save(&self, system: &Path) -> Result<(), String> {
        let p = path(system);
        match std::fs::read(&p) {
            Ok(b) if parse(&b).is_none() => {
                set_aside(&p)?;
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(trf("CAN'T READ {0}: {1}", &[&p.display(), &e])),
            _ => {}
        }
        let mut clean = self.clone();
        for profile in &mut clean.profiles { profile.username = sanitize_username(&profile.username); }
        crate::install::write_atomic(&p, &serde_json::to_vec_pretty(&clean).unwrap())
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.profiles.iter().position(|p| p.name.eq_ignore_ascii_case(name))
    }

    pub fn active_index(&self) -> usize {
        self.find(&self.active).unwrap_or(0)
    }

    /// "PROFILE 2", "PROFILE 3"...: the first one not taken.
    pub fn new_name(&self) -> String {
        (2..).map(|n| trf("PROFILE {0}", &[&n])).find(|n| self.find(n).is_none()).unwrap()
    }

    /// Why `name` can't be the name of profile `i`, if it can't.
    pub fn bad_name(&self, i: usize, name: &str) -> Option<&'static str> {
        if name.is_empty() {
            return Some(tr("A PROFILE NEEDS A NAME"));
        }
        if name.chars().count() > MAX_NAME || !name.chars().all(crate::text::allowed) {
            return Some(tr("THAT NAME CAN'T BE USED"));
        }
        match self.find(name) {
            Some(j) if j != i => Some(tr("THERE IS ALREADY A PROFILE WITH THAT NAME")),
            _ => None,
        }
    }
}

/// An INI that will never read as text (UTF-16, too big) or is gone: nothing can be read from or
/// written to it, but nothing is lost either.
fn unusable(e: &std::io::Error) -> bool {
    matches!(e.kind(), std::io::ErrorKind::InvalidData | std::io::ErrorKind::NotFound)
}

/// What the mods in `scripts` are set to now. A mod whose INI can't be read as text keeps its
/// values from `previous` (what the profile had stored). Err if an INI can't be read right now
/// (locked, no access), so a profile is never stored with its values missing.
pub fn snapshot(scripts: &Path, previous: &BTreeMap<String, ModState>) -> Result<BTreeMap<String, ModState>, String> {
    let mut out = BTreeMap::new();
    for m in mods::scan(scripts) {
        let values = match &m.ini {
            None => Vec::new(),
            Some(p) => match IniFile::load(p) {
                Ok(f) => f.entries.into_iter().map(|e| (e.section, e.key, e.value)).collect(),
                Err(e) if unusable(&e) => previous.get(&m.name).map(|s| s.values.clone()).unwrap_or_default(),
                Err(e) => return Err(trf("CAN'T READ {0}: {1}", &[&p.display(), &e])),
            },
        };
        out.insert(m.name, ModState { on: m.enabled, values });
    }
    Ok(out)
}

/// Puts `want` on disk: writes the values that differ and switches mods on or off. Mods that
/// aren't in `want` (installed since) are left as they are. Ok: how many values were left out as
/// they can't go in an INI (see `left_out`). Err: what couldn't be read, written or switched,
/// after everything else is done.
pub fn apply(scripts: &Path, want: &BTreeMap<String, ModState>) -> Result<usize, String> {
    let (mut failed, mut skipped) = (Vec::new(), 0);
    for mut m in mods::scan(scripts) {
        let Some(s) = want.get(&m.name) else { continue };
        if let Some(p) = m.ini.clone() {
            match IniFile::load(&p) {
                Ok(mut f) => {
                    let (changed, bad) = set_values(&mut f, &s.values);
                    skipped += bad;
                    if changed {
                        if let Err(e) = f.save() {
                            failed.push(trf("CAN'T WRITE {0}: {1}", &[&p.display(), &e]));
                            continue;
                        }
                    }
                }
                Err(e) if unusable(&e) => skipped += s.values.len(),
                Err(e) => {
                    failed.push(trf("CAN'T READ {0}: {1}", &[&p.display(), &e]));
                    continue;
                }
            }
        }
        if m.enabled != s.on && m.set_enabled(s.on).is_err() {
            failed.push(trf("COULDN'T SWITCH {0}", &[&m.title]));
        }
    }
    if failed.is_empty() { Ok(skipped) } else { Err(failed.join(" · ")) }
}

/// The note for `apply`'s count of values left out, if there were any.
pub fn left_out(skipped: usize) -> Option<String> {
    (skipped > 0).then(|| trf("{0} VALUES LEFT OUT: THEY CAN'T GO IN AN INI", &[&skipped]))
}

/// After a change failed with `why`: puts `before` back on disk. The error, plus what couldn't be
/// put back.
fn undo(scripts: &Path, before: &BTreeMap<String, ModState>, why: String) -> String {
    match apply(scripts, before) {
        Ok(_) => why,
        Err(e) => format!("{why} · {e}"),
    }
}

/// Stores what is on disk in the active profile, puts profile `to` on disk, makes it active and
/// saves the profiles. Ok: a note on values left out, if any. On Err `store` is as it was and the
/// mods are put back as they were (the error also says what couldn't be).
pub fn switch(scripts: &Path, system: &Path, store: &mut Store, to: usize) -> Result<Option<String>, String> {
    let mut next = store.clone();
    let a = next.active_index();
    let before = snapshot(scripts, &next.profiles[a].mods)?;
    next.profiles[a].mods = before.clone();
    let skipped = match apply(scripts, &next.profiles[to].mods) {
        Ok(n) => n,
        Err(e) => return Err(undo(scripts, &before, e)),
    };
    next.active = next.profiles[to].name.clone();
    if let Err(e) = next.save(system) {
        return Err(undo(scripts, &before, e));
    }
    *store = next;
    Ok(left_out(skipped))
}

/// A new profile with what is on disk now (stored in the active one too), made active and saved.
/// Ok: its name. On Err `store` is as it was.
pub fn copy_active(scripts: &Path, system: &Path, store: &mut Store) -> Result<String, String> {
    let mut next = store.clone();
    let a = next.active_index();
    let now = snapshot(scripts, &next.profiles[a].mods)?;
    next.profiles[a].mods = now.clone();
    let name = next.new_name();
    let username = next.profiles[a].username.clone();
    next.profiles.push(Profile { name: name.clone(), username, mods: now });
    next.active = name.clone();
    next.save(system)?;
    *store = next;
    Ok(name)
}

/// Sets each (section, key, value), matched by occurrence. Returns whether anything changed and
/// how many values were left out as they can't be written to an INI.
fn set_values(f: &mut IniFile, values: &[(String, String, String)]) -> (bool, usize) {
    let key = |s: &str, k: &str| (s.to_ascii_lowercase(), k.to_ascii_lowercase());
    // (section, key) -> its entries in file order, and how many values have used them.
    let mut at: HashMap<(String, String), (Vec<usize>, usize)> = HashMap::new();
    for (i, e) in f.entries.iter().enumerate() {
        at.entry(key(&e.section, &e.key)).or_default().0.push(i);
    }
    let (mut changed, mut skipped) = (false, 0);
    for (sec, k, v) in values {
        let Some((idx, n)) = at.get_mut(&key(sec, k)) else { continue };
        let i = idx.get(*n).copied();
        *n += 1;
        let Some(i) = i.filter(|&i| f.entries[i].value != v.trim()) else { continue };
        // Line breaks would add lines, other characters turn into `?`.
        if !crate::text::valid_value(v) {
            skipped += 1;
            continue;
        }
        f.set(i, v);
        changed = true;
    }
    (changed, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_values_and_mods() {
        let dir = std::env::temp_dir().join(format!("sccmm-prof-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ConvictionA.asi"), b"").unwrap();
        std::fs::write(dir.join("ConvictionA.ini"), "[S]\r\n; tip\r\nX=1\r\nY=2\r\n").unwrap();
        let first = snapshot(&dir, &BTreeMap::new()).unwrap();
        assert!(first["ConvictionA"].on);

        // Change everything, plus a key a mod update adds.
        std::fs::write(dir.join("ConvictionA.ini"), "[S]\r\n; tip\r\nX=5\r\nY=2\r\nZ=9\r\n").unwrap();
        std::fs::rename(dir.join("ConvictionA.asi"), dir.join("ConvictionA.asi.disabled")).unwrap();
        assert!(!snapshot(&dir, &BTreeMap::new()).unwrap()["ConvictionA"].on);

        assert_eq!(apply(&dir, &first), Ok(0));
        assert!(dir.join("ConvictionA.asi").is_file());
        assert_eq!(std::fs::read_to_string(dir.join("ConvictionA.ini")).unwrap(), "[S]\r\n; tip\r\nX=1\r\nY=2\r\nZ=9\r\n");

        // A bad value is left out, the rest still goes on, and the count is a note, not a failure.
        let mut bad = first.clone();
        let vals = &mut bad.get_mut("ConvictionA").unwrap().values;
        vals[0].2 = "3\nW=4".into();
        vals[1].2 = "8".into();
        assert_eq!(apply(&dir, &bad), Ok(1));
        assert_eq!(left_out(1), Some("1 VALUES LEFT OUT: THEY CAN'T GO IN AN INI".into()));
        assert_eq!(left_out(0), None);
        assert_eq!(std::fs::read_to_string(dir.join("ConvictionA.ini")).unwrap(), "[S]\r\n; tip\r\nX=1\r\nY=8\r\nZ=9\r\n");
        std::fs::remove_dir_all(&dir).ok();
    }

    fn ini(text: &str) -> IniFile {
        IniFile::parse(PathBuf::from("t.ini"), text, None)
    }

    #[test]
    fn values_by_occurrence_at_scale() {
        // Duplicate keys: the nth value goes to the nth entry; sections and keys any case.
        let mut f = ini("[S]\r\nA=1\r\nA=2\r\n[T]\r\nA=3\r\n");
        let v = |s: &str, k: &str, x: &str| (s.to_string(), k.to_string(), x.to_string());
        assert_eq!(set_values(&mut f, &[v("s", "a", "1"), v("S", "A", "9"), v("t", "A", "8"), v("S", "A", "7"), v("X", "A", "6")]), (true, 0));
        assert_eq!(String::from_utf8(f.to_bytes()).unwrap(), "[S]\r\nA=1\r\nA=9\r\n[T]\r\nA=8\r\n");
        assert_eq!(set_values(&mut f, &[v("S", "A", "1")]), (false, 0));
        // Values that would add lines or lose characters are left out and counted.
        let bad = [v("S", "A", "1\r\n[Evil]\r\nB=2"), v("S", "A", "\u{65e5}"), v("T", "A", "ok")];
        assert_eq!(set_values(&mut f, &bad), (true, 2));
        assert_eq!(String::from_utf8(f.to_bytes()).unwrap(), "[S]\r\nA=1\r\nA=9\r\n[T]\r\nA=ok\r\n");

        let n = 20_000;
        let text: String = (0..n).map(|i| format!("[Section{}]\r\nKey{i}=0\r\n", i / 100)).collect();
        let mut f = ini(&text);
        let values: Vec<_> = (0..n).map(|i| (format!("SECTION{}", i / 100), format!("key{i}"), i.to_string())).collect();
        let t = std::time::Instant::now();
        assert_eq!(set_values(&mut f, &values), (true, 0));
        assert!(t.elapsed() < std::time::Duration::from_secs(1), "{:?}", t.elapsed());
        assert_eq!(f.entries[n - 1].value, (n - 1).to_string());
    }

    #[test]
    fn damaged_file_is_kept() {
        let sys = std::env::temp_dir().join(format!("sccmm-prof-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&sys);
        std::fs::create_dir_all(sys.join(crate::install::STATE_DIR)).unwrap();
        let p = path(&sys);
        let bad = p.with_file_name("profiles.json.bad");
        // No file: the default, no error.
        assert_eq!(Store::try_load(&sys).unwrap().profiles.len(), 1);
        // BOM and UTF-16 read fine.
        let json = r#"{"active":"MINE","profiles":[{"name":"DEFAULT"},{"name":"MINE"}]}"#;
        for b in [[b"\xEF\xBB\xBF".as_slice(), json.as_bytes()].concat(), [vec![0xFF, 0xFE], json.encode_utf16().flat_map(u16::to_le_bytes).collect()].concat()] {
            std::fs::write(&p, b).unwrap();
            assert_eq!(Store::try_load(&sys).unwrap().active, "MINE");
        }
        // Truncated: set aside, Err, and the next save leaves the copy alone.
        let cut = &json[..json.len() - 3];
        std::fs::write(&p, cut).unwrap();
        let e = Store::try_load(&sys).unwrap_err();
        assert!(e.contains("profiles.json.bad"), "{e}");
        assert_eq!(std::fs::read_to_string(&bad).unwrap(), cut);
        Store::default().save(&sys).unwrap();
        assert_eq!(std::fs::read_to_string(&bad).unwrap(), cut);
        // Wrong type, and a .bad already there: a second copy; saving over a damaged file sets
        // it aside too.
        std::fs::write(&p, r#"{"active":1}"#).unwrap();
        assert!(Store::try_load(&sys).is_err());
        assert_eq!(std::fs::read_to_string(p.with_file_name("profiles.json.bad2")).unwrap(), r#"{"active":1}"#);
        std::fs::write(&p, "[]").unwrap();
        assert_eq!(Store::load(&sys).profiles.len(), 1);
        std::fs::write(&p, "{").unwrap();
        Store::default().save(&sys).unwrap();
        assert_eq!(std::fs::read_to_string(p.with_file_name("profiles.json.bad4")).unwrap(), "{");
        assert!(Store::try_load(&sys).is_ok());
        std::fs::remove_dir_all(&sys).ok();
    }

    #[test]
    fn names() {
        let mut s = Store::default();
        assert_eq!(s.new_name(), "PROFILE 2");
        s.profiles.push(Profile { name: "PROFILE 2".into(), username: String::new(), mods: BTreeMap::new() });
        assert_eq!(s.new_name(), "PROFILE 3");
        assert!(s.bad_name(1, "default").is_some());
        assert!(s.bad_name(0, "Default").is_none());
        assert!(s.bad_name(1, "").is_some());
    }

    #[test]
    fn usernames_are_bounded_and_cannot_inject_ini_or_paths() {
        for raw in ["", "../\\:\r\n", "\u{202e}\u{1f600}", "a\r\n[Evil]\nX=1", "  Sam   Fisher  ", &"a".repeat(200)] {
            let clean = sanitize_username(raw);
            assert!(clean.len() <= MAX_NAME);
            assert!(clean.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-')));
            assert_eq!(clean, sanitize_username(&clean));
        }
        assert_eq!(sanitize_username("  Sam   Fisher  "), "Sam Fisher");
        // Nothing usable: no username, so the game's own name is kept.
        assert_eq!(sanitize_username("\r\n/\\"), "");
        assert_eq!(sanitize_username(""), "");
        let old = parse(br#"{"active":"DEFAULT","profiles":[{"name":"DEFAULT"}]}"#).unwrap();
        assert_eq!(old.profiles[0].username, "");
        assert_eq!(Store::default().profiles[0].username, "");
        let hostile = parse(br#"{"active":"DEFAULT","profiles":[{"name":"DEFAULT","username":"Sam\n[Bad]\\/"}]}"#).unwrap();
        assert_eq!(hostile.profiles[0].username, "SamBad");
    }

    #[test]
    fn player_settings_follow_active_profile_without_moving_saves() {
        let sys = std::env::temp_dir().join(format!("sccmm-username-{}", std::process::id()));
        std::fs::create_dir_all(sys.join(crate::install::STATE_DIR)).unwrap();
        let user = sys.join("ConvictionUserPC.ini");
        let original = b"[DefaultPlayer]\r\nName=Original\r\nTeam=1\r\n[NetPlayer]\r\nName=Friend\r\n";
        std::fs::write(&user, original).unwrap();
        let mut store = Store::default();
        store.profiles[0].username = "Sam\n[Bad]/\\".into();
        store.profiles.push(Profile { name: "SECOND".into(), username: "Archer".into(), mods: BTreeMap::new() });
        store.save(&sys).unwrap();
        assert_eq!(prepare_player(&sys, Some(&user)).unwrap(), "SamBad");
        let current = IniFile::load(&user).unwrap();
        assert_eq!(current.get("DefaultPlayer", "Name"), Some("SamBad"));
        assert_eq!(current.get("NetPlayer", "Name"), Some("Friend"));
        assert_eq!(current.get("DefaultPlayer", "Team"), Some("1"));
        store.active = "SECOND".into();
        store.save(&sys).unwrap();
        assert_eq!(prepare_player(&sys, Some(&user)).unwrap(), "Archer");
        assert_eq!(std::fs::read(user.with_extension("ini.username-original")).unwrap(), original);
        assert!(!sys.join("Archer").exists());
        std::fs::remove_dir_all(&sys).unwrap();
    }

    /// A fresh `<temp>\sccmm-<name>-<pid>` with an empty state folder and `scripts\`.
    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let sys = std::env::temp_dir().join(format!("sccmm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&sys);
        std::fs::create_dir_all(sys.join(crate::install::STATE_DIR)).unwrap();
        let scripts = sys.join("scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        (sys, scripts)
    }

    /// Opens `p` so nothing else can read, write, rename or delete it until dropped.
    fn lock(p: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(0).open(p).unwrap()
    }

    #[test]
    fn unset_username_keeps_the_games_name() {
        let (sys, _) = scratch("prof-unset-name");
        let user = sys.join("ConvictionUserPC.ini");
        let original = b"[DefaultPlayer]\r\nName=Fisher\r\n";
        std::fs::write(&user, original).unwrap();
        // A store from before usernames existed, saved again: still no username.
        std::fs::write(path(&sys), br#"{"active":"DEFAULT","profiles":[{"name":"DEFAULT"}]}"#).unwrap();
        Store::try_load(&sys).unwrap().save(&sys).unwrap();
        assert!(!std::fs::read_to_string(path(&sys)).unwrap().contains("Player"));
        assert_eq!(prepare_player(&sys, Some(&user)).unwrap(), "");
        assert_eq!(std::fs::read(&user).unwrap(), original);
        assert!(!user.with_extension("ini.username-original").exists());
        std::fs::remove_dir_all(&sys).ok();
    }

    #[test]
    fn unreadable_ini_stops_the_switch_and_loses_nothing() {
        let (sys, scripts) = scratch("prof-locked");
        std::fs::write(scripts.join("ConvictionA.asi"), b"").unwrap();
        std::fs::write(scripts.join("ConvictionA.ini"), "[S]\r\nX=1\r\n").unwrap();
        std::fs::write(scripts.join("ConvictionB.asi"), b"").unwrap();
        std::fs::write(scripts.join("ConvictionB.ini"), "[S]\r\nY=1\r\n").unwrap();
        let mut store = Store::default();
        let mut other = snapshot(&scripts, &BTreeMap::new()).unwrap();
        other.get_mut("ConvictionA").unwrap().on = false;
        other.get_mut("ConvictionB").unwrap().values[0].2 = "2".into();
        store.profiles.push(Profile { name: "OTHER".into(), username: String::new(), mods: other });
        store.save(&sys).unwrap();
        let saved = std::fs::read(path(&sys)).unwrap();

        // B's INI can't be read now: no snapshot, no switch, nothing on disk or stored changes.
        let held = lock(&scripts.join("ConvictionB.ini"));
        assert!(snapshot(&scripts, &BTreeMap::new()).unwrap_err().contains("ConvictionB.ini"));
        let before = store.profiles.clone();
        assert!(switch(&scripts, &sys, &mut store, 1).is_err());
        drop(held);
        assert_eq!(store.active, DEFAULT);
        assert_eq!(store.profiles.iter().map(|p| &p.mods).collect::<Vec<_>>(), before.iter().map(|p| &p.mods).collect::<Vec<_>>());
        assert!(scripts.join("ConvictionA.asi").is_file());
        assert_eq!(std::fs::read_to_string(scripts.join("ConvictionB.ini")).unwrap(), "[S]\r\nY=1\r\n");
        assert_eq!(std::fs::read(path(&sys)).unwrap(), saved);
        assert!(copy_active(&scripts, &sys, &mut store).is_ok());
        std::fs::remove_dir_all(&sys).ok();
    }

    #[test]
    fn ini_that_never_reads_keeps_its_stored_values() {
        let (_sys, scripts) = scratch("prof-utf16");
        std::fs::write(scripts.join("ConvictionW.asi"), b"").unwrap();
        std::fs::write(scripts.join("ConvictionW.ini"), b"\xFF\xFE[\0S\0]\0").unwrap();
        let stored = ModState { on: true, values: vec![("S".into(), "K".into(), "7".into())] };
        let prev = BTreeMap::from([("ConvictionW".to_string(), stored.clone())]);
        assert_eq!(snapshot(&scripts, &prev).unwrap()["ConvictionW"], stored);
        // Nothing can be written there: counted as left out, the switch still goes ahead.
        assert_eq!(apply(&scripts, &prev), Ok(1));
        std::fs::remove_dir_all(&_sys).ok();
    }

    #[test]
    fn failed_switch_puts_the_mods_back() {
        let (sys, scripts) = scratch("prof-rollback");
        std::fs::write(scripts.join("ConvictionA.asi"), b"").unwrap();
        std::fs::write(scripts.join("ConvictionA.ini"), "[S]\r\nX=1\r\n").unwrap();
        std::fs::write(scripts.join("ConvictionB.asi"), b"").unwrap();
        std::fs::write(scripts.join("ConvictionB.ini"), "[S]\r\nY=1\r\n").unwrap();
        let mut store = Store::default();
        let mut other = snapshot(&scripts, &BTreeMap::new()).unwrap();
        other.get_mut("ConvictionA").unwrap().values[0].2 = "5".into();
        other.get_mut("ConvictionB").unwrap().on = false;
        store.profiles.push(Profile { name: "OTHER".into(), username: String::new(), mods: other });
        store.save(&sys).unwrap();
        let saved = std::fs::read(path(&sys)).unwrap();
        let unchanged = |store: &Store| {
            assert_eq!(store.active, DEFAULT);
            assert!(store.profiles[0].mods.is_empty());
            assert_eq!(std::fs::read_to_string(scripts.join("ConvictionA.ini")).unwrap(), "[S]\r\nX=1\r\n");
            assert!(scripts.join("ConvictionB.asi").is_file());
            assert_eq!(std::fs::read(path(&sys)).unwrap(), saved);
        };

        // B can't be switched off: A's new value is taken back off.
        let held = lock(&scripts.join("ConvictionB.asi"));
        let e = switch(&scripts, &sys, &mut store, 1).unwrap_err();
        drop(held);
        assert!(e.contains("COULDN'T SWITCH"), "{e}");
        unchanged(&store);

        // The profiles can't be saved: everything applied is taken back. Nor read: an Err, but
        // the file is not taken for damaged and set aside.
        let held = lock(&path(&sys));
        assert!(Store::try_load(&sys).is_err());
        assert!(!path(&sys).with_file_name("profiles.json.bad").exists());
        assert!(switch(&scripts, &sys, &mut store, 1).is_err());
        assert!(copy_active(&scripts, &sys, &mut store).is_err());
        drop(held);
        assert_eq!(store.profiles.len(), 2);
        unchanged(&store);

        // And with nothing in the way it goes through, the old profile keeping what was on disk.
        assert_eq!(switch(&scripts, &sys, &mut store, 1), Ok(None));
        assert_eq!(store.active, "OTHER");
        assert_eq!(store.profiles[0].mods["ConvictionA"].values[0].2, "1");
        assert_eq!(std::fs::read_to_string(scripts.join("ConvictionA.ini")).unwrap(), "[S]\r\nX=5\r\n");
        assert!(scripts.join("ConvictionB.asi.disabled").is_file());
        assert_eq!(Store::try_load(&sys).unwrap().active, "OTHER");
        std::fs::remove_dir_all(&sys).ok();
    }
}
