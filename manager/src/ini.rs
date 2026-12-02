//! Minimal INI reader/writer that keeps the file byte-for-byte except for the values you change.
//!
//! The mod INIs use `;`, `//` and `#` comments, `[Section]` headers and `Key = Value` lines.
//! Comment lines directly above a key become that key's description. Files are read as Latin-1
//! (every byte maps to one char), so writing them back never changes untouched bytes.
//!
//! Lines starting with `;@` are mod manager annotations (see `schema.rs`), not description:
//! `;@mod ...` describes the file, `;@preset ...` adds to its presets, `;@section ...` the next
//! section header, `;@ ...` the next key.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Entry {
    pub section: String,
    pub key: String,
    pub value: String,
    pub desc: String,
    /// `;@` annotation lines in the comment block above the key (text after the `;@`).
    pub meta: Vec<String>,
    line: usize,
    val_start: usize,
    val_end: usize,
}

#[cfg(test)]
impl Entry {
    pub fn test(value: &str, desc: &str) -> Self {
        Self::test_in("MAIN", "K", value, desc)
    }
    pub fn test_in(section: &str, key: &str, value: &str, desc: &str) -> Self {
        Entry { section: section.into(), key: key.into(), value: value.into(), desc: desc.into(), meta: Vec::new(), line: 0, val_start: 0, val_end: 0 }
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)] // desc is parsed but not shown
pub struct Section {
    pub name: String,
    pub desc: String,
    /// `;@section` annotation lines just above the header (text after `;@section`).
    pub meta: Vec<String>,
    /// Indexes into `IniFile::entries`.
    pub entries: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct IniFile {
    pub path: PathBuf,
    /// Comment block at the top of the file (before the first section or key).
    pub header: String,
    pub sections: Vec<Section>,
    pub entries: Vec<Entry>,
    /// `;@mod` annotation lines (text after `;@mod`).
    pub mod_meta: Vec<String>,
    /// `;@preset` lines in file order (text after `;@preset`).
    pub preset_meta: Vec<String>,
    /// Line numbers (1-based) of `;@preset` lines with a key or header right below (no blank line).
    pub preset_glued: Vec<usize>,
    /// Line numbers (1-based) of annotations that are not directly above what they describe.
    pub stray_meta: Vec<usize>,
    /// Any `;@mod`, `;@section` or key annotation (worked out once: asked for every entry).
    annotated: bool,
    /// Section name -> index of the first section with that name.
    by_name: std::collections::HashMap<String, usize>,
    lines: Vec<String>,
    /// Per line: ended in `\r\n` (else `\n`), so mixed line ends survive a save.
    crlf: Vec<bool>,
    trailing_eol: bool,
    /// Modified time and size when loaded / last saved, to notice edits made elsewhere.
    stamp: Option<(std::time::SystemTime, u64)>,
}

/// Mod INIs are a few KB; anything this big is not one of them.
const MAX_FILE: u64 = 4 * 1024 * 1024;

fn stamp_of(path: &Path) -> Option<(std::time::SystemTime, u64)> {
    let m = fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn latin1_decode(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

fn latin1_encode(s: &str) -> Vec<u8> {
    s.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }).collect()
}

fn comment_text(trimmed: &str) -> Option<&str> {
    for p in ["//", ";", "#"] {
        if let Some(rest) = trimmed.strip_prefix(p) {
            return Some(rest.strip_prefix(' ').unwrap_or(rest));
        }
    }
    None
}

impl IniFile {
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let meta = fs::metadata(path)?;
        if !meta.is_file() || meta.len() > MAX_FILE {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "not a mod settings file"));
        }
        let stamp = stamp_of(path);
        let bytes = fs::read(path)?;
        // UTF-16 (or anything with NUL bytes) would read as garbage and save as 1-byte text.
        if bytes.starts_with(b"\xFF\xFE") || bytes.starts_with(b"\xFE\xFF") || bytes.contains(&0) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "not a text settings file"));
        }
        let text = latin1_decode(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes));
        // A mod's translations are read with its INI (never while drawing).
        crate::i18n::load_mod(path);
        Ok(Self::parse(path.to_path_buf(), &text, stamp))
    }

    /// The manager's own settings use UTF-8 so Windows paths survive every edit.
    /// Older Latin-1 settings are accepted and migrated on the next save.
    pub fn load_utf8(path: &Path) -> std::io::Result<Self> {
        let bytes = fs::read(path)?;
        if bytes.len() > MAX_FILE as usize || bytes.contains(&0) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "not a text settings file"));
        }
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        let text = std::str::from_utf8(bytes).map(str::to_owned).unwrap_or_else(|_| latin1_decode(bytes));
        Ok(Self::parse(path.to_path_buf(), &text, stamp_of(path)))
    }

    /// Parses INI text (already decoded) as if it had been read from `path`.
    pub fn parse(path: PathBuf, text: &str, stamp: Option<(std::time::SystemTime, u64)>) -> Self {
        let trailing_eol = text.ends_with('\n');
        let mut raw: Vec<&str> = text.split('\n').collect();
        if trailing_eol {
            raw.pop();
        }
        // A last line with no `\n` keeps its `\r` (it is not a line end).
        let ends = |i: usize| i + 1 < raw.len() || trailing_eol;
        let crlf: Vec<bool> = raw.iter().enumerate().map(|(i, l)| ends(i) && l.ends_with('\r')).collect();
        let lines: Vec<String> =
            raw.iter().zip(&crlf).map(|(l, &cr)| if cr { &l[..l.len() - 1] } else { l }.to_string()).collect();

        let mut ini = IniFile {
            path,
            header: String::new(),
            sections: Vec::new(),
            entries: Vec::new(),
            mod_meta: Vec::new(),
            preset_meta: Vec::new(),
            preset_glued: Vec::new(),
            stray_meta: Vec::new(),
            annotated: false,
            by_name: Default::default(),
            lines: Vec::new(),
            crlf,
            trailing_eol,
            stamp,
        };
        let mut pending: Vec<String> = Vec::new();
        // Annotations waiting for their key / section header: (line index, text).
        let mut key_meta: Vec<(usize, String)> = Vec::new();
        let mut sec_meta: Vec<(usize, String)> = Vec::new();
        // `;@preset` lines not yet ended by a blank line: a key or header right below one is an error
        // (other readers would take them as that key's annotations).
        let mut preset_open: Vec<usize> = Vec::new();
        let mut seen_content = false;

        for (i, line) in lines.iter().enumerate() {
            let t = line.trim();
            if t.is_empty() {
                // A blank line ends a comment block; the very first block is the file header.
                if !pending.is_empty() && !seen_content && ini.header.is_empty() {
                    ini.header = pending.join("\n");
                }
                pending.clear();
                ini.stray_meta.extend(key_meta.drain(..).chain(sec_meta.drain(..)).map(|(n, _)| n + 1));
                preset_open.clear();
                continue;
            }
            if let Some(a) = t.strip_prefix(";@") {
                if let Some(m) = a.strip_prefix("mod") {
                    ini.mod_meta.push(m.trim().to_string());
                } else if let Some(m) = a.strip_prefix("preset") {
                    ini.preset_meta.push(m.trim().to_string());
                    preset_open.push(i);
                } else if let Some(m) = a.strip_prefix("section") {
                    sec_meta.push((i, m.trim().to_string()));
                } else {
                    key_meta.push((i, a.trim().to_string()));
                }
                continue;
            }
            if let Some(c) = comment_text(t) {
                pending.push(c.trim_end().to_string());
                continue;
            }
            ini.preset_glued.extend(preset_open.drain(..).map(|n| n + 1));
            if t.starts_with('[') {
                if let Some(end) = t.find(']') {
                    if !seen_content && ini.header.is_empty() && ini.sections.is_empty() && !pending.is_empty() {
                        // A comment block glued to the first section header is still the file header.
                        ini.header = pending.join("\n");
                        pending.clear();
                    }
                    seen_content = true;
                    let meta = sec_meta.drain(..).map(|(_, m)| m).collect();
                    ini.stray_meta.extend(key_meta.drain(..).map(|(n, _)| n + 1));
                    ini.sections.push(Section { name: t[1..end].trim().to_string(), desc: pending.join("\n"), meta, entries: Vec::new() });
                    pending.clear();
                    continue;
                }
            }
            // `[x=1` is a broken header, not a key (setting its value to `]` would close it).
            if let Some(eq) = line.find('=').filter(|_| !t.starts_with('[')) {
                let key = line[..eq].trim();
                if key.is_empty() {
                    pending.clear();
                    ini.stray_meta.extend(key_meta.drain(..).chain(sec_meta.drain(..)).map(|(n, _)| n + 1));
                    continue;
                }
                seen_content = true;
                let after = &line[eq + 1..];
                let lead = after.len() - after.trim_start().len();
                let val_start = eq + 1 + lead;
                let val_end = eq + 1 + after.trim_end().len();
                let mut val_end = val_end.max(val_start);
                // A trailing `// note` (after whitespace) is a comment, not part of the value.
                let v = &line[val_start..val_end];
                if let Some((c, _)) = v.match_indices("//").find(|&(c, _)| c == 0 || v[..c].ends_with([' ', '\t'])) {
                    val_end = val_start + v[..c].trim_end().len();
                }
                if ini.sections.is_empty() {
                    ini.sections.push(Section { name: String::new(), desc: String::new(), meta: Vec::new(), entries: Vec::new() });
                }
                let sec = ini.sections.last_mut().unwrap();
                sec.entries.push(ini.entries.len());
                ini.entries.push(Entry {
                    section: sec.name.clone(),
                    key: key.to_string(),
                    value: line[val_start..val_end].to_string(),
                    desc: pending.join("\n"),
                    meta: key_meta.drain(..).map(|(_, m)| m).collect(),
                    line: i,
                    val_start,
                    val_end,
                });
                ini.stray_meta.extend(sec_meta.drain(..).map(|(n, _)| n + 1));
            } else {
                ini.stray_meta.extend(key_meta.drain(..).chain(sec_meta.drain(..)).map(|(n, _)| n + 1));
            }
            pending.clear();
        }
        ini.stray_meta.extend(key_meta.drain(..).chain(sec_meta.drain(..)).map(|(n, _)| n + 1));
        ini.annotated = !ini.mod_meta.is_empty() || ini.sections.iter().any(|s| !s.meta.is_empty()) || ini.entries.iter().any(|e| !e.meta.is_empty());
        for (i, s) in ini.sections.iter().enumerate() {
            ini.by_name.entry(s.name.clone()).or_insert(i);
        }
        ini.lines = lines;
        ini
    }

    /// True if the file describes itself with `;@` lines.
    pub fn annotated(&self) -> bool {
        self.annotated
    }

    /// The first section named exactly `name`.
    pub fn section(&self, name: &str) -> Option<&Section> {
        self.by_name.get(name).map(|&i| &self.sections[i])
    }

    /// Sets a value, trimmed as the parser reads it back (`text::valid_value` rejects what can't
    /// be stored at all).
    pub fn set(&mut self, idx: usize, value: &str) {
        let value = value.trim();
        let e = &mut self.entries[idx];
        let line = &self.lines[e.line];
        let rest = &line[e.val_end..];
        // `Key= // note`: once there is a value it needs a blank before the note.
        let gap = if !value.is_empty() && rest.starts_with("//") { " " } else { "" };
        let new_line = format!("{}{}{}{}", &line[..e.val_start], value, gap, rest);
        e.val_end = e.val_start + value.len();
        e.value = value.to_string();
        self.lines[e.line] = new_line;
    }

    /// Value of `key` in `section` (case-insensitive), if present.
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|e| e.section.eq_ignore_ascii_case(section) && e.key.eq_ignore_ascii_case(key))
            .map(|e| e.value.as_str())
    }

    /// True if the file on disk is not the one this was loaded from (edited in another program).
    pub fn changed_on_disk(&self) -> bool {
        stamp_of(&self.path) != self.stamp
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        latin1_encode(&self.to_text())
    }

    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for (i, (l, &cr)) in self.lines.iter().zip(&self.crlf).enumerate() {
            text.push_str(l);
            if i + 1 < self.lines.len() || self.trailing_eol {
                text.push_str(if cr { "\r\n" } else { "\n" });
            }
        }
        text
    }

    /// Writes the file through a temporary next to it, so a crash never leaves half a file.
    pub fn save(&mut self) -> std::io::Result<()> {
        let tmp = self.path.with_extension("ini.tmp");
        fs::write(&tmp, self.to_bytes())?;
        if let Err(e) = fs::rename(&tmp, &self.path) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        self.stamp = stamp_of(&self.path);
        Ok(())
    }
}

