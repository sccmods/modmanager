//! A short BLAKE3 fingerprint of the game build and the mod setup in `scripts\`, shown in the
//! footer so two players can tell at a glance whether they run the same game and mods with the
//! same settings.
//!
//! The build is the exe's TimeDateStamp and SizeOfImage (so the 4 GB flag doesn't count). Of the
//! mods it covers only server mods: enabled `X.asi` files whose `X.ini` carries the `;@mod ... server`
//! flag (they change the co-op simulation, so both players must match). For each one it hashes the
//! file name, the ASI bytes and the INI's synced settings (section, key, value), plus the gameplay
//! files in `scripts\Loose` while ConvictionLoose is on. Left out, so
//! changing them doesn't change the code: client-side mods (looks, sound, window, Discord),
//! switched-off mods, key bindings and settings marked `local` (HUD, sounds, logging, FOV...), and
//! the INI's comments, spacing and line order. Each file's hash is cached by modified time and
//! size, taken from the directory listing, so a refresh with nothing changed opens no file.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::ini::IniFile;

/// Hex digits shown. 8 digits (32 bits) is plenty to tell setups apart by eye.
pub const SHOWN: usize = 8;

/// Modified time and size.
type Stamp = Option<(SystemTime, u64)>;

fn stamp(m: &fs::Metadata) -> Stamp {
    Some((m.modified().ok()?, m.len()))
}

#[derive(Default)]
pub struct Fingerprint {
    /// Per file: modified time, size, BLAKE3, and (for INIs) whether it has the server flag.
    cache: HashMap<PathBuf, (SystemTime, u64, blake3::Hash, bool)>,
}

