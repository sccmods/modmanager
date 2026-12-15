//! The MOD MENU page, at the top of the mod list above the divider: every setting that changes
//! while the game runs, from every switched-on mod, on one page.
//!
//! Conviction.Sync re-reads a mod's INI the moment it is saved (it calls the mod's exported
//! `ConvictionReload`) and writes `scripts\.sync\Status.txt`: whether that works right now, and
//! what is locked. Shared settings of server mods are locked during a co-op match (both PCs must
//! keep the same values), and as a guest the host decides them; the menu shows the host's values.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{canvas, div, prelude::*, px, relative, AnyElement, Bounds, Context, MouseButton, MouseDownEvent, Pixels, ScrollWheelEvent, SharedString};

use crate::i18n::{tr, trf};
use crate::ini::Entry;
use crate::mods::Mod;

use super::disk::Stamp;
use super::view::*;
use super::ModManager;
use crate::ini::IniFile;
use crate::schema::{self, Ctl, Rule, Vis};

/// Entry ids. Below `FILE`: entry `e` of the selected mod's INI. `(f + 1) * FILE + e`: entry `e`
/// of the page's mod `f`. Text boxes, key capture and option lists are all keyed by these.
pub(super) const FILE: usize = 1 << 16;

pub(super) fn split(id: usize) -> (Option<usize>, usize) {
    if id >= FILE {
        (Some(id / FILE - 1), id % FILE)
    } else {
        (None, id)
    }
}

// ---------------------------------------------------------------------------------------------
// What Conviction.Sync reports
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Role {
    #[default]
    Solo,
    Host,
    Guest,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct SyncStatus {
    /// Saved settings reach the running game at once.
    pub live: bool,
    pub role: Role,
    /// Shared settings are frozen: a co-op match is running.
    pub locked: bool,
    /// Server mods whose shared settings the host decides (we are its guest).
    pub host_settings: Vec<String>,
    /// Mods whose host values only apply after a restart.
    pub restart: Vec<String>,
    pub compatible: bool,
    pub compatibility: String,
    pub restore_restart: Vec<String>,
    /// Why Sync held back the gameplay traffic of the last co-op session (empty: it didn't). The game
    /// then reports a lost connection with no reason of its own.
    pub last_block: String,
}

impl SyncStatus {
    /// `scripts\.sync\Status.txt`, if the game that wrote it is one of `pids`.
    pub fn read(scripts: &Path, pids: &[u32]) -> Option<Self> {
        let text = std::fs::read_to_string(scripts.join(".sync").join("Status.txt")).ok()?;
        let mut s = SyncStatus::default();
        let mut pid = 0u32;
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            let list = || v.split(',').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect();
            match k.trim() {
                "Pid" => pid = v.parse().unwrap_or(0),
                "Live" => s.live = v == "1",
                "Role" => {
                    s.role = match v {
                        "host" => Role::Host,
                        "guest" => Role::Guest,
                        _ => Role::Solo,
                    }
                }
                "Locked" => s.locked = v == "1",
                "HostSettings" => s.host_settings = list(),
                "Restart" => s.restart = list(),
                "CompatReady" => s.compatible = v == "1",
                "Compatibility" => s.compatibility = v.chars().filter(|c| !c.is_control()).take(3000).collect(),
                "RestoreRestart" => s.restore_restart = list(),
                "LastBlock" => s.last_block = v.chars().filter(|c| !c.is_control()).take(3000).collect(),
                _ => {}
            }
        }
        (pid != 0 && pids.contains(&pid)).then_some(s)
    }
}

// ---------------------------------------------------------------------------------------------
// Which plugins reload
// ---------------------------------------------------------------------------------------------

