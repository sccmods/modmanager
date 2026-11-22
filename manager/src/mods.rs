//! Finding the installed ASI mods and switching them on / off.
//!
//! A mod is `<Name>.asi` (on) or `<Name>.asi.disabled` (off), with an optional `<Name>.ini` beside
//! it in `scripts\`. The ConvictionINI_* engine-table plugins are not listed.

use std::fs;
use std::path::{Path, PathBuf};

use crate::ini::{Entry, IniFile};

#[derive(Clone, Debug)]
pub struct Mod {
    /// File stem, e.g. `ConvictionSights`.
    pub name: String,
    /// Upper-case display name, e.g. `SIGHTS`.
    pub title: String,
    /// One line on what it does (from the INI's `;@mod` line).
    pub tip: &'static str,
    /// Changes the co-op simulation (`;@mod ... server`): shown with a server icon.
    pub server: bool,
    /// Unfinished (`;@mod ... experimental`): shown with a yellow EXPERIMENTAL tag.
    pub experimental: bool,
    pub dir: PathBuf,
    pub enabled: bool,
    /// Value of its `master` switch, if it has one.
    pub master: Option<bool>,
    pub ini: Option<PathBuf>,
}

pub const DISABLED_EXT: &str = ".asi.disabled";

impl Mod {
    pub fn asi_path(&self) -> PathBuf {
        self.dir.join(format!("{}.asi", self.name))
    }
    pub fn disabled_path(&self) -> PathBuf {
        self.dir.join(format!("{}{}", self.name, DISABLED_EXT))
    }

    /// Switched on: the ASI loads and its `master` (if any) is 1.
    pub fn on(&self) -> bool {
        self.enabled && self.master != Some(false)
    }

    /// Renames the ASI so the loader skips it (or loads it again). Never deletes anything but an
    /// identical copy: an old off copy (or a folder) in the way is kept as `<name>.old`.
    pub fn set_enabled(&mut self, on: bool) -> std::io::Result<()> {
        use std::io::{Error, ErrorKind};
        let (from, to) = if on { (self.disabled_path(), self.asi_path()) } else { (self.asi_path(), self.disabled_path()) };
        // `X.asi` loads even with an off copy beside it.
        if to.is_file() && (on || !from.is_file()) {
            self.enabled = on;
            return Ok(());
        }
        if !from.is_file() {
            return Err(Error::new(ErrorKind::NotFound, "mod file missing"));
        }
        if fs::symlink_metadata(&to).is_ok() {
            if to.is_file() && fs::read(&from)? == fs::read(&to)? {
                fs::remove_file(&from)?;
                self.enabled = on;
                return Ok(());
            }
            let old = (1..10)
                .map(|n| PathBuf::from(format!("{}.old{}", to.display(), if n == 1 { String::new() } else { n.to_string() })))
                .find(|p| fs::symlink_metadata(p).is_err())
                .ok_or_else(|| Error::new(ErrorKind::AlreadyExists, "old copies in the way"))?;
            fs::rename(&to, old)?;
        }
        fs::rename(&from, &to)?;
        self.enabled = on;
        Ok(())
    }
}

/// Splits an identifier into upper-case words: `LiveReload` -> `LIVE RELOAD`,
/// `m_SoftCorpseLimit` -> `SOFT CORPSE LIMIT`, `fHorizontalAngle` -> `HORIZONTAL ANGLE`,
/// `LODSize1` -> `LOD SIZE 1`, `HEAR_BODY_FALL` -> `HEAR BODY FALL`, `BB0.Presets` -> `BB0 PRESETS`.
pub fn friendly(id: &str) -> String {
    let mut s = id.strip_prefix("m_").unwrap_or(id);
    // Hungarian prefixes (f, b, i, e, st, sz...) in front of a capital: fRange -> Range.
    let lower = s.chars().take_while(|c| c.is_ascii_lowercase()).count();
    if (1..=2).contains(&lower) && s[lower..].starts_with(|c: char| c.is_ascii_uppercase()) {
        s = &s[lower..];
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut letters_before = 0; // length of the letter run just before this char
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_uppercase() {
            let prev = chars[i - 1];
            // "NPCs" stays one word: a lone trailing 's' after capitals is a plural, not a new word.
            let plural = chars.get(i + 1) == Some(&'s') && chars.get(i + 2).is_none_or(|n| n.is_uppercase());
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase()) && !plural;
            if prev.is_lowercase() || ((prev.is_uppercase() || prev.is_ascii_digit()) && next_lower) {
                out.push(' ');
            }
        } else if c.is_ascii_digit() && letters_before >= 3 {
            // Size1 -> SIZE 1, but F11, BB0, C01, X87 stay together.
            out.push(' ');
        }
        letters_before = if c.is_alphabetic() { letters_before + 1 } else { 0 };
        out.push(c);
    }
    out.replace(['_', '.'], " ").split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase()
}

