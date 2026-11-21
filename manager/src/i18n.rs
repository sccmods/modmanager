//! Languages. The manager's own text is `lang/manager.lang` (compiled in); each mod's `;@` text is
//! translated in `<stem>.lang` beside its INI. Both are UTF-8, one group per English text:
//!
//! ```text
//! # comment
//! en=RELOADING
//! fr=RECHARGEMENT
//! de=NACHLADEN
//! ...
//! ```
//!
//! Every group has all of `CODES` but `en`. Text is looked up by its English, so the source keeps
//! the English inline: `tr("NO MATCH")`, `trf("{0} MODS", &[&n])`. Missing text falls back to
//! English. The picker's choice is kept in SCCModManager.ini [Manager] Language (none = Windows'
//! UI language) and copied to `<system>\.sccmodmanager\language` for the mods. Right-to-left text
//! is turned into display order here (`bidi`), as the text renderer lays every run out left to right.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const COUNT: usize = 12;
pub const CODES: [&str; COUNT] = ["en", "fr", "it", "de", "es", "nb", "nl", "sv", "da", "ru", "uk", "zh"];
/// Each language in its own words, for the picker.
pub const NAMES: [&str; COUNT] =
    ["ENGLISH", "FRANÇAIS", "ITALIANO", "DEUTSCH", "ESPAÑOL", "NORSK", "NEDERLANDS", "SVENSKA", "DANSK", "РУССКИЙ", "УКРАЇНСЬКА", "简体中文"];
/// flag-icons file names (`assets/flags/<name>.svg`).
pub const FLAGS: [&str; COUNT] = ["us", "fr", "it", "de", "es", "no", "nl", "se", "dk", "ru", "ua", "cn"];
pub const EN: usize = 0;
/// Languages laid out right to left. None is offered now; the mirroring and bidi code stays
/// ready for one.
const RTL: [&str; 0] = [];

static CUR: AtomicUsize = AtomicUsize::new(EN);

pub fn current() -> usize {
    CUR.load(Ordering::Relaxed)
}

pub fn set(lang: usize) {
    CUR.store(lang.min(COUNT - 1), Ordering::Relaxed);
}

pub fn is_rtl(lang: usize) -> bool {
    RTL.contains(&CODES[lang])
}

/// Right-to-left layout.
pub fn rtl() -> bool {
    is_rtl(current())
}

pub fn from_code(code: &str) -> Option<usize> {
    let c = code.trim();
    CODES.iter().position(|x| x.eq_ignore_ascii_case(c))
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// Windows' display language, English if it isn't one of ours.
pub fn system() -> usize {
    #[cfg(windows)]
    let id = unsafe { GetUserDefaultUILanguage() };
    #[cfg(not(windows))]
    let id = 0x0409u16;
    from_langid(id)
}

/// A Windows LANGID (primary language in the low 10 bits, sublanguage above).
pub fn from_langid(id: u16) -> usize {
    let (primary, sub) = (id & 0x3ff, id >> 10);
    let code = match primary {
        0x0c => "fr",
        0x10 => "it",
        0x07 => "de",
        0x0a => "es",
        0x14 => "nb", // Bokmål and Nynorsk share it
        0x13 => "nl",
        0x1d => "sv",
        0x06 => "da",
        0x19 => "ru",
        0x22 => "uk",
        0x04 if sub == 0x02 || sub == 0x04 => "zh", // PRC, Singapore: simplified script
        _ => "en",
    };
    from_code(code).unwrap_or(EN)
}

// ---------------------------------------------------------------------------------------------
// .lang files
// ---------------------------------------------------------------------------------------------

/// One English text and its translations (language index, text, line number).
#[derive(Debug, Default)]
pub struct Group {
    pub en: String,
    pub line: usize,
    pub tr: Vec<(usize, String)>,
}

/// Reads a .lang file. Problems (bad lines, repeats) go to `problems`.
pub fn parse(text: &str, problems: &mut Vec<String>) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for (n, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let n = n + 1;
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((code, t)) = line.split_once('=') else {
            problems.push(format!("line {n}: not code=text"));
            continue;
        };
        let Some(lang) = from_code(code) else {
            problems.push(format!("line {n}: unknown language '{code}'"));
            continue;
        };
        if t.is_empty() || t != t.trim() {
            problems.push(format!("line {n}: empty text or blanks at its ends"));
        }
        if lang == EN {
            if out.iter().any(|g| g.en == t) {
                problems.push(format!("line {n}: en={t} given twice"));
            }
            out.push(Group { en: t.to_string(), line: n, tr: Vec::new() });
            continue;
        }
        let Some(g) = out.last_mut() else {
            problems.push(format!("line {n}: start with en=..."));
            continue;
        };
        if g.tr.iter().any(|(l, _)| *l == lang) {
            problems.push(format!("line {n}: {code} given twice for '{}'", g.en));
        }
        g.tr.push((lang, t.to_string()));
    }
    out
}

