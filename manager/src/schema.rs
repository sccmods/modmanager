//! How each mod setting is presented: label, control, unit, tooltip, and whether it is a main
//! setting, an Advanced one, or hidden.
//!
//! Every mod describes itself in its own INI with `;@` comment lines. The game's INI reader skips
//! them like any other `;` comment, so they cost the mod nothing:
//!
//! ```ini
//! ;@mod title="REAL MAGAZINES" tip="Reloading drops the old magazine instead of keeping its rounds."
//!
//! ;@section title="AMMO"
//! [Magazines]
//! ; Discard, Keep or Off.
//! ;@ label="RELOADING" choice="Discard=DROP OLD MAGAZINE|Keep=KEEP PART-FULL|Off=NORMAL GAME" tip="What a reload does."
//! Mode=Discard
//! ;@ label="KNOCKOUT KEY" key tip="Press near a guard to knock him out."
//! Key=F
//! ;@ hide
//! Log=1
//! ```
//!
//! `;@ ...` goes in the comment block directly above its key (other comment lines may sit around
//! it, a blank line may not). Words:
//! - control (one, required unless `hide`): `switch` (0/1), `field` (text box), `key` (press a key
//!   to bind), `choice="value=LABEL|value=LABEL"`.
//! - `label="..."` and `tip="..."`: required unless `hide`. Tips are a few plain words.
//! - `unit="%"`: shown after the value. `zero="OFF"`: shown instead of 0.
//! - `range="0..400"`: the lowest and highest sensible number for a `field`. The mod menu shows a
//!   slider for it, and Conviction.Sync clamps a co-op host's value into it.
//! - `adv`: under ADVANCED. `hide`: not shown. `master`: the mod's own on switch, never shown as a
//!   row: the checkbox in the mod list sets it (and switches the ASI on / off).
//! - `local`: a setting that only affects this player's own PC (HUD, sounds, logging, FOV...), so
//!   two co-op players may set it differently. It doesn't count towards the fingerprint. Key
//!   bindings (`key`) are always local.
//! - `solo`: only works outside co-op (it can't be kept the same on both PCs, like a cheat or a
//!   local key press that changes the game). The mod ignores it in a co-op session, and the mod
//!   menu shows it locked there.
//! - `restart`: a new value only takes effect when the game starts (the mod can't apply it while
//!   running). Conviction.Sync uses it: a host's value for such a key needs a restart on the guest.
//!   Mods that export `ConvictionReload` re-read every other key when asked; for mods without that
//!   export every key counts as `restart`. Every other key changes while the game runs and is
//!   listed on the LIVE page.
//!
//! `;@section` goes directly above a `[Section]` header: `title="..."` renames it, `hide` hides the
//! whole section (data tables), and its keys then need no `;@` lines. `local` makes every key in it
//! local, `solo` makes every key in it solo.
//! `;@preset` lines (anywhere, ended by a blank line) give the mod's presets: `name="..."` and
//! `tip="..."` start one, then `Key=value` pairs set its values (`Section.Key=value` when the key is
//! in more than one section; quote values with spaces). A preset can go on over several lines:
//!
//! ```ini
//! ;@preset name="SUBTLE" tip="A light glow." Strength=50 Radius=2
//! ;@preset name="STRONG" tip="A heavy glow."
//! ;@preset Strength=150 Radius=4
//! ```
//!
//! Every preset sets the same keys, the values fit their `;@` lines, and the file as shipped
//! matches one of them (`check_shipped`): that one is the mod's default. The mod page shows them
//! as a PRESET row with the one matching the current values marked.
//!
//! `;@mod` (anywhere) needs `title` and `tip`. Add the flag `server` if the mod changes the co-op
//! simulation (AI, weapons, physics, rules: anything both players must match); it gets a server
//! icon and its settings count towards the footer fingerprint (all but the `local` ones, and the
//! file's comments and layout never count). Look-and-sound-only mods leave it off. Add the flag
//! `experimental` to a mod that is unfinished: the list shows a yellow EXPERIMENTAL tag.
//!
//! [`check`] lists everything missing or malformed; `check-ini.exe` runs it from every mod's
//! build.bat, so a mod can't be built without it. INIs with no `;@` lines at all (third-party
//! FusionFix) fall back to the built-in rules below and automatic names.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use crate::i18n::{mark, mod_text, tr};
use crate::ini::{Entry, IniFile};
use crate::mods;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ctl {
    /// Switch if the value is 0/1 and the comment lists no other numbers, else a text box.
    Auto,
    Switch,
    /// Text box, never a switch (counts, sizes).
    Field,
    /// Press-a-key binding (names understood by the mods' shared key parser).
    Key,
    /// One of a fixed list: (value written to the INI, label shown).
    Choice(&'static [(&'static str, &'static str)]),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Vis {
    Basic,
    Advanced,
    Hidden,
    /// The mod's own on switch (`master`): set by the mod list's checkbox, never a row.
    Master,
}

#[derive(Clone, Copy, Debug)]
pub struct Rule {
    m: &'static str,
    s: &'static str,
    k: &'static str,
    pub label: &'static str,
    pub ctl: Ctl,
    pub vis: Vis,
    pub unit: &'static str,
    /// Shown instead of the value when it is 0.
    pub zero: &'static str,
    /// Hover text: what it does, in a few plain words.
    pub tip: &'static str,
    /// Only takes effect when the game starts (`restart`).
    pub restart: bool,
    /// `range="lo..hi"` of a number field, if given.
    pub range: Option<(f64, f64)>,
}

impl Rule {
    const fn new(m: &'static str, s: &'static str, k: &'static str) -> Self {
        Rule { m, s, k, label: "", ctl: Ctl::Auto, vis: Vis::Basic, unit: "", zero: "", tip: "", restart: false, range: None }
    }
    const fn l(mut self, label: &'static str) -> Self {
        self.label = label;
        self
    }
    const fn adv(mut self) -> Self {
        self.vis = Vis::Advanced;
        self
    }
    const fn hide(mut self) -> Self {
        self.vis = Vis::Hidden;
        self
    }
    const fn sw(mut self) -> Self {
        self.ctl = Ctl::Switch;
        self
    }
    const fn t(mut self, tip: &'static str) -> Self {
        self.tip = tip;
        self
    }
}

// ---------------------------------------------------------------------------------------------
// Built-in rules, only for INIs without annotations (third-party files)
// ---------------------------------------------------------------------------------------------

const FF: &str = "SplinterCellConviction.FusionFix";

/// First match wins: "" = any mod, "*" = any section / key.
const RULES: &[Rule] = &[
    Rule::new("", "*", "LiveReload").hide(),
    // FusionFix (WindowedMode must stay on for the Windowed mod; SkipIntro stays off: its Press Start
    // skip leaves the any-key listeners alive, so the first click later starts a Deniable Ops match.
    // ConvictionSystem skips the intro and Press Start instead.)
    Rule::new(FF, "*", "WindowedMode").hide(),
    Rule::new(FF, "*", "SkipIntro").hide(),
    Rule::new(FF, "*", "DisableNegativeMouseAcceleration").sw().t(mark("Mouse turns the same at any speed.")),
    Rule::new(FF, "*", "UltraWideSupport").sw().t(mark("Correct picture on ultrawide screens.")),
    Rule::new(FF, "*", "DisableDOF").l(mark("DISABLE DEPTH OF FIELD")).sw().t(mark("No blur on things far away or close up.")),
    Rule::new(FF, "*", "DisableBlackAndWhiteFilter").sw().t(mark("No black-and-white screen when you're hidden.")),
    Rule::new(FF, "*", "DisableCharacterLighting").sw().t(mark("Enemies aren't lit up, so they blend into the scene.")),
    Rule::new(FF, "*", "EnhancedSonarVision").sw().t(mark("Better-looking sonar goggles.")),
    Rule::new(FF, "*", "BlacklistIndicators").sw().t(mark("Screen glows only when you're in the dark.")),
    Rule::new(FF, "*", "BlacklistControlScheme").sw().t(mark("Controls like Splinter Cell: Blacklist (toggle cover, hold to aim).")),
    Rule::new(FF, "*", "UnlockDLC").l(mark("UNLOCK DLC")).sw().t(mark("Unlocks DLC you can't get any more.")),
    Rule::new(FF, "*", "SkipSystemDetection").sw().adv().t(mark("Skips the hardware check at start-up.")),
    Rule::new(FF, "*", "ForceCPUAffinityToAllCores").l(mark("USE ALL CPU CORES")).sw().adv().t(mark("Lets the game use every CPU core.")),
    Rule::new(FF, "*", "ServerAddr").l(mark("LAN SERVER ADDRESS")).adv().t(mark("Address used for LAN play.")),
    Rule::new(FF, "*", "FixLAN").l(mark("FIX LAN")).sw().adv().t(mark("Makes LAN play work.")),
    Rule::new(FF, "*", "LightSyncRGB").l(mark("LOGITECH RGB LIGHTING")).sw().adv().t(mark("Logitech keyboard and mouse light up with the game.")),
    // Crashes the game at start-up; off on install (catalog.json).
    Rule::new(FF, "SPLITSCREEN", "Enable").hide(),
    Rule::new(FF, "2InstanceSplitScreen", "Enable").l(mark("TWO-WINDOW SPLIT SCREEN")).sw().adv().t(mark("Experimental: run two copies of the game for split screen.")),
    Rule::new(FF, "*", "*").sw(),
];

const BUILTIN_MOD_TIPS: &[(&str, &str)] = &[(FF, mark("General fixes and extras for the game."))];

const BUILTIN_SECTION_TITLES: &[(&str, &str, &str)] = &[(FF, "MAIN", mark("GENERAL")), (FF, "2InstanceSplitScreen", mark("SPLIT SCREEN"))];

fn matches(pat: &str, s: &str) -> bool {
    pat == "*" || pat.eq_ignore_ascii_case(s)
}

fn builtin_rule(mod_name: &str, e: &Entry) -> Rule {
    RULES
        .iter()
        .find(|r| (r.m.is_empty() || r.m.eq_ignore_ascii_case(mod_name)) && matches(r.s, &e.section) && matches(r.k, &e.key))
        .copied()
        .unwrap_or(Rule::new("", "*", "*"))
}

// ---------------------------------------------------------------------------------------------
// Annotations
// ---------------------------------------------------------------------------------------------

/// Annotation text lives as long as the program: strings are kept once each, so reloading a file
/// doesn't keep allocating.
pub fn intern(s: &str) -> &'static str {
    static SET: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut set = SET.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&x) = set.get(s) {
        return x;
    }
    let x: &'static str = Box::leak(s.to_owned().into_boxed_str());
    set.insert(x);
    x
}