/// Names exported by a 32- or 64-bit PE file (empty if it isn't one).
fn exports(b: &[u8]) -> Vec<&[u8]> {
    let u16_at = |o: usize| b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    let read = || -> Option<Vec<&[u8]>> {
        let pe = u32_at(0x3c)? as usize;
        if b.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let sections = u16_at(pe + 6)? as usize;
        let opt = pe + 24;
        let dirs = opt + if u16_at(opt)? == 0x20b { 112 } else { 96 };
        let table = u32_at(dirs)?;
        let first = opt + u16_at(pe + 20)? as usize;
        let at = |rva: u32| -> Option<usize> {
            (0..sections.min(96)).find_map(|i| {
                let s = first + i * 40;
                let (size, va, raw) = (u32_at(s + 8)?.max(u32_at(s + 16)?), u32_at(s + 12)?, u32_at(s + 20)?);
                (rva >= va && rva - va < size).then(|| (rva - va + raw) as usize)
            })
        };
        if table == 0 {
            return None;
        }
        let dir = at(table)?;
        let (count, names) = (u32_at(dir + 24)? as usize, at(u32_at(dir + 32)?)?);
        let mut out = Vec::new();
        for i in 0..count.min(4096) {
            let n = at(u32_at(names + i * 4)?)?;
            let len = b.get(n..)?.iter().position(|&c| c == 0)?;
            out.push(&b[n..n + len]);
        }
        Some(out)
    };
    read().unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------------------------

pub(super) fn supports_coop(scripts: &Path) -> bool {
    std::fs::read(scripts.join("Conviction.Sync.asi")).ok().is_some_and(|bytes| {
        exports(&bytes).iter().any(|name| *name == b"ConvictionSyncProtocol2")
    })
}

/// One mod on the page.
pub(super) struct LiveFile {
    pub m: usize,
    pub ini: IniFile,
    pub rows: Vec<(usize, Rule)>,
    /// The file's stamp in the listing it was read after.
    pub stamp: Stamp,
}

/// The page's rows of one INI: shown, main (not Advanced) settings that aren't `restart`. Files
/// without `;@` lines (third-party) have none: their mods don't reload.
pub(super) fn live_rows(stem: &str, ini: &IniFile) -> Vec<(usize, Rule)> {
    if !schema::annotated(ini) {
        return Vec::new();
    }
    schema::rows(stem, ini).into_iter().filter(|(_, r)| r.vis == Vis::Basic && !r.restart).collect()
}

#[derive(Default)]
pub(super) struct Live {
    pub open: bool,
    pub files: Vec<LiveFile>,
    /// Mods folded shut on the page, by stem.
    pub folded: HashSet<String>,
    pub status: Option<SyncStatus>,
    /// The host's values (`scripts\.sync\<Mod>.ini`) for the mods it decides, by lower-case stem.
    pub host: HashMap<String, IniFile>,
    /// Whether each plugin reloads, by its stamp (shared with the background reads).
    pub reload_cache: Reloads,
    /// Slider tracks as last laid out, by entry id.
    pub tracks: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
    /// The slider being dragged: entry id and the value shown meanwhile (saved on release).
    pub drag: Option<(usize, String)>,
}

pub(super) type Reloads = Arc<Mutex<HashMap<PathBuf, (Stamp, bool)>>>;

/// Does this plugin re-read its INI while the game runs (it exports `ConvictionReload`)? Read
/// again only when `stamp` (its modified time and size) changed.
pub(super) fn reload_check(cache: &Reloads, asi: &Path, stamp: Stamp) -> bool {
    if let Some((s, r)) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(asi) {
        if *s == stamp {
            return *r;
        }
    }
    let r = std::fs::read(asi).is_ok_and(|b| exports(&b).iter().any(|n| *n == b"ConvictionReload"));
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(asi.to_path_buf(), (stamp, r));
    r
}

impl Live {
    /// `reload_check` for one plugin, looked at now.
    pub fn reloads(&self, asi: &Path) -> bool {
        let stamp = std::fs::metadata(asi).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
        reload_check(&self.reload_cache, asi, stamp)
    }
}

/// A slider position as an INI value: whole numbers for a whole-number range (unless the value
/// already has decimals), otherwise as many decimals as the range's size needs.
fn slider_value(v: f64, lo: f64, hi: f64, like: &str) -> String {
    if lo.fract() == 0. && hi.fract() == 0. && !like.contains('.') {
        return format!("{}", v.round() as i64);
    }
    let span = hi - lo;
    let decimals = if span <= 2. { 2 } else if span <= 50. { 1 } else { 0 };
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        // Keep one decimal so the value still reads as a decimal number ("1.0", not "1").
        let t = s.trim_end_matches('0');
        if t.ends_with('.') { format!("{t}0") } else { t.to_string() }
    } else {
        s
    }
}

impl ModManager {
    // ---- the page's data