/// English -> text per language (index 0 unused).
#[derive(Default)]
pub struct Table {
    map: HashMap<&'static str, [&'static str; COUNT]>,
}

impl Table {
    pub fn new(groups: Vec<Group>) -> Table {
        let mut map = HashMap::with_capacity(groups.len());
        for g in groups {
            let en = crate::schema::intern(&g.en);
            let mut row = [""; COUNT];
            row[EN] = en;
            for (l, t) in g.tr {
                row[l] = crate::schema::intern(&if is_rtl(l) { bidi::visual(&t) } else { t });
            }
            map.entry(en).or_insert(row); // a repeat (a check problem) never hides the first
        }
        Table { map }
    }

    pub fn from_text(text: &str) -> Table {
        Table::new(parse(text, &mut Vec::new()))
    }

    /// `en` in language `lang`, if this table has it.
    pub fn get(&self, en: &str, lang: usize) -> Option<&'static str> {
        self.map.get(en).map(|r| r[lang]).filter(|t| !t.is_empty())
    }
}

// ---------------------------------------------------------------------------------------------
// The manager's own text
// ---------------------------------------------------------------------------------------------

fn manager() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| Table::from_text(&manager_text()))
}

/// lang/manager.lang, deflated by build.rs.
pub fn manager_text() -> String {
    use std::io::Read;
    static PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/manager.lang.z"));
    let mut s = String::new();
    let _ = flate2::read::DeflateDecoder::new(PACKED).read_to_string(&mut s);
    s
}