/// Section names drop the UnrealScript package: `Echelon.EchelonLevelInfo` -> `ECHELON LEVEL INFO`.
pub fn friendly_section(name: &str) -> String {
    friendly(name.rsplit('.').next().unwrap_or(name))
}

/// `ConvictionMaxQuality` -> `MAX QUALITY`, `ConvictionINI_AIAnimConfig` -> `AI ANIM CONFIG`.
pub fn display_name(stem: &str) -> String {
    let s = stem
        .strip_prefix("ConvictionINI_")
        .or_else(|| stem.strip_prefix("SplinterCellConviction."))
        .or_else(|| stem.strip_prefix("Conviction"))
        .filter(|s| !s.is_empty())
        .unwrap_or(stem);
    match s {
        "RPC" => "DISCORD STATUS".to_string(),
        _ => friendly(s),
    }
}

/// Keys that are shown: not blank, not a debug log switch, not ConvictionINI's own bookkeeping.
pub fn shown(e: &Entry) -> bool {
    let k = e.key.to_ascii_lowercase();
    !e.value.trim().is_empty()
        && !e.section.eq_ignore_ascii_case("ConvictionINI")
        && !(k.starts_with("log") || k == "debuglog" || k.ends_with("diag"))
}

/// A 0/1 value is an on/off switch unless its comment lists other numbers (-1, 0.5, 2 = ...).
pub fn is_switch(e: &Entry) -> bool {
    let v = e.value.trim();
    if v != "0" && v != "1" {
        return false;
    }
    // Look only at option lists written as "<number> = meaning": any number there other than 0 / 1
    // ("-1 = leave", "0.25 = ...", "2 = ...") means the key takes more than on / off.
    let d = e.desc.as_bytes();
    let mut i = 0;
    while i < d.len() {
        let starts_number = (d[i].is_ascii_digit() || (d[i] == b'-' && d.get(i + 1).is_some_and(|c| c.is_ascii_digit())))
            && (i == 0 || !(d[i - 1].is_ascii_alphanumeric() || d[i - 1] == b'.'));
        if !starts_number {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < d.len() && (d[i].is_ascii_digit() || d[i] == b'.') {
            i += 1;
        }
        let token = &d[start..i];
        let gap = d[i..].iter().take_while(|c| **c == b' ').count();
        if d.get(i + gap) == Some(&b'=') && token != b"0" && token != b"1" {
            return false;
        }
    }
    true
}

/// (stem, switched on) of each mod file in `dir`: the first of each name, in listing order.
pub fn files(dir: &Path) -> Vec<(String, bool)> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(String, bool)> = Vec::new();
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    for e in rd.flatten() {
        // Names that aren't valid Unicode can't be shown or renamed reliably: skip them.
        let Ok(file) = e.file_name().into_string() else { continue };
        if !e.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let lower = file.to_ascii_lowercase();
        let (stem, on) = if lower.ends_with(".asi") {
            (&file[..file.len() - 4], true)
        } else if lower.ends_with(DISABLED_EXT) {
            (&file[..file.len() - DISABLED_EXT.len()], false)
        } else {
            continue;
        };
        if stem.starts_with("ConvictionINI_") {
            continue;
        }
        // On and off copies (any case): the `X.asi` is what loads.
        match seen.get(&stem.to_ascii_lowercase()) {
            Some(&i) if on && !found[i].1 => found[i] = (stem.to_string(), true),
            Some(_) => {}
            None => {
                seen.insert(stem.to_ascii_lowercase(), found.len());
                found.push((stem.to_string(), on));
            }
        }
    }
    found
}

/// A mod whose INI exists but can't be read (locked, too big, not text): still listed so it can be
/// switched on / off; its page says the settings can't be read.
pub fn unreadable(dir: &Path, stem: &str, on: bool) -> Mod {
    Mod {
        master: None,
        title: crate::schema::mod_title(stem, None),
        tip: "",
        server: false,
        experimental: false,
        name: stem.to_string(),
        dir: dir.to_path_buf(),
        enabled: on,
        ini: Some(dir.join(format!("{stem}.ini"))),
    }
}

/// Mod `stem` as listed, from its INI (`file`, read from `<dir>\<stem>.ini`). None: nothing to edit.
pub fn from_ini(dir: &Path, stem: &str, on: bool, file: &IniFile) -> Option<Mod> {
    let master = crate::schema::master(stem, file).map(|(i, _)| file.entries[i].value.trim() == "1");
    // Nothing to edit (all hidden): leave it out. An empty file is still listed.
    if master.is_none() && !file.entries.is_empty() && crate::schema::rows(stem, file).is_empty() {
        return None;
    }
    Some(Mod {
        master,
        title: crate::schema::mod_title(stem, Some(file)),
        tip: crate::schema::mod_tip(stem, Some(file)),
        server: crate::schema::mod_server(file),
        experimental: crate::schema::mod_experimental(file),
        name: stem.to_string(),
        dir: dir.to_path_buf(),
        enabled: on,
        ini: Some(file.path.clone()),
    })
}