type Opts = &'static [(&'static str, &'static str)];

fn intern_opts(v: Vec<(&'static str, &'static str)>) -> Opts {
    static SET: OnceLock<Mutex<HashSet<Opts>>> = OnceLock::new();
    let mut set = SET.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&x) = set.get(v.as_slice()) {
        return x;
    }
    let x: Opts = Box::leak(v.into_boxed_slice());
    set.insert(x);
    x
}

type Words = Vec<(String, Option<String>)>;

/// Splits `name name="quoted \"text\"" name=bare` into (name, value) pairs.
fn tokens(s: &str) -> Result<Words, String> {
    let mut out = Vec::new();
    let mut it = s.chars().peekable();
    loop {
        while it.next_if(|c| c.is_whitespace()).is_some() {}
        let Some(&first) = it.peek() else { return Ok(out) };
        let mut name = String::new();
        while let Some(c) = it.next_if(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
            name.push(c);
        }
        if name.is_empty() {
            return Err(format!("unexpected '{first}'"));
        }
        if it.next_if_eq(&'=').is_none() {
            out.push((name, None));
            continue;
        }
        let mut v = String::new();
        if it.next_if_eq(&'"').is_some() {
            loop {
                match it.next() {
                    None => return Err(format!("{name}: missing closing quote")),
                    Some('"') => break,
                    Some('\\') => match it.next() {
                        Some(c @ ('"' | '\\')) => v.push(c),
                        _ => return Err(format!("{name}: only \\\" and \\\\ can follow a backslash")),
                    },
                    Some(c) => v.push(c),
                }
            }
        } else {
            while let Some(c) = it.next_if(|c| !c.is_whitespace()) {
                v.push(c);
            }
        }
        out.push((name, Some(v)));
    }
}