/// Marks English for the string table where tr can't run (consts); translate with tr(value) where it is shown.
pub const fn mark(s: &'static str) -> &'static str {
    s
}

/// `en` in the chosen language.
pub fn tr(en: &'static str) -> &'static str {
    match current() {
        EN => en,
        l => manager().get(en, l).unwrap_or(en),
    }
}

/// `tr` with `{0}`, `{1}`... filled in.
pub fn trf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    fill(tr(en), args)
}

pub fn fill(t: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut s = t.to_string();
    for (i, a) in args.iter().enumerate() {
        s = s.replace(&format!("{{{i}}}"), &a.to_string());
    }
    s
}

// ---------------------------------------------------------------------------------------------
// Mod text
// ---------------------------------------------------------------------------------------------

fn mods() -> &'static Mutex<HashMap<PathBuf, Arc<Table>>> {
    static M: OnceLock<Mutex<HashMap<PathBuf, Arc<Table>>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

/// `<stem>.lang` beside a mod INI.
pub fn lang_path(ini: &Path) -> PathBuf {
    ini.with_extension("lang")
}

fn key(ini: &Path) -> PathBuf {
    PathBuf::from(ini.to_string_lossy().to_lowercase())
}

/// (Re)reads a mod's translations; called whenever its INI is read.
pub fn load_mod(ini: &Path) {
    let table = std::fs::read_to_string(lang_path(ini)).map(|t| Arc::new(Table::from_text(&t))).unwrap_or_default();
    mods().lock().unwrap_or_else(|e| e.into_inner()).insert(key(ini), table);
}

/// A mod's `;@` text in the chosen language.
pub fn mod_text(ini: &Path, en: &'static str) -> &'static str {
    let l = current();
    if l == EN || en.is_empty() {
        return en;
    }
    let t = mods().lock().unwrap_or_else(|e| e.into_inner()).get(&key(ini)).cloned();
    t.and_then(|t| t.get(en, l)).unwrap_or(en)
}

// ---------------------------------------------------------------------------------------------
// Arabic display order
// ---------------------------------------------------------------------------------------------

pub mod bidi {
    //! The text renderer shapes and lays out each run left to right, so an Arabic run would show
    //! its letters backwards. Arabic text is turned into display order once, when a table loads:
    //! letters become their joined presentation forms (initial / medial / final / isolated, and the
    //! lam-alef ligatures), the runs are put in right-to-left order, and the whole line is wrapped
    //! in LEFT-TO-RIGHT OVERRIDE so nothing reorders it again. Latin words and numbers inside
    //! keep their own order.

    const LRO: char = '\u{202D}';
    const PDF: char = '\u{202C}';

    /// (letter, isolated, final, initial, medial); 0 = no such form.
    #[rustfmt::skip]
    const FORMS: &[(u32, u32, u32, u32, u32)] = &[
        (0x0621, 0xFE80, 0, 0, 0),
        (0x0622, 0xFE81, 0xFE82, 0, 0), (0x0623, 0xFE83, 0xFE84, 0, 0), (0x0624, 0xFE85, 0xFE86, 0, 0),
        (0x0625, 0xFE87, 0xFE88, 0, 0), (0x0626, 0xFE89, 0xFE8A, 0xFE8B, 0xFE8C), (0x0627, 0xFE8D, 0xFE8E, 0, 0),
        (0x0628, 0xFE8F, 0xFE90, 0xFE91, 0xFE92), (0x0629, 0xFE93, 0xFE94, 0, 0), (0x062A, 0xFE95, 0xFE96, 0xFE97, 0xFE98),
        (0x062B, 0xFE99, 0xFE9A, 0xFE9B, 0xFE9C), (0x062C, 0xFE9D, 0xFE9E, 0xFE9F, 0xFEA0), (0x062D, 0xFEA1, 0xFEA2, 0xFEA3, 0xFEA4),
        (0x062E, 0xFEA5, 0xFEA6, 0xFEA7, 0xFEA8), (0x062F, 0xFEA9, 0xFEAA, 0, 0), (0x0630, 0xFEAB, 0xFEAC, 0, 0),
        (0x0631, 0xFEAD, 0xFEAE, 0, 0), (0x0632, 0xFEAF, 0xFEB0, 0, 0), (0x0633, 0xFEB1, 0xFEB2, 0xFEB3, 0xFEB4),
        (0x0634, 0xFEB5, 0xFEB6, 0xFEB7, 0xFEB8), (0x0635, 0xFEB9, 0xFEBA, 0xFEBB, 0xFEBC), (0x0636, 0xFEBD, 0xFEBE, 0xFEBF, 0xFEC0),
        (0x0637, 0xFEC1, 0xFEC2, 0xFEC3, 0xFEC4), (0x0638, 0xFEC5, 0xFEC6, 0xFEC7, 0xFEC8), (0x0639, 0xFEC9, 0xFECA, 0xFECB, 0xFECC),
        (0x063A, 0xFECD, 0xFECE, 0xFECF, 0xFED0), (0x0641, 0xFED1, 0xFED2, 0xFED3, 0xFED4), (0x0642, 0xFED5, 0xFED6, 0xFED7, 0xFED8),
        (0x0643, 0xFED9, 0xFEDA, 0xFEDB, 0xFEDC), (0x0644, 0xFEDD, 0xFEDE, 0xFEDF, 0xFEE0), (0x0645, 0xFEE1, 0xFEE2, 0xFEE3, 0xFEE4),
        (0x0646, 0xFEE5, 0xFEE6, 0xFEE7, 0xFEE8), (0x0647, 0xFEE9, 0xFEEA, 0xFEEB, 0xFEEC), (0x0648, 0xFEED, 0xFEEE, 0, 0),
        (0x0649, 0xFEEF, 0xFEF0, 0, 0), (0x064A, 0xFEF1, 0xFEF2, 0xFEF3, 0xFEF4),
        // Persian letters sometimes used in Arabic text
        (0x067E, 0xFB56, 0xFB57, 0xFB58, 0xFB59), (0x06A9, 0xFB8E, 0xFB8F, 0xFB90, 0xFB91), (0x06CC, 0xFBFC, 0xFBFD, 0xFBFE, 0xFBFF),
    ];

    fn forms(c: char) -> Option<(u32, u32, u32, u32)> {
        FORMS.iter().find(|f| f.0 == c as u32).map(|f| (f.1, f.2, f.3, f.4))
    }

    /// Joins the letter after it (has initial / medial forms).
    fn joins_next(c: char) -> bool {
        c == '\u{0640}' || forms(c).is_some_and(|f| f.2 != 0)
    }

    /// Joins the letter before it.
    fn joins_prev(c: char) -> bool {
        c == '\u{0640}' || forms(c).is_some_and(|f| f.1 != 0)
    }

    fn is_mark(c: char) -> bool {
        matches!(c as u32, 0x064B..=0x065F | 0x0670)
    }

    fn is_arabic(c: char) -> bool {
        matches!(c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
    }

    /// Strong left-to-right (Latin, Cyrillic, digits count as LTR inside Arabic text here).
    fn is_ltr(c: char) -> bool {
        c.is_alphanumeric() && !is_arabic(c)
    }

    /// Letters to presentation forms (logical order kept).
    fn shape(s: &[char]) -> Vec<char> {
        let mut out = Vec::with_capacity(s.len());
        let prev_letter = |i: usize| s[..i].iter().rev().find(|c| !is_mark(**c)).copied();
        let next_letter = |i: usize| s[i + 1..].iter().find(|c| !is_mark(**c)).copied();
        let mut i = 0;
        while i < s.len() {
            let c = s[i];
            let Some((iso, fin, ini, med)) = forms(c) else {
                out.push(c);
                i += 1;
                continue;
            };
            let before = prev_letter(i).is_some_and(joins_next);
            // Lam + alef: one ligature.
            if c == '\u{0644}' {
                if let Some((j, a)) = s[i + 1..].iter().enumerate().find(|(_, c)| !is_mark(**c)).map(|(j, c)| (i + 1 + j, *c)) {
                    let lig = match a {
                        '\u{0622}' => Some((0xFEF5, 0xFEF6)),
                        '\u{0623}' => Some((0xFEF7, 0xFEF8)),
                        '\u{0625}' => Some((0xFEF9, 0xFEFA)),
                        '\u{0627}' => Some((0xFEFB, 0xFEFC)),
                        _ => None,
                    };
                    if let Some((l_iso, l_fin)) = lig {
                        out.push(char::from_u32(if before { l_fin } else { l_iso }).unwrap_or(c));
                        out.extend(s[i + 1..j].iter().copied());
                        i = j + 1;
                        continue;
                    }
                }
            }
            let after = next_letter(i).is_some_and(joins_prev) && ini != 0;
            let f = match (before && fin != 0, after) {
                (true, true) if med != 0 => med,
                (true, _) => fin,
                (false, true) => ini,
                _ => iso,
            };
            out.push(char::from_u32(f).unwrap_or(c));
            i += 1;
        }
        out
    }

    fn mirror(c: char) -> char {
        match c {
            '(' => ')',
            ')' => '(',
            '[' => ']',
            ']' => '[',
            '{' => '}',
            '}' => '{',
            '<' => '>',
            '>' => '<',
            '«' => '»',
            '»' => '«',
            _ => c,
        }
    }

    /// Display order of a right-to-left line, wrapped in LRO ... PDF. Text without Arabic letters
    /// is returned as it is.
    pub fn visual(s: &str) -> String {
        if !s.chars().any(is_arabic) {
            return s.to_string();
        }
        let chars: Vec<char> = s.chars().collect();
        let shaped = shape(&chars);
        // Runs: LTR (Latin words, numbers, `{0}`) or RTL. A neutral (blank, punctuation) is LTR
        // when the nearest strong characters on both sides are LTR; "25%" keeps its sign.
        let n = shaped.len();
        let ltr: Vec<bool> = shaped.iter().map(|&c| is_ltr(c) || c == '{' || c == '}').collect();
        let strong = |j: usize| ltr[j] || is_arabic(shaped[j]);
        let level: Vec<bool> = (0..n)
            .map(|i| {
                let prev = (0..i).rev().find(|&j| strong(j));
                let next = (i + 1..n).find(|&j| strong(j));
                ltr[i]
                    || matches!((prev, next), (Some(p), Some(q)) if ltr[p] && ltr[q])
                    || (shaped[i] == '%' && i > 0 && shaped[i - 1].is_ascii_digit())
            })
            .collect();
        // Reverse the whole line, then each LTR run back.
        let mut out: Vec<char> = Vec::with_capacity(n + 2);
        let mut i = n;
        while i > 0 {
            if level[i - 1] {
                let mut j = i - 1;
                while j > 0 && level[j - 1] {
                    j -= 1;
                }
                out.extend_from_slice(&shaped[j..i]);
                i = j;
            } else {
                out.push(mirror(shaped[i - 1]));
                i -= 1;
            }
        }
        let mut s = String::with_capacity(out.len() * 2 + 6);
        s.push(LRO);
        s.extend(out);
        s.push(PDF);
        s
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn strip(s: &str) -> String {
            s.chars().filter(|c| *c != LRO && *c != PDF).collect()
        }

        #[test]
        fn shapes_and_reverses() {
            // "سلام": seen initial, lam-alef final ligature, meem isolated, shown backwards.
            assert_eq!(strip(&visual("سلام")), "\u{FEE1}\u{FEFC}\u{FEB3}");
            // "كتب": kaf initial, teh medial, beh final.
            assert_eq!(strip(&visual("كتب")), "\u{FE90}\u{FE98}\u{FEDB}");
            // lam-alef ligature
            assert_eq!(strip(&visual("لا")), "\u{FEFB}");
            // Latin and numbers keep their order and sit where the RTL reading puts them.
            let v = strip(&visual("اضغط F10 الآن"));
            assert!(v.contains("F10"), "{v}");
            let v = strip(&visual("{0} تعديل"));
            assert!(v.ends_with("{0}"), "{v}");
            assert!(strip(&visual("بنسبة 25%")).starts_with("25% "));
            assert!(strip(&visual("المفتاح ALT+ENTER أو F11")).contains("ALT+ENTER"));
            assert_eq!(visual("F10"), "F10");
            assert!(strip(&visual("(مثال)")).starts_with('('));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn langids() {
        assert_eq!(CODES[from_langid(0x0409)], "en");
        assert_eq!(CODES[from_langid(0x040c)], "fr");
        assert_eq!(CODES[from_langid(0x0814)], "nb"); // Nynorsk
        assert_eq!(CODES[from_langid(0x0804)], "zh");
        assert_eq!(CODES[from_langid(0x0404)], "en"); // Traditional Chinese: not offered
        assert_eq!(CODES[from_langid(0x0c01)], "en"); // Arabic: not offered
        assert_eq!(CODES[from_langid(0x0415)], "en"); // Polish
    }

    #[test]
    fn parses_lang_files() {
        let mut p = Vec::new();
        let g = parse("\u{feff}# x\r\nen=OFF\r\nfr=DÉSACTIVÉ\r\nde=AUS\r\n\r\nen=ON\nxx=?\nen=OFF\n", &mut p);
        assert_eq!(g.len(), 3);
        assert_eq!(g[0].tr, [(1, "DÉSACTIVÉ".to_string()), (3, "AUS".to_string())]);
        assert!(p.iter().any(|m| m.contains("unknown language 'xx'")), "{p:?}");
        assert!(p.iter().any(|m| m.contains("en=OFF given twice")), "{p:?}");
        let t = Table::new(g);
        assert_eq!(t.get("OFF", 3), Some("AUS"));
        assert_eq!(t.get("OFF", 2), None);
        assert_eq!(fill("{0} OF {1}", &[&3, &"X"]), "3 OF X");
    }

    /// The English of every `tr("..")`, `trf("..")` and `mark("..")` in the source (tests left out).
    fn source_texts() -> std::collections::BTreeSet<String> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("i18n.rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut out = std::collections::BTreeSet::new();
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            // Up to the test module (a test-only item above it is still scanned).
            let tests = src.match_indices("#[cfg(test)]").map(|(i, _)| i).find(|&i| {
                let next = src[i + 12..].trim_start();
                ["mod ", "pub mod ", "pub(crate) mod "].iter().any(|m| next.starts_with(m))
            });
            let src = &src[..tests.unwrap_or(src.len())];
            for call in ["tr(", "trf(", "mark("] {
                for (at, _) in src.match_indices(call) {
                    if src[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let Some(lit) = src[at + call.len()..].trim_start().strip_prefix('"') else { continue };
                    let mut s = String::new();
                    let mut it = lit.chars();
                    while let Some(c) = it.next() {
                        match c {
                            '"' => break,
                            '\\' => match it.next() {
                                Some('n') => s.push('\n'),
                                Some('u') => {
                                    let hex: String = it.by_ref().skip(1).take_while(|c| *c != '}').collect();
                                    s.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                                }
                                Some(c) => s.push(c),
                                None => {}
                            },
                            c => s.push(c),
                        }
                    }
                    out.insert(s);
                }
            }
        }
        out
    }

    #[test]
    fn manager_table_has_every_text() {
        let mut problems = Vec::new();
        let groups = parse(&manager_text(), &mut problems);
        let want = source_texts();
        assert!(want.len() > 200, "found only {} texts", want.len());
        for en in &want {
            match groups.iter().find(|g| &g.en == en) {
                None => problems.push(format!("no translations for {en:?}")),
                Some(g) if g.tr.len() < COUNT - 1 => {
                    let missing: Vec<&str> = (1..COUNT).filter(|l| !g.tr.iter().any(|(x, _)| x == l)).map(|l| CODES[l]).collect();
                    problems.push(format!("{en:?}: no {}", missing.join(", ")));
                }
                _ => {}
            }
        }
        let holes = |s: &str| {
            let mut v: Vec<String> = (0..10).map(|i| format!("{{{i}}}")).filter(|h| s.contains(h.as_str())).collect();
            v.sort();
            v
        };
        for g in &groups {
            for (l, t) in &g.tr {
                if holes(t) != holes(&g.en) {
                    problems.push(format!("line {}: {} placeholders differ from {:?}: {t:?}", g.line, CODES[*l], g.en));
                }
            }
        }
        for g in &groups {
            if !want.contains(&g.en) {
                problems.push(format!("line {}: {:?} isn't in the source any more", g.line, g.en));
            }
        }
        assert!(problems.is_empty(), "lang/manager.lang:\n{}", problems.join("\n"));
    }
}