fn scan_dir(dir: &Path, out: &mut Vec<Mod>) {
    for (stem, on) in files(dir) {
        let ini = dir.join(format!("{stem}.ini"));
        match IniFile::load(&ini) {
            Ok(file) => out.extend(from_ini(dir, &stem, on, &file)),
            Err(_) if ini.is_file() => out.push(unreadable(dir, &stem, on)),
            Err(_) => {}
        }
    }
}

/// Title as it sorts: any case, Latin accents folded (`ÉCLAIR` next to `ECHO`, not after `Z`).
pub fn sort_key(title: &str) -> String {
    // U+00E0..=U+00FF after lower-casing; "" = keep the char.
    const FOLD: [&str; 32] = [
        "a", "a", "a", "a", "a", "a", "ae", "c", "e", "e", "e", "e", "i", "i", "i", "i", "d", "n", "o", "o", "o", "o", "o", "", "o", "u", "u", "u", "u", "y", "th", "y",
    ];
    let mut out = String::with_capacity(title.len());
    for c in title.chars().flat_map(char::to_lowercase) {
        match c {
            'ß' => out.push_str("ss"),
            'œ' => out.push_str("oe"),
            'š' => out.push('s'),
            'ž' => out.push('z'),
            '\u{e0}'..='\u{ff}' if !FOLD[c as usize - 0xe0].is_empty() => out.push_str(FOLD[c as usize - 0xe0]),
            _ => out.push(c),
        }
    }
    out
}

pub fn scan(scripts: &Path) -> Vec<Mod> {
    let mut mods = Vec::new();
    scan_dir(scripts, &mut mods);
    mods.sort_by_cached_key(|m| (sort_key(&m.title), m.title.clone(), m.name.clone()));
    // The ConvictionINI_* engine-config overrides in UMDMods are left out: they are raw game
    // tables, not player settings.
    mods
}

#[cfg(test)]
mod tests {
    use super::{display_name, friendly, friendly_section};

    #[test]
    fn keys() {
        assert_eq!(friendly("LiveReload"), "LIVE RELOAD");
        assert_eq!(friendly("m_SoftCorpseLimit"), "SOFT CORPSE LIMIT");
        assert_eq!(friendly("m_stVisionHeadConeInfo"), "VISION HEAD CONE INFO");
        assert_eq!(friendly("LODSize1"), "LOD SIZE 1");
        assert_eq!(friendly("HEAR_BODY_FALL"), "HEAR BODY FALL");
        assert_eq!(friendly("BB0.Presets"), "BB0 PRESETS");
        assert_eq!(friendly("F11"), "F11");
        assert_eq!(friendly("CrouchFeetIKOnStairs"), "CROUCH FEET IK ON STAIRS");
        assert_eq!(friendly("D3DXMath"), "D3DX MATH");
        assert_eq!(friendly("X87Trig"), "X87 TRIG");
        assert_eq!(friendly("Difficulty0"), "DIFFICULTY 0");
        assert_eq!(friendly_section("Echelon.EchelonLevelInfo"), "ECHELON LEVEL INFO");
        assert_eq!(friendly_section("C01_MafiaClub"), "C01 MAFIA CLUB");
        assert_eq!(display_name("ConvictionRPC"), "DISCORD STATUS");
    }