/// Reads annotation lines: only the `allowed` words, each at most once.
fn read_words(lines: &[String], allowed: &[&str], problems: &mut Vec<String>, at: &str) -> Words {
    let mut words: Words = Vec::new();
    for l in lines {
        match tokens(l) {
            Ok(t) => {
                for (n, v) in t {
                    if !allowed.contains(&n.as_str()) {
                        problems.push(format!("{at}: unknown word '{n}'"));
                    } else if words.iter().any(|(w, _)| *w == n) {
                        problems.push(format!("{at}: '{n}' given twice"));
                    } else {
                        words.push((n, v));
                    }
                }
            }
            Err(e) => problems.push(format!("{at}: {e}")),
        }
    }
    words
}

fn word<'a>(words: &'a Words, name: &str) -> Option<&'a str> {
    words.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_deref().unwrap_or(""))
}

fn has(words: &Words, name: &str) -> bool {
    words.iter().any(|(n, _)| n == name)
}

const MOD_WORDS: &[&str] = &["title", "tip", "server", "experimental"];
const SECTION_WORDS: &[&str] = &["title", "hide", "local", "solo"];
const KEY_WORDS: &[&str] = &["label", "tip", "unit", "zero", "range", "choice", "switch", "field", "key", "adv", "hide", "master", "local", "solo", "restart"];
const FLAGS: &[&str] = &["switch", "field", "key", "adv", "hide", "master", "local", "solo", "restart"];

/// True if the file describes itself with `;@` lines (then the built-in rules are not used).
pub fn annotated(ini: &IniFile) -> bool {
    ini.annotated()
}

fn section_words(ini: &IniFile, section: &str) -> Words {
    ini.section(section).map(|s| read_words(&s.meta, SECTION_WORDS, &mut Vec::new(), "")).unwrap_or_default()
}

fn mod_words(ini: &IniFile) -> Words {
    read_words(&ini.mod_meta, MOD_WORDS, &mut Vec::new(), "")
}

/// The rule written in an entry's `;@` lines. Problems found on the way go to `problems`.
fn annotated_rule(e: &Entry, problems: &mut Vec<String>) -> Rule {
    let at = format!("[{}] {}", e.section, e.key);
    let mut r = Rule::new("", "*", "*");
    if e.meta.is_empty() {
        problems.push(format!("{at}: no ;@ line above it"));
        r.vis = Vis::Advanced; // still reachable, out of the way
        return r;
    }
    let w = read_words(&e.meta, KEY_WORDS, problems, &at);
    for (n, v) in &w {
        let flag = FLAGS.contains(&n.as_str());
        if flag && v.is_some() {
            problems.push(format!("{at}: '{n}' takes no value"));
        } else if !flag && v.is_none() {
            problems.push(format!("{at}: '{n}' needs a value, like {n}=\"...\""));
        }
    }
    let vis: Vec<&str> = ["adv", "hide", "master"].into_iter().filter(|v| has(&w, v)).collect();
    if vis.len() > 1 {
        problems.push(format!("{at}: use only one of adv / hide / master"));
    }
    r.vis = match vis.first() {
        Some(&"hide") => Vis::Hidden,
        Some(&"adv") => Vis::Advanced,
        Some(&"master") => Vis::Master,
        _ => Vis::Basic,
    };
    let ctls: Vec<&str> = ["switch", "field", "key", "choice"].into_iter().filter(|c| has(&w, c)).collect();
    if ctls.len() > 1 {
        problems.push(format!("{at}: more than one control ({})", ctls.join(", ")));
    }
    r.ctl = match ctls.first() {
        Some(&"switch") => Ctl::Switch,
        Some(&"field") => Ctl::Field,
        Some(&"key") => Ctl::Key,
        Some(&"choice") => {
            let mut opts = Vec::new();
            for part in word(&w, "choice").unwrap_or("").split('|') {
                match part.split_once('=') {
                    Some((v, l)) if !v.trim().is_empty() && !l.trim().is_empty() => opts.push((intern(v.trim()), intern(l.trim()))),
                    _ => problems.push(format!("{at}: choice option '{part}' must be value=LABEL")),
                }
            }
            if opts.is_empty() {
                Ctl::Field
            } else {
                Ctl::Choice(intern_opts(opts))
            }
        }
        _ => Ctl::Auto,
    };
    r.label = intern(word(&w, "label").unwrap_or(""));
    r.tip = intern(word(&w, "tip").unwrap_or(""));
    r.unit = intern(word(&w, "unit").unwrap_or(""));
    r.zero = intern(word(&w, "zero").unwrap_or(""));
    r.restart = has(&w, "restart");
    if let Some(range) = word(&w, "range") {
        r.range = parse_range(range);
        if r.range.is_none() {
            problems.push(format!("{at}: range=\"{range}\" must be low..high, like range=\"0..100\""));
        } else if r.ctl != Ctl::Field {
            problems.push(format!("{at}: range only goes with field"));
        }
    }
    if r.vis != Vis::Hidden {
        if r.ctl == Ctl::Auto {
            problems.push(format!("{at}: needs a control: switch, field, key or choice=\"...\""));
        }
        if r.label.is_empty() {
            problems.push(format!("{at}: needs label=\"...\""));
        }
        if r.tip.is_empty() {
            problems.push(format!("{at}: needs tip=\"...\""));
        }
    }
    let v = e.value.trim();
    if r.vis == Vis::Master && r.ctl != Ctl::Switch {
        problems.push(format!("{at}: master must be a switch"));
    }
    if r.ctl == Ctl::Switch && v != "0" && v != "1" {
        problems.push(format!("{at}: switch, but the value is '{v}' (not 0 or 1)"));
    }
    if let Ctl::Choice(opts) = r.ctl {
        if !opts.iter().any(|(o, _)| o.eq_ignore_ascii_case(v)) {
            problems.push(format!("{at}: value '{v}' is not one of the choices"));
        }
    }
    if let (Some((lo, hi)), Ok(n)) = (r.range, v.parse::<f64>()) {
        if n < lo || n > hi {
            problems.push(format!("{at}: value {v} is outside range {lo}..{hi}"));
        }
    }
    r
}