    pub(super) fn open_live(&mut self) {
        if !self.live.open || self.dl.open || self.saves_open || self.prof.open {
            self.new_page();
        }
        self.dl.open = false;
        self.saves_open = false;
        self.prof.open = false;
        // The page lists switched-on mods that re-read their INI while the game runs: the
        // background read (`disk`) keeps that list.
        self.live.open = true;
    }

    /// Rebuilds one page mod's rows after its file changed (entry indexes can move).
    pub(super) fn refresh_live_rows(&mut self, f: usize) {
        let Some(lf) = self.live.files.get_mut(f) else { return };
        lf.rows = live_rows(&self.mods[lf.m].name, &lf.ini);
    }

    /// New status from Conviction.Sync. Returns true if anything shown changed.
    pub(super) fn set_sync_status(&mut self, st: Option<SyncStatus>) -> bool {
        if st == self.live.status {
            return false;
        }
        self.live.host.clear();
        if let Some(s) = &st {
            for stem in &s.host_settings {
                if let Ok(f) = IniFile::load(&self.scripts.join(".sync").join(format!("{stem}.ini"))) {
                    self.live.host.insert(stem.to_ascii_lowercase(), f);
                }
            }
        }
        self.live.status = st;
        true
    }

    pub(super) fn file(&self, id: usize) -> Option<&IniFile> {
        match split(id).0 {
            None => self.ini.as_ref(),
            Some(f) => self.live.files.get(f).map(|l| &l.ini),
        }
    }

    pub(super) fn file_mut(&mut self, id: usize) -> Option<&mut IniFile> {
        match split(id).0 {
            None => self.ini.as_mut(),
            Some(f) => self.live.files.get_mut(f).map(|l| &mut l.ini),
        }
    }

    /// The mod (index into `mods`) an entry id belongs to.
    pub(super) fn mod_of(&self, id: usize) -> Option<usize> {
        match split(id).0 {
            None => self.selected,
            Some(f) => self.live.files.get(f).map(|l| l.m),
        }
    }

    pub(super) fn value_of(&self, id: usize) -> Option<String> {
        self.file(id)?.entries.get(split(id).1).map(|e| e.value.clone())
    }

