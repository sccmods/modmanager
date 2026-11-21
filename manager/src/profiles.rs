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
        Store { active: DEFAULT.into(), profiles: vec![Profile { name: DEFAULT.into(), mods: BTreeMap::new() }] }
    }
}

fn path(system: &Path) -> PathBuf {
    system.join(crate::install::STATE_DIR).join("profiles.json")
}

impl Store {
    pub fn load(system: &Path) -> Store {
        let mut s: Store = std::fs::read(path(system)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if s.profiles.is_empty() {
            s = Store::default();
        }
        if s.find(&s.active).is_none() {
            s.active = s.profiles[0].name.clone();
        }
        s
    }

    pub fn save(&self, system: &Path) -> Result<(), String> {
        crate::install::write_atomic(&path(system), &serde_json::to_vec_pretty(self).unwrap())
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

/// What the mods in `scripts` are set to now.
pub fn snapshot(scripts: &Path) -> BTreeMap<String, ModState> {
    mods::scan(scripts)
        .into_iter()
        .map(|m| {
            let values = m
                .ini
                .as_ref()
                .and_then(|p| IniFile::load(p).ok())
                .map(|f| f.entries.into_iter().map(|e| (e.section, e.key, e.value)).collect())
                .unwrap_or_default();
            (m.name, ModState { on: m.enabled, values })
        })
        .collect()
}

/// Puts `want` on disk: writes the values that differ and switches mods on or off. Mods that
/// aren't in `want` (installed since) are left as they are.
pub fn apply(scripts: &Path, want: &BTreeMap<String, ModState>) -> Result<(), String> {
    let mut failed = Vec::new();
    for mut m in mods::scan(scripts) {
        let Some(s) = want.get(&m.name) else { continue };
        if let Some(p) = m.ini.clone() {
            if let Ok(mut f) = IniFile::load(&p) {
                if set_values(&mut f, &s.values) && f.save().is_err() {
                    failed.push(m.title.clone());
                    continue;
                }
            }
        }
        if m.enabled != s.on && m.set_enabled(s.on).is_err() {
            failed.push(m.title.clone());
        }
    }
    if failed.is_empty() { Ok(()) } else { Err(trf("COULDN'T SWITCH {0}", &[&failed.join(", ")])) }
}

/// Sets each (section, key, value), matched by occurrence. True if anything changed.
fn set_values(f: &mut IniFile, values: &[(String, String, String)]) -> bool {
    let key = |s: &str, k: &str| (s.to_ascii_lowercase(), k.to_ascii_lowercase());
    let mut nth: HashMap<(String, String), usize> = HashMap::new();
    let mut changed = false;
    for (sec, k, v) in values {
        let n = nth.entry(key(sec, k)).or_insert(0);
        let i = f.entries.iter().enumerate().filter(|(_, e)| key(&e.section, &e.key) == key(sec, k)).map(|(i, _)| i).nth(*n);
        *n += 1;
        if let Some(i) = i {
            if f.entries[i].value != *v {
                f.set(i, v);
                changed = true;
            }
        }
    }
    changed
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
        let first = snapshot(&dir);
        assert!(first["ConvictionA"].on);

        // Change everything, plus a key a mod update adds.
        std::fs::write(dir.join("ConvictionA.ini"), "[S]\r\n; tip\r\nX=5\r\nY=2\r\nZ=9\r\n").unwrap();
        std::fs::rename(dir.join("ConvictionA.asi"), dir.join("ConvictionA.asi.disabled")).unwrap();
        assert!(!snapshot(&dir)["ConvictionA"].on);

        apply(&dir, &first).unwrap();
        assert!(dir.join("ConvictionA.asi").is_file());
        assert_eq!(std::fs::read_to_string(dir.join("ConvictionA.ini")).unwrap(), "[S]\r\n; tip\r\nX=1\r\nY=2\r\nZ=9\r\n");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn names() {
        let mut s = Store::default();
        assert_eq!(s.new_name(), "PROFILE 2");
        s.profiles.push(Profile { name: "PROFILE 2".into(), mods: BTreeMap::new() });
        assert_eq!(s.new_name(), "PROFILE 3");
        assert!(s.bad_name(1, "default").is_some());
        assert!(s.bad_name(0, "Default").is_none());
        assert!(s.bad_name(1, "").is_some());
    }
}