/// "lo..hi" with lo < hi.
pub fn parse_range(s: &str) -> Option<(f64, f64)> {
    let (a, b) = s.split_once("..")?;
    let (lo, hi) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
    (lo < hi && lo.is_finite() && hi.is_finite()).then_some((lo, hi))
}

/// Everything wrong with a mod INI's annotations; empty when the mod manager can show it fully.
#[allow(dead_code)] // used by check-ini and the tests
pub fn check(ini: &IniFile) -> Vec<String> {
    let mut p = Vec::new();
    if ini.mod_meta.is_empty() {
        p.push("no ;@mod title=\"...\" tip=\"...\" line".to_string());
    } else {
        let w = read_words(&ini.mod_meta, MOD_WORDS, &mut p, ";@mod");
        for n in ["title", "tip"] {
            if word(&w, n).is_none_or(str::is_empty) {
                p.push(format!(";@mod: needs {n}=\"...\""));
            }
        }
        for f in ["server", "experimental"] {
            if word(&w, f).is_some_and(|v| !v.is_empty()) {
                p.push(format!(";@mod: '{f}' takes no value"));
            }
        }
    }
    for s in &ini.sections {
        let at = format!(";@section [{}]", s.name);
        let w = read_words(&s.meta, SECTION_WORDS, &mut p, &at);
        if has(&w, "title") && word(&w, "title").is_none_or(str::is_empty) {
            p.push(format!("{at}: title is empty"));
        }
        for f in ["hide", "local", "solo"] {
            if word(&w, f).is_some_and(|v| !v.is_empty()) {
                p.push(format!("{at}: '{f}' takes no value"));
            }
        }
    }
    p.extend(check_presets(ini));
    for n in &ini.stray_meta {
        p.push(format!("line {n}: ;@ line is not directly above a key or [section] (no blank line in between)"));
    }
    for e in &ini.entries {
        if !has(&section_words(ini, &e.section), "hide") {
            annotated_rule(e, &mut p);
        }
    }
    p
}

// ---------------------------------------------------------------------------------------------
// Translations
// ---------------------------------------------------------------------------------------------

/// Every text the manager shows from this INI's `;@` lines (English, file order, once each): what
/// its `.lang` must translate. Units only when they hold a word (`x SCREEN`); `%`, `ms`... stay.
pub fn texts(ini: &IniFile) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |s: &str| {
        let s = s.trim();
        if !s.is_empty() && !out.iter().any(|o| o == s) {
            out.push(s.to_string());
        }
    };
    let m = mod_words(ini);
    for n in ["title", "tip"] {
        add(word(&m, n).unwrap_or(""));
    }
    for p in read_presets(ini, &mut Vec::new()) {
        add(p.name);
        add(p.tip);
    }
    for s in &ini.sections {
        let w = section_words(ini, &s.name);
        if !has(&w, "hide") {
            add(word(&w, "title").unwrap_or(""));
        }
    }
    for e in &ini.entries {
        if has(&section_words(ini, &e.section), "hide") {
            continue;
        }
        let r = annotated_rule(e, &mut Vec::new());
        if r.vis == Vis::Hidden {
            continue;
        }
        add(r.label);
        if let Ctl::Choice(opts) = r.ctl {
            for (_, l) in opts {
                add(l);
            }
        }
        add(r.zero);
        if r.unit.contains(' ') {
            add(r.unit);
        }
        add(r.tip);
    }
    out
}

/// Problems with an annotated INI's `<stem>.lang`: missing, unreadable, a text without every
/// language, or a group the INI no longer uses.
#[allow(dead_code)] // used by check-ini and the tests
pub fn check_lang(ini: &IniFile) -> Vec<String> {
    if !annotated(ini) {
        return Vec::new();
    }
    let path = crate::i18n::lang_path(&ini.path);
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
    let text = match std::fs::read(&path) {
        Ok(b) => match String::from_utf8(b) {
            Ok(t) => t,
            Err(_) => return vec![format!("{name}: not UTF-8")],
        },
        Err(_) => return vec![format!("no {name} beside it (the ;@ text in every language)")],
    };
    let mut p = Vec::new();
    let groups = crate::i18n::parse(&text, &mut p);
    let mut p: Vec<String> = p.into_iter().map(|m| format!("{name}: {m}")).collect();
    let want = texts(ini);
    for w in &want {
        match groups.iter().find(|g| &g.en == w) {
            None => p.push(format!("{name}: no en={w}")),
            Some(g) => {
                let miss: Vec<&str> = (1..crate::i18n::COUNT)
                    .filter(|l| !g.tr.iter().any(|(x, t)| x == l && !t.is_empty()))
                    .map(|l| crate::i18n::CODES[l])
                    .collect();
                if !miss.is_empty() {
                    p.push(format!("{name} line {}: '{w}' has no {}", g.line, miss.join(", ")));
                }
            }
        }
    }
    for g in groups.iter().filter(|g| !want.contains(&g.en)) {
        p.push(format!("{name} line {}: en={} is not used by the INI any more", g.line, g.en));
    }
    p
}

// ---------------------------------------------------------------------------------------------
// Presets
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Preset {
    pub name: &'static str,
    pub tip: &'static str,
    /// (entry index, value) in the order written.
    pub values: Vec<(usize, String)>,
}

/// The entry a preset's `Key` or `Section.Key` means: a key found in one section only, else
/// `Section.Key`. Err: why it can't be used.
fn preset_entry(ini: &IniFile, name: &str) -> Result<usize, String> {
    // First occurrence of the key in each matching section.
    let find = |sec: Option<&str>, key: &str| -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for (i, e) in ini.entries.iter().enumerate() {
            let fits = e.key.eq_ignore_ascii_case(key) && sec.is_none_or(|s| s.eq_ignore_ascii_case(&e.section));
            if fits && !out.iter().any(|&j| ini.entries[j].section.eq_ignore_ascii_case(&e.section)) {
                out.push(i);
            }
        }
        out
    };
    let whole = find(None, name);
    match whole.len() {
        1 => return Ok(whole[0]),
        0 => {}
        _ => return Err(format!("'{name}' is in more than one section: write Section.{name}")),
    }
    if let Some((sec, key)) = name.split_once('.') {
        if let [i] = find(Some(sec), key)[..] {
            return Ok(i);
        }
    }
    Err(format!("no key '{name}' in the file"))
}