/// A new copy of a settings file (an update's INI) with the user's values from `old` carried
/// over: same section, key and occurrence. Keys only in the new file keep their new defaults,
/// keys gone from it are dropped, and the new file's comments and annotations win.
pub fn merge(new_bytes: &[u8], old: &IniFile) -> Vec<u8> {
    let text = latin1_decode(new_bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(new_bytes));
    let mut f = IniFile::parse(old.path.clone(), &text, None);
    // Old entries per (section, key), in file order: the nth new occurrence takes the nth old one.
    let id = |e: &Entry| (e.section.to_ascii_lowercase(), e.key.to_ascii_lowercase());
    let mut olds: std::collections::HashMap<_, std::collections::VecDeque<&Entry>> = Default::default();
    for o in &old.entries {
        olds.entry(id(o)).or_default().push_back(o);
    }
    for i in 0..f.entries.len() {
        if let Some(o) = olds.get_mut(&id(&f.entries[i])).and_then(|q| q.pop_front()) {
            if o.value != f.entries[i].value {
                f.set(i, &o.value);
            }
        }
    }
    f.to_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_keeps_user_values() {
        let old = IniFile::parse(PathBuf::from("x.ini"), "[A]\nKey=5\nGone=1\n[B]\nL=a\nL=b\n", None);
        let new = b"; new comment\n[A]\nKey=1   // default\nAdded=7\n[B]\nL=x\nL=y\nL=z\n";
        let out = String::from_utf8(merge(new, &old)).unwrap();
        assert_eq!(out, "; new comment\n[A]\nKey=5   // default\nAdded=7\n[B]\nL=a\nL=b\nL=z\n");
    }

    /// Every installed mod INI must survive load + save byte for byte.
    #[test]
    fn installed_inis_roundtrip() {
        let scripts = Path::new(r"C:\Games\Splinter Cell Conviction\src\system\scripts");
        if !scripts.exists() {
            return;
        }
        let tmp = std::env::temp_dir().join("cmm-ini-rt");
        fs::create_dir_all(&tmp).unwrap();
        let mut n = 0;
        for dir in [scripts.to_path_buf(), scripts.join("UMDMods")] {
            for e in fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "ini") {
                    let copy = tmp.join(p.file_name().unwrap());
                    fs::copy(&p, &copy).unwrap();
                    let mut ini = IniFile::load(&copy).unwrap();
                    ini.save().unwrap();
                    assert_eq!(fs::read(&copy).unwrap(), fs::read(&p).unwrap(), "{}", p.display());
                    n += 1;
                }
            }
        }
        eprintln!("{n} installed INIs round-tripped");
        assert!(n > 20);
    }

    #[test]
    fn roundtrip_and_edit() {
        let dir = std::env::temp_dir().join("cmm-ini-test");
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.ini");
        let src = "; header line\r\n\r\n[MAIN]\r\n// Write the log.\r\nLog = 1   \r\nName=abc ; tail\r\n\r\n; about keys\r\n[Keys]\r\nGod=F10\r\nFix=1 // note\r\nUrl=http://x\r\n";
        fs::write(&p, src).unwrap();
        let mut ini = IniFile::load(&p).unwrap();
        assert_eq!(ini.header, "header line");
        assert_eq!(ini.entries.len(), 5);
        assert_eq!(ini.entries[3].value, "1");
        assert_eq!(ini.entries[4].value, "http://x");
        assert_eq!(ini.entries[0].desc, "Write the log.");
        assert_eq!(ini.entries[0].value, "1");
        assert_eq!(ini.sections[1].desc, "about keys");
        ini.save().unwrap();
        assert_eq!(fs::read(&p).unwrap(), src.as_bytes());
        ini.set(0, "0");
        ini.set(2, "F9");
        ini.set(3, "0");
        ini.save().unwrap();
        let out = String::from_utf8(fs::read(&p).unwrap()).unwrap();
        assert_eq!(out, src.replace("Log = 1   ", "Log = 0   ").replace("God=F10", "God=F9").replace("Fix=1 //", "Fix=0 //"));
        assert_eq!(IniFile::load(&p).unwrap().get("keys", "god"), Some("F9"));
    }

    #[test]
    fn refuses_utf16_and_binary() {
        let dir = std::env::temp_dir().join(format!("cmm-ini-enc-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let utf16 = |be: bool| {
            let mut b = if be { vec![0xFE, 0xFF] } else { vec![0xFF, 0xFE] };
            for c in "[A]\r\nK=1\r\n".encode_utf16() {
                b.extend_from_slice(&if be { c.to_be_bytes() } else { c.to_le_bytes() });
            }
            b
        };
        for (name, bytes) in [("le.ini", utf16(false)), ("be.ini", utf16(true)), ("nul.ini", b"[A]\r\nK=1\0\r\n".to_vec())] {
            let p = dir.join(name);
            fs::write(&p, &bytes).unwrap();
            assert_eq!(IniFile::load(&p).unwrap_err().kind(), std::io::ErrorKind::InvalidData, "{name}");
        }
        let p = dir.join("ok.ini");
        fs::write(&p, b"[A]\r\nK=\xE9\r\n").unwrap();
        assert_eq!(IniFile::load(&p).unwrap().get("A", "K"), Some("\u{e9}"));
        fs::remove_dir_all(&dir).ok();
    }
}