    /// Why this setting can't be changed right now, if it can't: a server mod's shared setting
    /// during a co-op match, or one the co-op host decides.
    pub(super) fn lock_reason(&self, id: usize) -> Option<&'static str> {
        if self.operation_busy() { return Some(tr("Working...")); }
        if !self.running {
            return None;
        }
        let m = &self.mods[self.mod_of(id)?];
        let ini = self.file(id)?;
        self.lock_reason_for(m, ini, ini.entries.get(split(id).1)?)
    }

    pub(super) fn lock_reason_for(&self, m: &Mod, ini: &IniFile, e: &Entry) -> Option<&'static str> {
        self.live.status.as_ref().filter(|_| self.running)?;
        self.lock_flags(m, schema::solo(ini, e), schema::synced(ini, e))
    }

    /// `lock_reason_for` a setting that is `solo` / `synced`.
    pub(super) fn lock_flags(&self, m: &Mod, solo: bool, synced: bool) -> Option<&'static str> {
        let st = self.live.status.as_ref().filter(|_| self.running)?;
        if st.role != Role::Solo && solo {
            return Some(tr("Single player only: off in co-op."));
        }
        if !m.server || !synced {
            return None;
        }
        if st.locked {
            return Some(tr("Locked until the co-op match ends."));
        }
        if st.role == Role::Guest && st.host_settings.iter().any(|s| s.eq_ignore_ascii_case(&m.name)) {
            return Some(tr("Set by the co-op host."));
        }
        None
    }

    /// The host's value for a setting it decides (shown read-only while we are its guest).
    pub(super) fn host_value(&self, id: usize) -> Option<String> {
        let m = &self.mods[self.mod_of(id)?];
        let e = self.file(id)?.entries.get(split(id).1)?;
        self.live.host.get(&m.name.to_ascii_lowercase())?.get(&e.section, &e.key).map(str::to_string)
    }

    /// Does a saved value reach the running game at once?
    pub(super) fn applies_live(&self, id: usize) -> bool {
        if !self.running || !self.live.status.as_ref().is_some_and(|s| s.live) {
            return false;
        }
        match split(id) {
            // The page only lists live settings, but a mod switched on since the game started
            // isn't in it yet.
            (Some(f), _) => self.live.files.get(f).is_some_and(|lf| self.in_game(&self.mods[lf.m])),
            (None, e) => {
                self.sel_live
                    && self.ini.as_ref().and_then(|f| f.entries.get(e)).is_some_and(|en| {
                        !schema::rule(&self.stem(), self.ini.as_ref().unwrap(), en).restart
                    })
            }
        }
    }

    // ---- slider

    /// The rule of a slider's row (the selected mod's page or this page).
    pub(super) fn slider_rule(&self, id: usize) -> Option<Rule> {
        let rows = match split(id).0 {
            None => &self.rows,
            Some(f) => &self.live.files.get(f)?.rows,
        };
        rows.iter().find(|(i, _)| *i == split(id).1).map(|(_, r)| *r)
    }

    /// Moves slider `id` to window x position `x` (shown now, saved on release).
    pub(super) fn slide(&mut self, id: usize, x: Pixels, rule: &Rule) {
        let Some((lo, hi)) = rule.range else { return };
        let Some(b) = self.live.tracks.borrow().get(&id).copied() else { return };
        let w = f32::from(b.size.width).max(1.);
        let t = ((f32::from(x) - f32::from(b.origin.x)) / w).clamp(0., 1.) as f64;
        let t = if crate::i18n::rtl() { 1. - t } else { t }; // fills from the right
        let like = self.value_of(id).unwrap_or_default();
        self.live.drag = Some((id, slider_value(lo + t * (hi - lo), lo, hi, like.trim())));
    }

    /// The mouse button came up: saves the dragged value.
    pub(super) fn end_slide(&mut self) {
        if let Some((id, v)) = self.live.drag.take() {
            self.write_value(id, v);
        }
    }

    // ---- rendering

    /// The MOD MENU entry at the top of the mod list.
    pub(super) fn live_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.live.open && !self.dl.open && !self.saves_open && !self.prof.open;
        let el = div()
            .id("live-open")
            .relative()
            .h(px(TAB_H))
            .px(px(10.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .text_size(px(21.))
            .cursor_pointer()
            .child(self.row_bg("live-open", on))
            .on_mouse_down(MouseButton::Left, Self::press(cx, |this, _, _| this.open_live()))
            .child(div().relative().child(tr("MOD MENU")));
        let acts = super::nav::Acts {
            press: Some(Rc::new(|this: &mut Self, window: &mut gpui::Window, cx: &mut Context<Self>| {
                if !this.live.open {
                    this.new_page();
                    this.open_live();
                }
                this.side(1, window, cx);
            })),
            ..Default::default()
        };
        let el = self.nav_keys("live-open", el, cx, acts);
        self.hov("live-open", tr("Settings you can change while playing."), el, cx)
    }

    /// Lines at the top of the page, only when they change what you can do: saving doesn't
    /// reach the running game, or co-op locks.
    fn live_banner(&self) -> Vec<(String, u32)> {
        let mut out = Vec::new();
        if !self.running {
            return out;
        }
        let titles = |ids: &[String]| -> String {
            ids.iter()
                .map(|r| self.mods.iter().find(|m| m.name.eq_ignore_ascii_case(r)).map(|m| m.title.clone()).unwrap_or_else(|| r.to_uppercase()))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match &self.live.status {
            None => out.push((tr("CHANGES APPLY NEXT START: LIVE CHANGES NEED THE LIVE SETTINGS & CO-OP SYNC MOD").to_string(), ERROR)),
            Some(s) if !s.live => out.push((tr("LIVE SETTINGS ARE SWITCHED OFF: CHANGES APPLY NEXT START").to_string(), ERROR)),
            Some(s) => {
                if !s.restore_restart.is_empty() {
                    out.push((trf("RESTART THE GAME TO GET YOUR OWN SETTINGS BACK FOR {0}", &[&titles(&s.restore_restart)]), ERROR));
                }
                if s.role != Role::Solo && !s.compatible && !s.compatibility.is_empty() {
                    out.push((s.compatibility.clone(), ERROR));
                }
                if s.role == Role::Solo && !s.last_block.is_empty() {
                    out.push((trf("THE LAST CO-OP MATCH LOST ITS CONNECTION BECAUSE CO-OP SYNC HELD ITS TRAFFIC BACK: {0}", &[&s.last_block]), ERROR));
                }
                if s.locked {
                    out.push((tr("CO-OP MATCH: SHARED SETTINGS ARE LOCKED UNTIL IT ENDS").to_string(), RED_HOVER));
                } else if s.role == Role::Guest && !s.host_settings.is_empty() {
                    out.push((tr("CO-OP GUEST: THE HOST DECIDES THE SHARED SETTINGS").to_string(), RED_HOVER));
                }
                if !s.restart.is_empty() {
                    out.push((trf("RESTART THE GAME TO USE THE HOST'S SETTINGS FOR {0}", &[&titles(&s.restart)]), RED_HOVER));
                }
            }
        }
        out
    }

    /// A number field with a `range`: a slider plus the text box.
    pub(super) fn slider_field(&self, id: usize, rule: &Rule, value: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some((lo, hi)) = rule.range else { return self.value_field(id, rule, value, cx).into_any_element() };
        let dragging = self.live.drag.as_ref().filter(|d| d.0 == id).map(|d| d.1.clone());
        let shown = dragging.clone().unwrap_or_else(|| value.trim().to_string());
        let t = shown.parse::<f64>().map(|v| ((v - lo) / (hi - lo)).clamp(0., 1.)).unwrap_or(0.) as f32;
        let tracks = self.live.tracks.clone();
        let r = *rule;
        let track = div()
            .id(("slider", id))
            .flex_1()
            .min_w(px(60.))
            .h(px(32.))
            .relative()
            .cursor_pointer()
            .group(SharedString::from(format!("slider-g{id}")))
            // The game's slider: a light grey frame, a grey bar that fills red from the left.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(7.))
                    .h(px(18.))
                    .p(px(4.))
                    .bg(c(if dragging.is_some() { TEXT } else { BOX }))
                    .group_hover(SharedString::from(format!("slider-g{id}")), |s| s.bg(c(TEXT)))
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .flex()
                            .mirror()
                            .bg(c(BOX_IN))
                            .child(div().h_full().w(relative(t)).bg(c(BAR_ON)))
                            .child(canvas(move |b, _, _| { tracks.borrow_mut().insert(id, b); }, |_, _, _, _| {}).absolute().size_full()),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.tips.clear();
                    this.commit_edit();
                    this.open_choice = None;
                    this.slide(id, ev.position.x, &r);
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        let key = format!("s:{id}");
        let lit = self.kb_is(&key);
        let track = track.when(lit, |d| d.child(div().absolute().left_0().right_0().top(px(29.)).h(px(2.)).bg(c(LINE))));
        let now = shown.clone();
        let adjust: super::nav::Adjust = Rc::new(move |this: &mut Self, dir: i32, _: &mut gpui::Window, _: &mut Context<Self>| {
            let v = now.parse::<f64>().unwrap_or(lo).clamp(lo, hi);
            let whole = lo.fract() == 0. && hi.fract() == 0. && !now.contains('.');
            let step = if whole { ((hi - lo) / 20.).round().max(1.) } else { (hi - lo) / 20. };
            let to = (v + step * dir as f64).clamp(lo, hi);
            this.commit_edit();
            this.write_value(id, slider_value(to, lo, hi, &now));
        });
        let track = self.nav_keys(key, track, cx, super::nav::Acts { adjust: Some(adjust), ..Default::default() });
        let field = div().w(px(200.)).flex_shrink_0().flex().child(self.value_field(id, rule, &shown, cx));
        div().flex_1().min_w(px(0.)).flex().mirror().items_center().gap(px(14.)).child(track).child(field).into_any_element()
    }

    /// A setting that can't be changed now: its value (the host's, as a guest) and a lock.
    pub(super) fn locked_value(&self, id: usize, rule: &Rule, value: &str, why: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let text = match rule.ctl {
            Ctl::Switch => (if value.trim() == "1" { tr("ON") } else { tr("OFF") }).to_string(),
            Ctl::Key if !matches!(value.trim().to_ascii_lowercase().as_str(), "" | "0" | "none") => crate::keys::label(value.trim()),
            _ => {
                let (t, _) = schema::shown_value(rule, value);
                if rule.unit.is_empty() { t } else { format!("{t} {}", rule.unit) }
            }
        };
        let lock = div()
            .id(("lock", id))
            .px(px(8.))
            .h(px(26.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .border_1()
            .border_color(c(RED))
            .text_size(px(14.))
            .text_color(c(TEXT))
            .child(tr("LOCKED"));
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .mirror()
            .items_center()
            .gap(px(12.))
            .child(div().flex_1().min_w(px(0.)).truncate().text_size(px(18.)).text_color(c(MUTED)).child(text))
            .child(Self::tipped(SharedString::from(format!("lock-{id}")), why, lock, cx))
            .into_any_element()
    }

    /// One mod's card: its name (opens the mod) with a fold chevron, then its live settings.
    fn live_mod(&self, f: usize, first: bool, cx: &mut Context<Self>) -> gpui::Div {
        let lf = &self.live.files[f];
        let m = &self.mods[lf.m];
        let folded = self.live.folded.contains(&m.name);
        let base = (f + 1) * FILE;
        let stem = m.name.clone();
        let mi = lf.m;
        let fold_key: SharedString = format!("fold:{}", m.name).into();
        let fold = div()
            .id(("live-fold", f))
            .w(px(30.))
            .h(px(30.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_color(c(MUTED))
            .hover(|s| s.text_color(c(TEXT)))
            .child(self.chevron(&format!("fold:{}", m.name), !folded, -90., 0., if self.kb_is(&format!("live-fold:{f}")) { 20. } else { 16. }, MUTED));
        let fold = self.nav(format!("live-fold:{f}"), fold, cx, move |this, _, _| {
            if !this.live.folded.remove(&stem) {
                this.live.folded.insert(stem.clone());
            }
            this.kick(fold_key.clone());
        });
        let title = div()
            .id(("live-title", f))
            .flex()
            .mirror()
            .items_center()
            .gap(px(10.))
            .min_w_0()
            .cursor_pointer()
            .when(self.kb_is(&format!("live-title:{f}")), |d| d.text_color(c(LINE)))
            .hover(|s| s.text_color(c(LINE)))
            .child(div().truncate().child(m.title.clone()));
        let title = self.nav(format!("live-title:{f}"), title, cx, move |this, window, cx| {
            this.select(mi);
            this.focus_key(&format!("mod-{mi}"), window, cx);
        });
        let title = Self::tipped(SharedString::from(format!("live-title-{f}")), m.tip, title, cx);
        let card = div().flex().flex_col().flex_shrink_0().child(
            div()
                .flex()
                .mirror()
                .items_center()
                .gap(px(4.))
                .when(!first, |d| d.mt(px(14.)))
                .mb(px(6.))
                .pb(px(2.))
                .border_b_1()
                .border_color(c(LINE))
                .text_size(px(22.))
                .child(fold)
                .child(title)
                .when(m.server, |d| d.child(div().ml(px(8.)).child(Self::coop_tag(("live-coop", f), cx)))),
        );
        if folded {
            return card;
        }
        let mut rows = div().flex().flex_col();
        for (e, rule) in self.rows_shown(lf.m, &lf.ini, &lf.rows) {
            let id = base + e;
            let en = &lf.ini.entries[e];
            let key = SharedString::from(format!("liverow:{id}"));
            rows = rows.child(self.cull.block(&self.page_scroll, key, false, || {
                let row = div()
                    .id(("row", id))
                    .relative()
                    .flex()
                    .mirror()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(14.))
                    .px(px(10.))
                    .py(px(6.))
                    .mb(px(3.))
                    .child(self.row_wide(id))
                    .child(div().w(relative(0.42)).flex_shrink_0().text_size(px(19.)).child(schema::label(&rule, en)))
                    .child(div().flex_1().min_w(px(0.)).flex().mirror().child(self.value_control(id, &rule, &en.value, cx)));
                Self::tipped(SharedString::from(format!("row-{id}")), self.row_tip(id, &rule), row, cx).into_any_element()
            }));
            if let (Ctl::Choice(opts), true) = (rule.ctl, self.open_choice == Some(id)) {
                rows = rows.child(self.option_list(id, opts, &en.value, cx));
            }
        }
        card.child(self.fade_in(&format!("fold:{}", m.name), rows))
    }

    /// PLAY WITH A FRIEND, above the mods.
    fn live_top(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(self.coop_card(cx))
    }

    pub(super) fn render_live(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div().w_full().min_h_full().flex().flex_col().on_scroll_wheel(cx.listener(
            |this, ev: &ScrollWheelEvent, window, cx| {
                this.mouse_back();
                // Only a new glide or a tip going away needs a frame: a running glide draws itself.
                let draw = this.page_scroll.wheel(ev, window) | !this.tips.is_empty();
                this.tips.clear();
                cx.stop_propagation();
                if draw {
                    cx.notify();
                }
            },
        ));
        let outer = div()
            .id("live")
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.page_scroll.handle);
        let outer = if crate::i18n::rtl() { outer.pr(px(18.)) } else { outer.pl(px(18.)) };
        let top = self.live_top(cx);
        let banner = self.live_banner();
        let flush = top.is_none() && banner.is_empty();
        panel = panel.children(top);
        for (text, color) in &banner {
            panel = panel.child(
                div()
                    .flex()
                    .mirror()
                    .items_center()
                    .gap(px(8.))
                    .mb(px(6.))
                    .text_size(px(16.))
                    .text_color(c(*color))
                    .child(div().size(px(8.)).flex_shrink_0().rounded_full().bg(c(*color)))
                    .child(text.clone()),
            );
        }
        // Not before the first read is in: the list may just not be there yet.
        if self.live.files.is_empty() && self.disk_ready {
            panel = panel.child(div().text_size(px(18.)).text_color(c(MUTED)).child(tr("NO SWITCHED-ON MOD HAS SETTINGS THAT CHANGE WHILE YOU PLAY")));
        }
        let mut first = flush;
        // A mod list swapped in elsewhere can leave a file's mod index stale until the next read.
        for f in (0..self.live.files.len()).filter(|&f| self.live.files[f].m < self.mods.len() && self.mod_shown(self.live.files[f].m)) {
            let key = SharedString::from(format!("live:{}", self.mods[self.live.files[f].m].name));
            panel = panel.child(self.cull.block(&self.page_scroll, key, false, || self.live_mod(f, first, cx).into_any_element()));
            first = false;
        }
        outer.child(panel.child(div().h(px(24.)).flex_shrink_0()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_values_follow_the_range() {
        assert_eq!(slider_value(57.4, 10., 1000., "100"), "57");
        assert_eq!(slider_value(0.456, 0., 1., "0.4"), "0.46");
        assert_eq!(slider_value(1.0, 0., 4., "1.0"), "1.0");
        assert_eq!(slider_value(12.25, 0., 400., "0.35"), "12");
        assert_eq!(slider_value(3.33, 0., 10., "0.35"), "3.3");
    }

    #[test]
    fn ids_split() {
        assert_eq!(split(5), (None, 5));
        assert_eq!(split(FILE + 7), (Some(0), 7));
        assert_eq!(split(3 * FILE + 2), (Some(2), 2));
    }

    #[test]
    fn status_needs_a_running_pid() {
        let dir = std::env::temp_dir().join(format!("sccmm-status-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".sync")).unwrap();
        std::fs::write(
            dir.join(".sync").join("Status.txt"),
            "; x\r\nPid=42\r\nLive=1\r\nSync=1\r\nRole=guest\r\nMatch=1\r\nLocked=1\r\nHostSettings=ConvictionWhistle,ConvictionTaser\r\nRestart=\r\nCompatReady=0\r\nCompatibility=Missing mod: Example\r\nRestoreRestart=Example\r\nBlocked=0\r\nLastBlock=No co-op sync reply.\r\nFutureField=ignored\r\n",
        )
        .unwrap();
        assert!(SyncStatus::read(&dir, &[7]).is_none());
        let s = SyncStatus::read(&dir, &[42]).unwrap();
        assert!(s.live && s.locked && s.role == Role::Guest);
        assert_eq!(s.host_settings, vec!["ConvictionWhistle", "ConvictionTaser"]);
        assert!(s.restart.is_empty());
        assert!(!s.compatible);
        assert_eq!(s.compatibility, "Missing mod: Example");
        assert_eq!(s.restore_restart, vec!["Example"]);
        assert_eq!(s.last_block, "No co-op sync reply.");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn finds_the_reload_export() {
        // Our own test binary is a PE file without that export.
        let me = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        assert!(!exports(&me).iter().any(|n| *n == b"ConvictionReload"));
        assert!(exports(b"MZ not a pe").is_empty());
    }
}
