//! A short BLAKE3 fingerprint of the mod setup in `scripts\`, shown in the footer so two players
//! can tell at a glance whether they run the same mods with the same settings.
//!
//! It covers only server mods: enabled `X.asi` files whose `X.ini` carries the `;@mod ... server`
//! flag (they change the co-op simulation, so both players must match). For each one it hashes the
//! file name, the ASI bytes and the INI's synced settings (section, key, value). Left out, so
//! changing them doesn't change the code: client-side mods (looks, sound, window, Discord),
//! switched-off mods, key bindings and settings marked `local` (HUD, sounds, logging, FOV...), and
//! the INI's comments, spacing and line order. Each file's hash is cached by modified time and
//! size, so a refresh with nothing changed only reads file metadata.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::ini::IniFile;

/// Hex digits shown. 8 digits (32 bits) is plenty to tell setups apart by eye.
pub const SHOWN: usize = 8;

#[derive(Default)]
pub struct Fingerprint {
    /// Per file: modified time, size, BLAKE3, and (for INIs) whether it has the server flag.
    cache: HashMap<PathBuf, (SystemTime, u64, blake3::Hash, bool)>,
}

impl Fingerprint {
    /// Fingerprint of the current setup, as `SHOWN` lower-case hex digits.
    pub fn compute(&mut self, scripts: &Path) -> String {
        let mut asis: Vec<(String, PathBuf)> = fs::read_dir(scripts)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let lower = name.to_ascii_lowercase();
                lower.ends_with(".asi").then(|| (lower, e.path()))
            })
            .collect();
        // Sorted by lower-case name so the same setup gives the same hash on every PC.
        asis.sort();

        let mut all = blake3::Hasher::new();
        let mut seen = HashMap::new();
        for (lower, asi) in &asis {
            let ini = asi.with_extension("ini");
            seen.insert(ini.clone(), ());
            // No INI means no flag: a client-side mod.
            let Some((ini_hash, true)) = ini.is_file().then(|| self.file_hash(&ini)) else { continue };
            let stem = &lower[..lower.len() - 4];
            all.update(stem.as_bytes()).update(&[0]);
            all.update(self.file_hash(asi).0.as_bytes());
            all.update(ini_hash.as_bytes());
            seen.insert(asi.clone(), ());
        }
        // Forget files that are gone or switched off.
        self.cache.retain(|p, _| seen.contains_key(p));
        all.finalize().to_hex()[..SHOWN].to_string()
    }

    /// For an ASI: BLAKE3 of its bytes. For an INI: BLAKE3 of its synced settings, and whether its
    /// `;@mod` line has the server flag.
    fn file_hash(&mut self, path: &Path) -> (blake3::Hash, bool) {
        let stamp = fs::metadata(path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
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
            (settings_hash(&ini), crate::schema::mod_server(&ini))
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
    use std::fs;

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
        fs::write(dir.join("ConvictionA.asi"), b"code").unwrap();
        fs::write(dir.join("ConvictionA.ini"), server(1)).unwrap();
        fs::write(dir.join("ConvictionB.asi"), b"look").unwrap();
        fs::write(dir.join("ConvictionB.ini"), client(1)).unwrap();
        fs::write(dir.join("ConvictionC.asi"), b"no ini").unwrap();

        let mut fp = Fingerprint::default();
        let a = fp.compute(&dir);
        assert_eq!(a.len(), super::SHOWN);
        assert_eq!(fp.compute(&dir), a, "same files, same hash");
        assert_eq!(Fingerprint::default().compute(&dir), a, "cache doesn't change the result");

        fs::write(dir.join("ConvictionB.ini"), client(2)).unwrap();
        fs::write(dir.join("ConvictionB.asi"), b"look v2").unwrap();
        fs::write(dir.join("ConvictionC.asi"), b"no ini v2").unwrap();
        assert_eq!(fp.compute(&dir), a, "client-side mods don't count");

        fs::write(dir.join("ConvictionA.ini"), server(2)).unwrap();
        let b = fp.compute(&dir);
        assert_ne!(b, a, "server mod setting change");

        fs::write(dir.join("ConvictionB.ini"), client(2).replacen("tip=\"t\"", "tip=\"t\" server", 1)).unwrap();
        let both = fp.compute(&dir);
        assert_ne!(both, b, "a mod flagged server starts counting");

        // Only the synced settings count: comments, spacing, key bindings and local settings don't.
        fs::write(dir.join("ConvictionA.ini"), server_local(2, "F1", 90)).unwrap();
        let with_local = fp.compute(&dir);
        fs::write(dir.join("ConvictionA.ini"), server_local(2, "F2", 120).replace("; about X\n", "").replace("X = 2", "x=2  ")).unwrap();
        assert_eq!(fp.compute(&dir), with_local, "key binding, local setting, comment, spacing");
        fs::write(dir.join("ConvictionA.ini"), server_local(2, "F2", 120).replace("Beep=1", "Beep=0")).unwrap();
        assert_eq!(fp.compute(&dir), with_local, "local key");
        fs::write(dir.join("ConvictionA.ini"), server_local(3, "F1", 90)).unwrap();
        assert_ne!(fp.compute(&dir), with_local, "synced setting");
        fs::write(dir.join("ConvictionA.ini"), server(2)).unwrap();
        assert_eq!(fp.compute(&dir), both, "back to the same synced settings");

        fs::rename(dir.join("ConvictionA.asi"), dir.join("ConvictionA.asi.disabled")).unwrap();
        let off = fp.compute(&dir);
        assert_ne!(off, both, "server mod switched off");
        fs::write(dir.join("ConvictionA.ini"), server(3)).unwrap();
        assert_eq!(fp.compute(&dir), off, "a switched-off mod's INI doesn't count");

        let _ = fs::remove_dir_all(&dir);
    }
}