/// Reads the `;@preset` lines. Problems go to `problems`.
fn read_presets(ini: &IniFile, problems: &mut Vec<String>) -> Vec<Preset> {
    let mut out: Vec<Preset> = Vec::new();
    for line in &ini.preset_meta {
        let words = match tokens(line) {
            Ok(w) => w,
            Err(e) => {
                problems.push(format!(";@preset: {e}"));
                continue;
            }
        };
        if let Some((_, name)) = words.iter().find(|(n, _)| n == "name") {
            let name = name.as_deref().unwrap_or("").trim();
            if out.iter().any(|p| p.name.eq_ignore_ascii_case(name)) {
                problems.push(format!(";@preset {name}: name given twice"));
            }
            out.push(Preset { name: intern(name), tip: "", values: Vec::new() });
        }
        let Some(p) = out.last_mut() else {
            problems.push(";@preset: start with name=\"...\"".to_string());
            continue;
        };
        let at = format!(";@preset {}", p.name);
        for (n, v) in words {
            match (n.as_str(), v) {
                ("name", _) => {}
                ("tip", Some(t)) => p.tip = intern(t.trim()),
                (_, None) => problems.push(format!("{at}: '{n}' needs a value, like {n}=1")),
                (_, Some(v)) => match preset_entry(ini, &n) {
                    Ok(i) if p.values.iter().any(|(j, _)| *j == i) => problems.push(format!("{at}: '{n}' given twice")),
                    Ok(i) => p.values.push((i, v)),
                    Err(e) => problems.push(format!("{at}: {e}")),
                },
            }
        }
    }
    out
}

/// The mod's presets (keys that can't be found are left out), names and tips in the chosen language.
pub fn presets(ini: &IniFile) -> Vec<Preset> {
    let mut ps = read_presets(ini, &mut Vec::new());
    for p in &mut ps {
        p.name = mod_text(&ini.path, p.name);
        p.tip = mod_text(&ini.path, p.tip);
    }
    ps
}

/// Same setting value: equal text (any case) or the same number ("60" and "60.0").
pub fn same_value(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    a.eq_ignore_ascii_case(b) || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if x == y)
}

/// The preset all of whose values the file has now.
pub fn active_preset(ini: &IniFile, presets: &[Preset]) -> Option<usize> {
    presets.iter().position(|p| !p.values.is_empty() && p.values.iter().all(|(i, v)| same_value(&ini.entries[*i].value, v)))
}

fn check_presets(ini: &IniFile) -> Vec<String> {
    let mut p = Vec::new();
    for n in &ini.preset_glued {
        p.push(format!("line {n}: ;@preset lines need a blank line before the next key or [section]"));
    }
    let presets = read_presets(ini, &mut p);
    if presets.len() == 1 {
        p.push(format!(";@preset {}: one preset alone; give at least two", presets[0].name));
    }
    let keys = |x: &Preset| {
        let mut k: Vec<usize> = x.values.iter().map(|(i, _)| *i).collect();
        k.sort_unstable();
        k
    };
    for (n, pr) in presets.iter().enumerate() {
        let at = format!(";@preset {}", pr.name);
        if pr.name.is_empty() {
            p.push(";@preset: name is empty".to_string());
        }
        if pr.tip.is_empty() {
            p.push(format!("{at}: needs tip=\"...\""));
        }
        if pr.values.is_empty() {
            p.push(format!("{at}: sets nothing"));
        }
        for (i, v) in &pr.values {
            let e = &ini.entries[*i];
            if !crate::text::valid_value(v) {
                p.push(format!("{at}: [{}] {}: value '{v}' can't be saved", e.section, e.key));
            }
            if has(&section_words(ini, &e.section), "hide") {
                continue;
            }
            // The value checks of the key's own `;@` line, run on the preset's value.
            let mut probe = e.clone();
            probe.value = v.clone();
            let mut found = Vec::new();
            annotated_rule(&probe, &mut found);
            p.extend(found.into_iter().filter(|f| f.contains("value")).map(|f| format!("{at}: {f}")));
        }
        if n > 0 && keys(pr) != keys(&presets[0]) {
            p.push(format!("{at}: sets other keys than {} (every preset sets the same ones)", presets[0].name));
        }
    }
    p
}

/// A mod's INI as shipped: with presets, its values must be one of them (the default).
#[allow(dead_code)] // used by check-ini and the tests
pub fn check_shipped(ini: &IniFile) -> Vec<String> {
    let presets = presets(ini);
    if presets.len() < 2 || active_preset(ini, &presets).is_some() {
        return Vec::new();
    }
    let off: Vec<String> = presets[0]
        .values
        .iter()
        .filter(|(i, v)| !same_value(&ini.entries[*i].value, v))
        .map(|(i, v)| format!("{} {v} (file {})", ini.entries[*i].key, ini.entries[*i].value))
        .collect();
    vec![format!("the values as shipped match no preset (the default must be one); {}: {}", presets[0].name, off.join(", "))]
}

// ---------------------------------------------------------------------------------------------
// What the screens use
// ---------------------------------------------------------------------------------------------

/// The rule for one entry, with the automatic control resolved.
pub fn rule(mod_name: &str, ini: &IniFile, e: &Entry) -> Rule {
    let own = annotated(ini);
    let mut r = if !own {
        builtin_rule(mod_name, e)
    } else if has(&section_words(ini, &e.section), "hide") {
        Rule::new("", "*", "*").hide()
    } else {
        annotated_rule(e, &mut Vec::new())
    };
    localize(ini, own, &mut r);
    let v = e.value.trim();
    if r.ctl == Ctl::Auto {
        r.ctl = if mods::is_switch(e) { Ctl::Switch } else { Ctl::Field };
    }
    // A forced switch only makes sense for 0 / 1.
    if r.ctl == Ctl::Switch && v != "0" && v != "1" {
        r.ctl = Ctl::Field;
    }
    r
}

/// The rule's text in the chosen language: the mod's `.lang`, or the manager's own table for the
/// built-in rules.
fn localize(ini: &IniFile, own: bool, r: &mut Rule) {
    if crate::i18n::current() == crate::i18n::EN {
        return;
    }
    let t = |s: &'static str| if own { mod_text(&ini.path, s) } else { tr(s) };
    r.label = t(r.label);
    r.tip = t(r.tip);
    r.zero = t(r.zero);
    r.unit = t(r.unit);
    if let Ctl::Choice(opts) = r.ctl {
        r.ctl = Ctl::Choice(intern_opts(opts.iter().map(|&(v, l)| (v, t(l))).collect()));
    }
}