    #[test]
    fn switches() {
        use super::is_switch;
        let e = |v: &str, d: &str| crate::ini::Entry::test(v, d);
        assert!(is_switch(&e("1", "1 = re-read this file while the game runs (changes apply within ~0.5 s).")));
        assert!(is_switch(&e("0", "0 = silent, 1 = vanilla.")));
        assert!(!is_switch(&e("0", "0 = never (unlimited). -1 = leave the game's own value")));
        assert!(!is_switch(&e("0", "0 = never hide. 1 = game default. 0.25 = hide only at a quarter")));
        assert!(!is_switch(&e("1", "1 = low, 2 = high")));
        assert!(!is_switch(&e("5", "")));
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("cmm-mods-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Mods whose INI can't be read (locked, not text, too big) or is empty are still listed.
    #[test]
    fn unreadable_inis_still_listed() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = scratch("unreadable");
        let w = |n: &str, b: &[u8]| std::fs::write(d.join(n), b).unwrap();
        for stem in ["ConvictionLocked", "ConvictionUtf16", "ConvictionEmpty", "ConvictionBig", "ConvictionHidden", "ConvictionNoIni"] {
            w(&format!("{stem}.asi"), b"x");
        }
        w("ConvictionLocked.ini", b"[A]\r\nK=1\r\n");
        w("ConvictionUtf16.ini", b"\xFF\xFE[\0A\0]\0");
        w("ConvictionEmpty.ini", b"");
        w("ConvictionBig.ini", &vec![b';'; 4 * 1024 * 1024 + 1]);
        w("ConvictionHidden.ini", b";@mod title=\"H\" tip=\"t\"\r\n[A]\r\n;@ hide\r\nK=1\r\n");
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(d.join("ConvictionLocked.ini")).unwrap();
        let mut names: Vec<String> = super::scan(&d).into_iter().map(|m| m.name).collect();
        drop(lock);
        names.sort();
        assert_eq!(names, ["ConvictionBig", "ConvictionEmpty", "ConvictionLocked", "ConvictionUtf16"]);
        let m = super::scan(&d).into_iter().find(|m| m.name == "ConvictionUtf16").unwrap();
        assert!(m.ini.is_some() && m.master.is_none() && m.on());
        std::fs::remove_dir_all(&d).ok();
    }

    /// On and off copies side by side, case duplicates, folders with a mod's name.
    #[test]
    fn toggles_with_leftovers() {
        let d = scratch("leftovers");
        let w = |n: &str, b: &[u8]| std::fs::write(d.join(n), b).unwrap();
        let r = |n: &str| std::fs::read(d.join(n)).ok();
        for stem in ["ConvictionBoth", "ConvictionSame", "ConvictionCase", "ConvictionDirOff", "ConvictionDirOn"] {
            w(&format!("{stem}.ini"), b"[A]\r\nK=1\r\n");
        }
        w("ConvictionBoth.asi", b"new");
        w("ConvictionBoth.asi.disabled", b"old");
        w("ConvictionSame.asi.disabled", b"same");
        w("ConvictionSame.asi", b"same");
        w("CONVICTIONCASE.asi.disabled", b"b");
        w("ConvictionCase.asi", b"a");
        w("ConvictionDirOff.asi", b"x");
        std::fs::create_dir(d.join("ConvictionDirOff.asi.disabled")).unwrap();
        std::fs::create_dir(d.join("ConvictionDirOn.asi")).unwrap();
        w("ConvictionDirOn.asi.disabled", b"y");
        let mut list = super::scan(&d);
        let state: Vec<(&str, bool)> = list.iter().map(|m| (m.name.as_str(), m.enabled)).collect();
        assert_eq!(
            state,
            [("ConvictionBoth", true), ("ConvictionCase", true), ("ConvictionDirOff", true), ("ConvictionDirOn", false), ("ConvictionSame", true)]
        );
        for m in list.iter_mut() {
            let was = m.enabled;
            m.set_enabled(!was).unwrap_or_else(|e| panic!("{}: {e}", m.name));
            m.set_enabled(was).unwrap_or_else(|e| panic!("{}: {e}", m.name));
        }
        assert_eq!((r("ConvictionBoth.asi"), r("ConvictionBoth.asi.disabled"), r("ConvictionBoth.asi.disabled.old")), (Some(b"new".to_vec()), None, Some(b"old".to_vec())));
        assert_eq!((r("ConvictionSame.asi"), r("ConvictionSame.asi.disabled")), (Some(b"same".to_vec()), None));
        assert_eq!((r("ConvictionCase.asi"), r("ConvictionCase.asi.disabled.old")), (Some(b"a".to_vec()), Some(b"b".to_vec())));
        assert!(d.join("ConvictionDirOff.asi.disabled.old").is_dir() && d.join("ConvictionDirOff.asi").is_file());
        assert!(d.join("ConvictionDirOn.asi.old").is_dir() && d.join("ConvictionDirOn.asi.disabled").is_file());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn sorts_accents_with_their_letters() {
        let mut t = vec!["ZOOM", "ÉCLAIR", "Echo", "ÄRGER", "BETA", "ÖL", "OMEGA", "STRASSE", "ßA", "日本"];
        t.sort_by_key(|s| super::sort_key(s));
        assert_eq!(t, ["ÄRGER", "BETA", "Echo", "ÉCLAIR", "ÖL", "OMEGA", "ßA", "STRASSE", "ZOOM", "日本"]);
    }

    #[test]
    fn names() {
        assert_eq!(display_name("ConvictionMaxQuality"), "MAX QUALITY");
        assert_eq!(display_name("ConvictionINI_AIAnimConfig"), "AI ANIM CONFIG");

        assert_eq!(display_name("ConvictionNoKill"), "NO KILL");
        assert_eq!(display_name("SplinterCellConviction.FusionFix"), "FUSION FIX");
        assert_eq!(display_name("ConvictionINI_3DMenuConfig"), "3D MENU CONFIG");
        assert_eq!(display_name("ConvictionDeniableOpsNPCs"), "DENIABLE OPS NPCS");
    }
}