impl Fingerprint {
    /// Fingerprint of the current setup and game build (`exe`), as `SHOWN` lower-case hex digits.
    pub fn compute(&mut self, scripts: &Path, exe: Option<crate::game::ExeId>) -> String {
        // Lower-case name -> (path, stamp), from the listing (on Windows that opens no file).
        let files: HashMap<String, (PathBuf, Stamp)> = fs::read_dir(scripts)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok().filter(|m| m.is_file())?;
                let name = e.file_name().into_string().ok()?;
                Some((name.to_ascii_lowercase(), (e.path(), stamp(&m))))
            })
            .collect();
        let mut asis: Vec<(&String, &PathBuf, Stamp)> = files.iter().filter(|(n, _)| n.ends_with(".asi")).map(|(n, (p, s))| (n, p, *s)).collect();
        // Sorted by lower-case name so the same setup gives the same hash on every PC.
        asis.sort();

        let mut all = blake3::Hasher::new();
        // Different executable builds are not known to play together.
        if let Some(id) = exe {
            all.update(b"exe\0").update(&id.stamp.to_le_bytes()).update(&id.image_size.to_le_bytes());
        }
        let mut seen = HashMap::new();
        for &(lower, asi, asi_stamp) in &asis {
            let stem = &lower[..lower.len() - 4];
            if crate::coop_registry::server(stem) == Some(false) { continue; }
            // Known gameplay mods remain visible when their schema is missing.
            let Some((ini, ini_stamp)) = files.get(&format!("{stem}.ini")) else {
                if crate::coop_registry::server(stem) == Some(true) {
                    all.update(stem.as_bytes()).update(b"\0missing-ini\0");
                    all.update(self.file_hash(asi, asi_stamp).0.as_bytes());
                    seen.insert(asi.clone(), ());
                }
                continue;
            };
            seen.insert(ini.clone(), ());
            let (ini_hash, true) = self.file_hash(ini, *ini_stamp) else { continue };
            all.update(stem.as_bytes()).update(&[0]);
            all.update(self.file_hash(asi, asi_stamp).0.as_bytes());
            all.update(ini_hash.as_bytes());
            seen.insert(asi.clone(), ());
        }
        if let Some(h) = self.loose_hash(scripts, asis.iter().map(|a| a.0), &mut seen) {
            all.update(h.as_bytes());
        }
        // Forget files that are gone or switched off.
        self.cache.retain(|p, _| seen.contains_key(p));
        all.finalize().to_hex()[..SHOWN].to_string()
    }

    /// Gameplay files in `scripts\Loose` while ConvictionLoose is on (rule: notes\loose-files.md).
    /// None when there are none, so a setup without loose files keeps its code.
    fn loose_hash<'a>(&mut self, scripts: &Path, mut asis: impl Iterator<Item = &'a String>, seen: &mut HashMap<PathBuf, ()>) -> Option<blake3::Hash> {
        asis.find(|n| *n == "convictionloose.asi")?;
        let on = IniFile::load(&scripts.join("ConvictionLoose.ini"))
            .ok()
            .and_then(|i| i.get("Loose", "Enabled").map(|v| v.trim() != "0"))
            .unwrap_or(true);
        let root = scripts.join("Loose");
        let meta = fs::symlink_metadata(&root).ok()?;
        if !on || !meta.is_dir() || is_link(&meta) {
            return None;
        }
        let mut files = Vec::new();
        loose_walk(&root, "", 0, &mut files);
        files.retain(|(k, _, _)| loose_synced(k));
        if files.is_empty() {
            return None;
        }
        files.sort();
        let mut h = blake3::Hasher::new();
        h.update(b"loose\0");
        for (key, path, st) in &files {
            h.update(key.as_bytes()).update(&[0]).update(self.raw_hash(path, *st).as_bytes());
            seen.insert(path.clone(), ());
        }
        Some(h.finalize())
    }

    /// BLAKE3 of a file's bytes, cached by modified time and size.
    fn raw_hash(&mut self, path: &Path, stamp: Stamp) -> blake3::Hash {
        if let (Some((t, n)), Some((ct, cn, h, _))) = (stamp, self.cache.get(path)) {
            if t == *ct && n == *cn {
                return *h;
            }
        }
        let Ok(bytes) = fs::read(path) else { return blake3::hash(b"\0unreadable") };
        let h = blake3::hash(&bytes);
        if let Some((t, n)) = stamp {
            self.cache.insert(path.to_path_buf(), (t, n, h, false));
        }
        h
    }

    /// For an ASI: BLAKE3 of its bytes. For an INI: BLAKE3 of its synced settings, and whether its
    /// `;@mod` line has the server flag.
    fn file_hash(&mut self, path: &Path, stamp: Stamp) -> (blake3::Hash, bool) {
        if let (Some((t, n)), Some((ct, cn, h, srv))) = (stamp, self.cache.get(path)) {
            if t == *ct && n == *cn {
                return (*h, *srv);
            }
        }
        // Unreadable (e.g. locked mid-write): a fixed marker, not cached, so the next refresh retries.
        let unreadable = (blake3::hash(b"\0unreadable"), false);
        let is_ini = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ini"));
        let (h, srv) = if is_ini {
            let Ok(ini) = IniFile::load(path) else { return unreadable };
            let disabled = crate::schema::master("", &ini).is_some_and(|(index, _)| {
                let entry = &ini.entries[index];
                crate::schema::synced(&ini, entry) && entry.value.trim() == "0"
            });
            (settings_hash(&ini), crate::schema::mod_server(&ini) && !disabled)
        } else {
            let Ok(bytes) = fs::read(path) else { return unreadable };
            (blake3::hash(&bytes), false)
        };
        if let Some((t, n)) = stamp {
            self.cache.insert(path.to_path_buf(), (t, n, h, srv));
        }
        (h, srv)
    }
}