pub fn label(r: &Rule, e: &Entry) -> String {
    if r.label.is_empty() {
        mods::friendly(&e.key)
    } else {
        r.label.to_string()
    }
}

pub fn mod_title(stem: &str, ini: Option<&IniFile>) -> String {
    ini.and_then(|ini| word(&mod_words(ini), "title").map(|t| mod_text(&ini.path, intern(t)).to_string()))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| mods::display_name(stem))
}

pub fn mod_tip(stem: &str, ini: Option<&IniFile>) -> &'static str {
    ini.and_then(|ini| word(&mod_words(ini), "tip").map(|t| mod_text(&ini.path, intern(t))))
        .filter(|t| !t.is_empty())
        .or_else(|| BUILTIN_MOD_TIPS.iter().find(|(m, _)| m.eq_ignore_ascii_case(stem)).map(|(_, t)| tr(t)))
        .unwrap_or("")
}

/// True if the mod changes the shared co-op simulation (`;@mod ... server`), so both players need
/// the same copy. Only these count towards the footer fingerprint.
pub fn mod_server(ini: &IniFile) -> bool {
    if let Some(server) = ini.path.file_stem().and_then(|s| s.to_str()).and_then(crate::coop_registry::server) {
        return server;
    }
    has(&mod_words(ini), "server")
}

/// True if the mod is marked unfinished (`;@mod ... experimental`): shown with a yellow tag.
pub fn mod_experimental(ini: &IniFile) -> bool {
    has(&mod_words(ini), "experimental")
}

/// True if both co-op players need the same value for this entry: everything except key bindings
/// and settings marked `local` (on the key or its section). Files without annotations: everything.
pub fn synced(ini: &IniFile, e: &Entry) -> bool {
    if !annotated(ini) {
        return true;
    }
    if has(&section_words(ini, &e.section), "local") || solo(ini, e) {
        return false;
    }
    let w = read_words(&e.meta, KEY_WORDS, &mut Vec::new(), "");
    !has(&w, "local") && !has(&w, "key")
}

/// True if the setting only works outside co-op (`solo` on the key or its section).
pub fn solo(ini: &IniFile, e: &Entry) -> bool {
    annotated(ini)
        && (has(&section_words(ini, &e.section), "solo") || has(&read_words(&e.meta, KEY_WORDS, &mut Vec::new(), ""), "solo"))
}

pub fn section_title(stem: &str, ini: &IniFile, section: &str) -> String {
    word(&section_words(ini, section), "title")
        .filter(|t| !t.is_empty())
        .map(|t| mod_text(&ini.path, intern(t)).to_string())
        .or_else(|| {
            BUILTIN_SECTION_TITLES
                .iter()
                .find(|(m, s, _)| m.eq_ignore_ascii_case(stem) && s.eq_ignore_ascii_case(section))
                .map(|(_, _, t)| tr(t).to_string())
        })
        .unwrap_or_else(|| if section.is_empty() { tr("GENERAL").to_string() } else { mods::friendly_section(section) })
}

/// What a field shows when it is not being edited.
pub fn shown_value(r: &Rule, value: &str) -> (String, bool) {
    let v = value.trim();
    if let Ctl::Choice(opts) = r.ctl {
        if let Some((_, l)) = opts.iter().find(|(o, _)| o.eq_ignore_ascii_case(v)) {
            return (l.to_string(), false);
        }
    }
    if v == "0" && !r.zero.is_empty() {
        return (r.zero.to_string(), true);
    }
    match v.to_ascii_lowercase().as_str() {
        "" | "-1" | "keep" => (tr("DEFAULT").to_string(), true),
        "auto" => (tr("AUTO").to_string(), true),
        "unlimited" => (tr("UNLIMITED").to_string(), true),
        "none" if r.ctl == Ctl::Key => (tr("UNBOUND").to_string(), true),
        _ => (v.to_string(), false),
    }
}

/// The rows a mod's page shows (Basic and Advanced), in file order with each section's rows
/// together (a section named twice in the file is shown once, where it first appears).
pub fn rows(stem: &str, ini: &IniFile) -> Vec<(usize, Rule)> {
    let own = annotated(ini);
    let mut out: Vec<(usize, Rule)> = ini
        .entries
        .iter()
        .enumerate()
        // Files without annotations: skip blank values and debug switches automatically.
        .filter(|(_, e)| own || mods::shown(e))
        .map(|(i, e)| (i, rule(stem, ini, e)))
        .filter(|(_, r)| matches!(r.vis, Vis::Basic | Vis::Advanced))
        .collect();
    let mut order: std::collections::HashMap<&str, usize> = Default::default();
    for (i, _) in &out {
        let n = order.len();
        order.entry(ini.entries[*i].section.as_str()).or_insert(n);
    }
    if out.windows(2).any(|w| order[ini.entries[w[0].0].section.as_str()] > order[ini.entries[w[1].0].section.as_str()]) {
        out.sort_by_key(|(i, _)| order[ini.entries[*i].section.as_str()]); // stable
    }
    out
}

/// The mod's own on switch (`master`): entry index and rule.
pub fn master(stem: &str, ini: &IniFile) -> Option<(usize, Rule)> {
    if !annotated(ini) {
        return None;
    }
    ini.entries.iter().enumerate().map(|(i, e)| (i, rule(stem, ini, e))).find(|(_, r)| r.vis == Vis::Master && r.ctl == Ctl::Switch)
}