/// Name, size and modified time of every file in `scripts\` and `scripts\Loose`, hashed: if it
/// is the same as last time, nothing the fingerprint, hotkeys or settings pages read has changed.
/// Folders (logs, sync) are left out, so a running game doesn't change it every second.
pub fn disk_stamp(scripts: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for e in fs::read_dir(scripts).into_iter().flatten().flatten() {
        if let Ok(m) = e.metadata() {
            if m.is_file() {
                e.file_name().hash(&mut h);
                stamp(&m).hash(&mut h);
            }
        }
    }
    let mut loose = Vec::new();
    loose_walk(&scripts.join("Loose"), "", 0, &mut loose);
    for (key, _, st) in &loose {
        key.hash(&mut h);
        st.hash(&mut h);
    }
    h.finish()
}

const LOOSE_MAX_DEPTH: usize = 16;
const LOOSE_MAX_KEY: usize = 400;
/// Extensions ConvictionLoose treats as local (art, menus, fonts, video).
const LOOSE_LOCAL: &[&str] = &["gfx", "locinfo", "swf", "dds", "tga", "bmp", "png", "jpg", "jpeg", "bik", "ttf", "otf"];

fn is_link(m: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
}

/// Files below `dir` as (lower-case key with `\`, path, stamp), like the mod's own folder scan.
/// An entry's metadata doesn't follow links (on Windows it comes from the listing).
fn loose_walk(dir: &Path, rel: &str, depth: usize, out: &mut Vec<(String, PathBuf, Stamp)>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let (Ok(m), Some(name)) = (e.metadata(), e.file_name().to_str().map(str::to_owned)) else { continue };
        if is_link(&m) {
            continue;
        }
        let sub = if rel.is_empty() { name } else { format!("{rel}\\{name}") };
        if sub.len() >= LOOSE_MAX_KEY {
            continue;
        }
        if m.is_dir() {
            if depth < LOOSE_MAX_DEPTH {
                loose_walk(&e.path(), &sub, depth + 1, out);
            }
        } else {
            let key = sub.to_ascii_lowercase();
            if loose_valid(&key) {
                out.push((key, e.path(), stamp(&m)));
            }
        }
    }
}

/// The mod's packed-name rule: no empty, "." or ".." part, no part ending in '.' or ' ', no
/// control or reserved characters.
fn loose_valid(key: &str) -> bool {
    !key.is_empty()
        && key.split('\\').all(|p| {
            !p.is_empty()
                && p != "."
                && p != ".."
                && !p.ends_with('.')
                && !p.ends_with(' ')
                && !p.bytes().any(|b| b < 0x20 || b":*?\"<>|/".contains(&b))
        })
}

fn loose_synced(key: &str) -> bool {
    let name = key.rsplit('\\').next().unwrap_or(key);
    match name.rsplit_once('.') {
        Some((_, ext)) => !LOOSE_LOCAL.contains(&ext),
        None => true,
    }
}

/// BLAKE3 of the settings both players must share, independent of comments, spacing, line order
/// and the case of section and key names (the game's INI reader ignores all of those).
fn settings_hash(ini: &IniFile) -> blake3::Hash {
    let mut rows: Vec<(String, String, &str)> = ini
        .entries
        .iter()
        .filter(|e| crate::schema::synced(ini, e))
        .map(|e| (e.section.to_ascii_lowercase(), e.key.to_ascii_lowercase(), e.value.trim()))
        .collect();
    // Stable sort, so of two same-named keys the first stays first: that's the one the game reads.
    rows.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    rows.dedup_by(|b, a| a.0 == b.0 && a.1 == b.1);
    let mut h = blake3::Hasher::new();
    for (s, k, v) in rows {
        h.update(s.as_bytes()).update(&[0]).update(k.as_bytes()).update(&[0]).update(v.as_bytes()).update(&[0]);
    }
    h.finalize()
}

#[cfg(test)]
mod tests {
    use super::Fingerprint;
    use crate::game;
    use std::fs;

    const EXE: Option<game::ExeId> = Some(game::RETAIL);