/// Mod INIs to check: `Conviction*.ini` (not the ConvictionINI_* engine tables) in each folder.
#[allow(dead_code)] // used by check-ini and the tests
pub fn mod_inis(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .filter(|f| {
            let n = f.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
            n.starts_with("conviction") && !n.starts_with("convictionini_") && n.ends_with(".ini") && f.is_file()
        })
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn parse(text: &str) -> IniFile {
        IniFile::parse(PathBuf::from("t.ini"), text, None)
    }

    const GOOD: &str = r#";@mod title="TEST MOD" tip="Does a thing."
; header

[MAIN]
;@ hide local
Log=1

;@section title="THE KEYS"
[Keys]
; F1-F12, A-Z ...
;@ label="GOD KEY" key tip="Press for god mode."
God=F10
;@ label="MODE" choice="Key=HOLD KEY|Always=ALWAYS" tip="How it works."
Mode=Key
;@ label="RANGE" field unit="%" zero="OFF" adv
;@ tip="Say \"hi\" \\ bye"
Range=0
;@ label="ENABLED" switch master tip="On."
Enabled=1

;@section hide
[Table]
A=1
B=2

;@section title="LOOK" local
[Look]
;@ label="FOV" field tip="How wide."
Fov=90
"#;

    #[test]
    fn ranges_and_solo() {
        let ini = parse(concat!(
            ";@mod title=\"X\" tip=\"t\"
[A]
",
            ";@ label=\"N\" field range=\"0..10\" solo restart tip=\"t\"
N=5
",
            ";@ label=\"M\" switch range=\"0..1\" tip=\"t\"
M=1
",
            ";@ label=\"O\" field range=\"9..1\" tip=\"t\"
O=4
",
            ";@ label=\"P\" field range=\"0..3\" tip=\"t\"
P=7
",
        ));
        let n = rule("X", &ini, &ini.entries[0]);
        assert_eq!(n.range, Some((0., 10.)));
        assert!(n.restart && solo(&ini, &ini.entries[0]) && !solo(&ini, &ini.entries[1]));
        let p = check(&ini);
        assert!(p.iter().any(|m| m.contains("[A] M: range only goes with field")), "{p:#?}");
        assert!(p.iter().any(|m| m.contains("[A] O: range=\"9..1\" must be low..high")), "{p:#?}");
        assert!(p.iter().any(|m| m.contains("[A] P: value 7 is outside range")), "{p:#?}");
        assert_eq!(p.len(), 3, "{p:#?}");
    }

    #[test]
    fn reads_annotations() {
        let ini = parse(GOOD);
        assert!(check(&ini).is_empty(), "{:#?}", check(&ini));
        assert_eq!(mod_title("X", Some(&ini)), "TEST MOD");
        assert_eq!(mod_tip("X", Some(&ini)), "Does a thing.");
        assert!(!mod_server(&ini));
        let srv = parse(&GOOD.replacen("tip=\"Does a thing.\"", "tip=\"Does a thing.\" server", 1));
        assert!(check(&srv).is_empty(), "{:#?}", check(&srv));
        assert!(mod_server(&srv));
        assert!(!mod_experimental(&ini) && !mod_experimental(&srv));
        let exp = parse(&GOOD.replacen("tip=\"Does a thing.\"", "tip=\"Does a thing.\" server experimental", 1));
        assert!(check(&exp).is_empty(), "{:#?}", check(&exp));
        assert!(mod_experimental(&exp) && mod_server(&exp));
        let bad = parse(&GOOD.replacen("tip=\"Does a thing.\"", "tip=\"Does a thing.\" experimental=\"yes\"", 1));
        assert!(check(&bad).iter().any(|x| x.contains("experimental")), "{:#?}", check(&bad));
        assert_eq!(ini.header, "header");
        assert_eq!(ini.entries[1].desc, "F1-F12, A-Z ...");
        assert_eq!(section_title("X", &ini, "Keys"), "THE KEYS");
        let r = |k: &str| rule("X", &ini, ini.entries.iter().find(|e| e.key == k).unwrap());
        assert_eq!(r("God").ctl, Ctl::Key);
        assert_eq!(r("God").label, "GOD KEY");
        assert_eq!(r("Mode").ctl, Ctl::Choice(&[("Key", "HOLD KEY"), ("Always", "ALWAYS")]));
        let range = r("Range");
        assert_eq!((range.ctl, range.vis, range.unit, range.zero, range.tip), (Ctl::Field, Vis::Advanced, "%", "OFF", r#"Say "hi" \ bye"#));
        assert_eq!(r("Enabled").vis, Vis::Master);
        assert_eq!(master("X", &ini).map(|(i, _)| ini.entries[i].key.as_str()), Some("Enabled"));
        assert_eq!(r("Log").vis, Vis::Hidden);
        assert_eq!(r("A").vis, Vis::Hidden);
        let synced_keys: Vec<&str> = ini.entries.iter().filter(|e| synced(&ini, e)).map(|e| e.key.as_str()).collect();
        assert_eq!(synced_keys, ["Mode", "Range", "Enabled", "A", "B"], "Log is local, God is a key binding");
        let shown: Vec<&str> = rows("X", &ini).iter().map(|(i, _)| ini.entries[*i].key.as_str()).collect();
        assert_eq!(shown, ["God", "Mode", "Range", "Fov"]);
    }

    #[test]
    fn finds_mistakes() {
        let bad = r#";@mod title="T"
[MAIN]
Log=1
;@ label="A" switch tip="t" adv hide
A=2
;@ label="B" tip="t" colour="red"
B=1
;@ label="C" choice="x|y=Y" tip="t"
C=z
;@ label="D" field tip="unclosed
D=1
;@ label="E" field tip="t"

E=1
;@ switch=1 label tip="t"
F=1
"#;
        let p = check(&parse(bad));
        let want = [
            ";@mod: needs tip",
            "[MAIN] Log: no ;@ line",
            "[MAIN] A: use only one of adv / hide / master",
            "[MAIN] A: switch, but the value is '2'",
            "[MAIN] B: unknown word 'colour'",
            "[MAIN] B: needs a control",
            "[MAIN] C: choice option 'x' must be value=LABEL",
            "[MAIN] C: value 'z' is not one of the choices",
            "[MAIN] D: tip: missing closing quote",
            "line 12: ;@ line is not directly above",
            "[MAIN] E: no ;@ line",
            "[MAIN] F: 'switch' takes no value",
            "[MAIN] F: 'label' needs a value",
        ];
        for w in want {
            assert!(p.iter().any(|x| x.starts_with(w)), "missing '{w}' in {p:#?}");
        }
    }

    #[test]
    fn presets() {
        let text = concat!(
            ";@mod title=\"X\" tip=\"t\"\n",
            ";@preset name=\"LOW\" tip=\"Less.\" Amount=50 B.On=0\n",
            ";@preset name=\"HIGH\" tip=\"More.\"\n",
            ";@preset Amount=150.0 B.On=1\n",
            "\n[A]\n;@ label=\"AMOUNT\" field range=\"0..200\" tip=\"t\"\nAmount=150\n",
            ";@ label=\"ON\" switch tip=\"t\"\nOn=1\n",
            "[B]\n;@ label=\"ON\" switch tip=\"t\"\nOn=1\n",
        );
        let ini = parse(text);
        assert!(check(&ini).is_empty(), "{:#?}", check(&ini));
        assert!(check_shipped(&ini).is_empty());
        let ps = super::presets(&ini);
        assert_eq!(ps.iter().map(|p| p.name).collect::<Vec<_>>(), ["LOW", "HIGH"]);
        assert_eq!(ps[1].values, [(0, "150.0".to_string()), (2, "1".to_string())]);
        assert_eq!(active_preset(&ini, &ps), Some(1));
        assert!(check_shipped(&parse(&text.replace("Amount=150\n", "Amount=10\n"))).len() == 1);

        let bad = parse(concat!(
            ";@mod title=\"X\" tip=\"t\"\n",
            ";@preset name=\"LOW\" Amount=500 On=2 Nope=1\n",
            ";@preset name=\"HIGH\" tip=\"t\" Amount=1\n",
            "[A]\n;@ label=\"AMOUNT\" field range=\"0..200\" tip=\"t\"\nAmount=150\n",
            "[B]\n;@ label=\"ON\" switch tip=\"t\"\nOn=1\n[C]\n;@ hide\nOn=1\n",
        ));
        let p = check(&bad);
        let want = [
            "line 2: ;@preset lines need a blank line",
            ";@preset LOW: 'On' is in more than one section",
            ";@preset LOW: no key 'Nope'",
            ";@preset LOW: needs tip",
            ";@preset LOW: [A] Amount: value 500 is outside range",
        ];
        for w in want {
            assert!(p.iter().any(|x| x.starts_with(w)), "missing '{w}' in {p:#?}");
        }
        assert!(!p.iter().any(|x| x.contains("sets other keys")), "{p:#?}");
    }

    #[test]
    fn unannotated_files_use_builtin_rules() {
        let ini = parse("[MAIN]\nSkipIntro=1\nDisableDOF=1\nWindowedMode=1\nLiveReload=1\nLog=1\n");
        assert!(!annotated(&ini));
        let shown: Vec<&str> = rows(FF, &ini).iter().map(|(i, _)| ini.entries[*i].key.as_str()).collect();
        assert_eq!(shown, ["DisableDOF"]);
        assert_eq!(section_title(FF, &ini, "MAIN"), "GENERAL");
        // A section named twice: its rows stay together, where it first appears.
        let ini = parse("[A]\nA1=1\n[B]\nB1=1\n[A]\nA2=1\n[C]\nC1=1\n");
        let shown: Vec<&str> = rows("X", &ini).iter().map(|(i, _)| ini.entries[*i].key.as_str()).collect();
        assert_eq!(shown, ["A1", "A2", "B1", "C1"]);
        assert_eq!(mod_title(FF, Some(&ini)), "FUSION FIX");
        assert!(!mod_tip(FF, Some(&ini)).is_empty());
    }

    /// rows / master / synced / solo / check stay linear: big unannotated files and annotated
    /// files with a section per key (both were quadratic).
    #[test]
    fn scales_to_big_files() {
        let mut plain = String::new();
        for k in 0..40_000 {
            if k % 2_000 == 0 {
                plain.push_str(&format!("[Section{}]\r\n", k / 2_000));
            }
            plain.push_str(&format!("; comment {k}\r\nKey{k}={}\r\n", k % 2));
        }
        let mut many = String::from(";@mod title=\"X\" tip=\"t\"\r\n\r\n");
        for k in 0..20_000 {
            many.push_str(&format!(";@section title=\"S{k}\"\r\n[S{k}]\r\n;@ label=\"K\" field tip=\"t\"\r\nK={k}\r\n"));
        }
        let t = std::time::Instant::now();
        for (text, n) in [(plain, 40_000), (many, 20_000)] {
            let ini = parse(&text);
            assert_eq!(rows("X", &ini).len(), n);
            assert!(master("X", &ini).is_none());
            assert_eq!(ini.entries.iter().filter(|e| synced(&ini, e)).count(), n);
            assert!(!ini.entries.iter().any(|e| solo(&ini, e)));
            let _ = check(&ini);
        }
        assert!(t.elapsed() < std::time::Duration::from_secs(10), "{:?}", t.elapsed());
    }

    #[test]
    fn defaults_shown_as_words() {
        let r = Rule::new("", "*", "*");
        assert_eq!(shown_value(&r, "-1"), ("DEFAULT".to_string(), true));
        assert_eq!(shown_value(&r, ""), ("DEFAULT".to_string(), true));
    }

    /// Every Conviction mod INI, installed and in the source folders, is fully described.
    #[test]
    fn every_mod_ini_passes_the_check() {
        let scripts = Path::new(r"C:\Games\Splinter Cell Conviction\src\system\scripts");
        let projects = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("mods");
        let mut files = mod_inis(scripts);
        let mut source = 0;
        let mut bad = Vec::new();
        for d in std::fs::read_dir(&projects).into_iter().flatten().flatten() {
            let found = mod_inis(&d.path());
            source += found.len();
            for f in &found {
                let ini = IniFile::load(f).unwrap();
                bad.extend(check_shipped(&ini).into_iter().map(|p| format!("{}: {p}", f.display())));
                bad.extend(check_lang(&ini).into_iter().map(|p| format!("{}: {p}", f.display())));
                // Translations live beside the INI: the INI itself reads back byte for byte.
                let raw = std::fs::read(f).unwrap();
                if ini.to_bytes() != raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&raw) {
                    bad.push(format!("{}: doesn't read back byte for byte", f.display()));
                }
            }
            files.extend(found);
        }
        assert!(source >= 30, "found only {source} INIs under {}", projects.display());
        for f in &files {
            let ini = IniFile::load(f).unwrap();
            bad.extend(check(&ini).into_iter().map(|p| format!("{}: {p}", f.display())));
        }
        assert!(files.len() >= 20, "found only {} INIs", files.len());
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