    // The cache intentionally keys files by size and modified time. Rapid writes
    // can share a timestamp on virtual filesystems, so advance fixture mtimes
    // explicitly when exercising invalidation, without wall-clock sleeps.
    fn write(path: impl AsRef<std::path::Path>, bytes: impl AsRef<[u8]>) {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{Duration, UNIX_EPOCH};
        static NEXT: AtomicU64 = AtomicU64::new(1_700_000_000);
        let path = path.as_ref();
        fs::write(path, bytes).unwrap();
        let modified = UNIX_EPOCH + Duration::from_secs(NEXT.fetch_add(1, Ordering::Relaxed));
        fs::File::options().write(true).open(path).unwrap()
            .set_times(fs::FileTimes::new().set_modified(modified)).unwrap();
    }

    #[test]
    fn game_build_counts() {
        let dir = std::env::temp_dir().join(format!("cmm-fp-exe-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut fp = Fingerprint::default();
        let retail = fp.compute(&dir, Some(game::RETAIL));
        let ubi = fp.compute(&dir, Some(game::UBI2015));
        let steam = fp.compute(&dir, Some(game::STEAM));
        assert_ne!(ubi, retail);
        assert_ne!(steam, retail);
        assert_ne!(steam, ubi);
        assert_ne!(fp.compute(&dir, None), retail);
        assert_eq!(fp.compute(&dir, Some(game::RETAIL)), retail);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_schema_and_disabled_master_are_distinct() {
        let dir = std::env::temp_dir().join(format!("cmm-fp-schema-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut fp = Fingerprint::default();
        let empty = fp.compute(&dir, EXE);
        write(dir.join("ConvictionStairs.asi"), b"gameplay");
        assert_ne!(fp.compute(&dir, EXE), empty, "missing known gameplay INI remains visible");
        let schema = ";@mod title=\"STAIRS\" tip=\"t\" server\n[Main]\n;@ switch master\nEnable=0\n;@ field\nX=1\n";
        write(dir.join("ConvictionStairs.ini"), schema);
        assert_eq!(fp.compute(&dir, EXE), empty, "master off has no gameplay effect");
        write(dir.join("ConvictionStairs.ini"), schema.replace("Enable=0", "Enable=1"));
        let enabled = fp.compute(&dir, EXE);
        assert_ne!(enabled, empty);
        write(dir.join("ConvictionStairs.ini"), schema.replace("Enable=0", "Enable=1").replace("X=1", "X=2"));
        assert_ne!(fp.compute(&dir, EXE), enabled);
        write(dir.join("ConvictionTaser.asi"), b"solo");
        let before = fp.compute(&dir, EXE);
        write(dir.join("ConvictionTaser.ini"), ";@mod server\n[Taser]\nEnable=1\n");
        assert_eq!(fp.compute(&dir, EXE), before, "known solo mod cannot become shared through stale metadata");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn follows_server_mods_only() {
        let dir = std::env::temp_dir().join(format!("cmm-fp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let server = |x: u32| format!(";@mod title=\"A\" tip=\"t\" server\n[Main]\nX = {x}\n");
        let server_local = |x: u32, key: &str, fov: u32| {
            format!(
                ";@mod title=\"A\" tip=\"t\" server\n[Main]\n; about X\nX = {x}\n;@ key\nGo={key}\n;@ local\nBeep=1\n;@section local\n[Look]\nFov={fov}\n"
            )
        };
        let client = |x: u32| format!(";@mod title=\"B\" tip=\"t\"\n[Main]\nX = {x}\n");
        write(dir.join("ConvictionA.asi"), b"code");
        write(dir.join("ConvictionA.ini"), server(1));
        write(dir.join("ConvictionB.asi"), b"look");
        write(dir.join("ConvictionB.ini"), client(1));
        write(dir.join("ConvictionC.asi"), b"no ini");

        let mut fp = Fingerprint::default();
        let a = fp.compute(&dir, EXE);
        assert_eq!(a.len(), super::SHOWN);
        assert_eq!(fp.compute(&dir, EXE), a, "same files, same hash");
        assert_eq!(Fingerprint::default().compute(&dir, EXE), a, "cache doesn't change the result");

        write(dir.join("ConvictionB.ini"), client(2));
        write(dir.join("ConvictionB.asi"), b"look v2");
        write(dir.join("ConvictionC.asi"), b"no ini v2");
        assert_eq!(fp.compute(&dir, EXE), a, "client-side mods don't count");

        write(dir.join("ConvictionA.ini"), server(2));
        let b = fp.compute(&dir, EXE);
        assert_ne!(b, a, "server mod setting change");

        write(dir.join("ConvictionB.ini"), client(2).replacen("tip=\"t\"", "tip=\"t\" server", 1));
        let both = fp.compute(&dir, EXE);
        assert_ne!(both, b, "a mod flagged server starts counting");

        // Only the synced settings count: comments, spacing, key bindings and local settings don't.
        write(dir.join("ConvictionA.ini"), server_local(2, "F1", 90));
        let with_local = fp.compute(&dir, EXE);
        write(dir.join("ConvictionA.ini"), server_local(2, "F2", 120).replace("; about X\n", "").replace("X = 2", "x=2  "));
        assert_eq!(fp.compute(&dir, EXE), with_local, "key binding, local setting, comment, spacing");
        write(dir.join("ConvictionA.ini"), server_local(2, "F2", 120).replace("Beep=1", "Beep=0"));
        assert_eq!(fp.compute(&dir, EXE), with_local, "local key");
        write(dir.join("ConvictionA.ini"), server_local(3, "F1", 90));
        assert_ne!(fp.compute(&dir, EXE), with_local, "synced setting");
        write(dir.join("ConvictionA.ini"), server(2));
        assert_eq!(fp.compute(&dir, EXE), both, "back to the same synced settings");

        fs::rename(dir.join("ConvictionA.asi"), dir.join("ConvictionA.asi.disabled")).unwrap();
        let off = fp.compute(&dir, EXE);
        assert_ne!(off, both, "server mod switched off");
        write(dir.join("ConvictionA.ini"), server(3));
        assert_eq!(fp.compute(&dir, EXE), off, "a switched-off mod's INI doesn't count");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn loose_gameplay_files_count() {
        let dir = std::env::temp_dir().join(format!("cmm-fp-loose-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Loose").join("System")).unwrap();
        let mut fp = Fingerprint::default();
        let base = fp.compute(&dir, EXE);
        write(dir.join("Loose").join("System").join("AiConfig.ini"), b"a=1");
        assert_eq!(fp.compute(&dir, EXE), base, "no ConvictionLoose: not counted");

        write(dir.join("ConvictionLoose.asi"), b"loose");
        write(dir.join("ConvictionLoose.ini"), ";@mod title=\"L\" tip=\"t\"\n[Loose]\nEnabled=1\n");
        let on = fp.compute(&dir, EXE);
        assert_ne!(on, base, "gameplay file counts");

        write(dir.join("Loose").join("menu.gfx"), b"art");
        assert_eq!(fp.compute(&dir, EXE), on, "local extension");

        write(dir.join("Loose").join("System").join("AiConfig.ini"), b"a=2");
        let edited = fp.compute(&dir, EXE);
        assert_ne!(edited, on, "content change");

        write(dir.join("ConvictionLoose.ini"), ";@mod title=\"L\" tip=\"t\"\n[Loose]\nEnabled=0\n");
        assert_eq!(fp.compute(&dir, EXE), base, "mod switched off in its INI");

        fs::remove_file(dir.join("Loose").join("System").join("AiConfig.ini")).unwrap();
        write(dir.join("ConvictionLoose.ini"), ";@mod title=\"L\" tip=\"t\"\n[Loose]\nEnabled=1\n");
        assert_eq!(fp.compute(&dir, EXE), base, "only local files: vanilla code");

        assert!(!super::loose_valid("a\\..\\b") && !super::loose_valid("x:y") && !super::loose_valid("a.\\b"));
        let _ = fs::remove_dir_all(&dir);
    }
}
