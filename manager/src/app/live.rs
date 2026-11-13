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
use std::time::SystemTime;

use gpui::{canvas, div, prelude::*, px, relative, AnyElement, Bounds, Context, MouseButton, MouseDownEvent, Pixels, ScrollWheelEvent, SharedString};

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

/// One mod on the page.
pub(super) struct LiveFile {
    pub m: usize,
    pub ini: IniFile,
    /// Its own on/off switch (`master`), shown in the mod's header.
    pub master: Option<(usize, Rule)>,
    pub rows: Vec<(usize, Rule)>,
}

/// The page's rows of one INI: shown, main (not Advanced) settings that aren't `restart`. Files
/// without `;@` lines (third-party) have none: their mods don't reload.
fn live_rows(stem: &str, ini: &IniFile) -> (Option<(usize, Rule)>, Vec<(usize, Rule)>) {
    let (mut master, mut rows) = (None, Vec::new());
    if !schema::annotated(ini) {
        return (master, rows);
    }
    for (i, e) in ini.entries.iter().enumerate() {
        let r = schema::rule(stem, ini, e);
        match r.vis {
            _ if r.restart => {}
            Vis::HiddenIfOn if r.ctl == Ctl::Switch => master = master.or(Some((i, r))),
            Vis::Basic => rows.push((i, r)),
            _ => {}
        }
    }
    (master, rows)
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
    reloads: HashMap<PathBuf, (Option<SystemTime>, bool)>,
    /// Slider tracks as last laid out, by entry id.
    pub tracks: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
    /// The slider being dragged: entry id and the value shown meanwhile (saved on release).
    pub drag: Option<(usize, String)>,
}

impl Live {
    /// Does this plugin re-read its INI while the game runs (it exports `ConvictionReload`)?
    pub fn reloads(&mut self, asi: &Path) -> bool {
        let stamp = std::fs::metadata(asi).and_then(|m| m.modified()).ok();
        if let Some((s, r)) = self.reloads.get(asi) {
            if *s == stamp {
                return *r;
            }
        }
        let r = std::fs::read(asi).is_ok_and(|b| exports(&b).iter().any(|n| *n == b"ConvictionReload"));
        self.reloads.insert(asi.to_path_buf(), (stamp, r));
        r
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
        self.commit_edit();
        self.dl.open = false;
        self.live.open = true;
        self.open_choice = None;
        self.capture = None;
        self.menu = None;
        self.page_scroll.reset();
        self.refresh_live();
    }

    pub(super) fn refresh_live(&mut self) {
        let mut files = Vec::new();
        for (mi, m) in self.mods.iter().enumerate() {
            let Some(path) = m.ini.as_ref().filter(|_| m.enabled) else { continue };
            if !self.live.reloads(&m.asi_path()) {
                continue;
            }
            let Ok(ini) = IniFile::load(path) else { continue };
            let (master, rows) = live_rows(&m.name, &ini);
            if master.is_some() || !rows.is_empty() {
                files.push(LiveFile { m: mi, ini, master, rows });
            }
        }
        self.live.files = files;
    }

    /// Picks up edits made elsewhere (another program, or the mod's own page).
    pub(super) fn live_reload_if_changed(&mut self) -> bool {
        if self.edit.is_some() || self.live.drag.is_some() || !self.live.files.iter().any(|f| f.ini.changed_on_disk()) {
            return false;
        }
        self.refresh_live();
        true
    }

    /// Rebuilds one page mod's rows after its file changed (entry indexes can move).
    pub(super) fn refresh_live_rows(&mut self, f: usize) {
        let Some(lf) = self.live.files.get_mut(f) else { return };
        let (master, rows) = live_rows(&self.mods[lf.m].name, &lf.ini);
        lf.master = master;
        lf.rows = rows;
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
        if !self.running {
            return None;
        }
        let st = self.live.status.as_ref()?;
        let m = &self.mods[self.mod_of(id)?];
        let ini = self.file(id)?;
        let e = ini.entries.get(split(id).1)?;
        if st.role != Role::Solo && schema::solo(ini, e) {
            return Some("Only works outside co-op, so it's switched off in this co-op session.");
        }
        if !m.server || !schema::synced(ini, e) {
            return None;
        }
        if st.locked {
            return Some("Locked until the co-op match ends: both players must keep the same value.");
        }
        if st.role == Role::Guest && st.host_settings.iter().any(|s| s.eq_ignore_ascii_case(&m.name)) {
            return Some("The co-op host decides this one. Shown is the host's value.");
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
            (Some(_), _) => true, // the page only lists live settings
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
        let on = self.live.open;
        let live_now = self.running && self.live.status.as_ref().is_some_and(|s| s.live);
        let el = div()
            .id("live-open")
            .relative()
            .h(px(TAB_H))
            .px(px(8.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .text_size(px(21.))
            .cursor_pointer()
            .bg(c(ROW))
            .when(!on, |d| d.hover(|s| s.bg(c(ROW_HOVER))))
            .when_some(self.tab_img.as_ref().filter(|_| on), |d, (_, image)| {
                d.child(gpui::img(image.clone()).absolute().top_0().left_0().w(px(TAB_W)).h(px(TAB_H)).object_fit(gpui::ObjectFit::Fill))
            })
            .on_mouse_down(MouseButton::Left, Self::press(cx, |this, _, _| this.open_live()))
            .child("MOD MENU")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(14.))
                    .text_color(c(if live_now { GREEN } else { DIM }))
                    .when(live_now, |d| d.child("LIVE"))
                    .child(div().size(px(8.)).rounded_full().bg(c(if live_now { GREEN } else { DIM }))),
            );
        Self::tipped("live-open", "Every setting you can change while playing, from all your mods, on one page.", el, cx)
    }

    /// The line under the page title: does saving reach the game now, and what's locked.
    fn live_banner(&self) -> Vec<(String, u32)> {
        let mut out = Vec::new();
        if !self.running {
            out.push(("GAME NOT RUNNING: CHANGES APPLY WHEN IT STARTS".to_string(), MUTED));
            return out;
        }
        match &self.live.status {
            None => out.push(("CHANGES APPLY NEXT START: LIVE CHANGES NEED THE LIVE SETTINGS & CO-OP SYNC MOD".to_string(), ERROR)),
            Some(s) if !s.live => out.push(("LIVE SETTINGS ARE SWITCHED OFF: CHANGES APPLY NEXT START".to_string(), ERROR)),
            Some(s) => {
                if s.locked {
                    out.push(("CO-OP MATCH: SHARED SETTINGS ARE LOCKED UNTIL IT ENDS".to_string(), RED_HOVER));
                } else if s.role == Role::Guest && !s.host_settings.is_empty() {
                    out.push(("CO-OP GUEST: THE HOST DECIDES THE SHARED SETTINGS".to_string(), RED_HOVER));
                } else {
                    out.push(("LIVE: CHANGES APPLY AT ONCE".to_string(), GREEN));
                }
                if !s.restart.is_empty() {
                    let names: Vec<String> = s
                        .restart
                        .iter()
                        .map(|r| self.mods.iter().find(|m| m.name.eq_ignore_ascii_case(r)).map(|m| m.title.clone()).unwrap_or_else(|| r.to_uppercase()))
                        .collect();
                    out.push((format!("RESTART THE GAME TO USE THE HOST'S SETTINGS FOR {}", names.join(", ")), RED_HOVER));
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
            .child(canvas(move |b, _, _| { tracks.borrow_mut().insert(id, b); }, |_, _, _, _| {}).absolute().size_full())
            .child(div().absolute().left_0().right_0().top(px(15.)).h(px(2.)).bg(c(FIELD_BORDER)))
            .child(div().absolute().left_0().top(px(15.)).h(px(2.)).w(relative(t)).bg(c(RED)))
            .child(
                div()
                    .absolute()
                    .left(relative(t))
                    .top(px(7.))
                    .w(px(0.))
                    .h(px(18.))
                    .child(div().absolute().left(px(-5.)).top_0().w(px(10.)).h(px(18.)).bg(c(if dragging.is_some() { RED_HOVER } else { TEXT }))),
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
        let field = div().w(px(200.)).flex_shrink_0().flex().child(self.value_field(id, rule, &shown, cx));
        div().flex_1().min_w(px(0.)).flex().items_center().gap(px(14.)).child(track).child(field).into_any_element()
    }

    /// A setting that can't be changed now: its value (the host's, as a guest) and a lock.
    pub(super) fn locked_value(&self, id: usize, rule: &Rule, value: &str, why: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let text = match rule.ctl {
            Ctl::Switch => (if value.trim() == "1" { "ON" } else { "OFF" }).to_string(),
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
            .child("LOCKED");
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(div().flex_1().min_w(px(0.)).truncate().text_size(px(18.)).text_color(c(MUTED)).child(text))
            .child(Self::tipped(SharedString::from(format!("lock-{id}")), why, lock, cx))
            .into_any_element()
    }

    fn live_mod(&self, f: usize, cx: &mut Context<Self>) -> gpui::Div {
        let lf = &self.live.files[f];
        let m = &self.mods[lf.m];
        let folded = self.live.folded.contains(&m.name);
        let base = (f + 1) * FILE;
        let stem = m.name.clone();
        let mi = lf.m;
        let off = lf.master.as_ref().is_some_and(|(e, _)| lf.ini.entries[*e].value.trim() != "1");
        let title = div()
            .id(("live-title", f))
            .flex()
            .items_center()
            .gap(px(10.))
            .min_w_0()
            .cursor_pointer()
            .text_color(c(if off { MUTED } else { TEXT }))
            .hover(|s| s.text_color(c(LINE)))
            .on_mouse_down(
                MouseButton::Left,
                Self::press(cx, move |this, _, _| {
                    if !this.live.folded.remove(&stem) {
                        this.live.folded.insert(stem.clone());
                    }
                }),
            )
            .child(div().w(px(14.)).flex_shrink_0().text_color(c(MUTED)).child(if folded { "+" } else { "-" }))
            .child(div().truncate().child(m.title.clone()))
            .when(m.server, |d| d.child(Self::server_icon(px(18.), MUTED)));
        let all = div()
            .id(("live-all", f))
            .px(px(10.))
            .h(px(28.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .text_size(px(14.))
            .text_color(c(MUTED))
            .cursor_pointer()
            .hover(|s| s.text_color(c(TEXT)).bg(c(ROW_HOVER)))
            .on_mouse_down(MouseButton::Left, Self::press(cx, move |this, _, _| this.select(mi)))
            .child("ALL SETTINGS");
        let mut right = div().flex().items_center().gap(px(8.)).flex_shrink_0();
        right = right.child(Self::tipped(SharedString::from(format!("live-all-{f}")), "This mod's page, with every setting.", all, cx));
        if let Some((e, rule)) = lf.master {
            right = right.child(self.value_control(base + e, &rule, &lf.ini.entries[e].value, cx));
        }
        let mut card = div().flex().flex_col().flex_shrink_0().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .mt(px(16.))
                .mb(px(6.))
                .pb(px(4.))
                .border_b_1()
                .border_color(c(if off { FIELD_BORDER } else { LINE }))
                .text_size(px(22.))
                .child(Self::tipped(SharedString::from(format!("live-title-{f}")), m.tip, title, cx))
                .child(right),
        );
        if folded {
            return card;
        }
        for &(e, rule) in &lf.rows {
            let id = base + e;
            let en = &lf.ini.entries[e];
            let row = div()
                .id(("row", id))
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(14.))
                .px(px(10.))
                .py(px(6.))
                .mb(px(3.))
                .bg(c(ROW))
                .when(off, |d| d.opacity(0.55))
                .child(div().w(relative(0.42)).flex_shrink_0().text_size(px(19.)).child(schema::label(&rule, en)))
                .child(div().flex_1().min_w(px(0.)).flex().child(self.value_control(id, &rule, &en.value, cx)));
            card = card.child(Self::tipped(SharedString::from(format!("row-{id}")), rule.tip, row, cx));
            if let (Ctl::Choice(opts), true) = (rule.ctl, self.open_choice == Some(id)) {
                card = card.child(self.option_list(id, opts, &en.value, cx));
            }
        }
        card
    }

    pub(super) fn render_live(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div().w_full().min_h_full().flex().flex_col().on_scroll_wheel(cx.listener(
            |this, ev: &ScrollWheelEvent, window, cx| {
                this.page_scroll.wheel(ev, window);
                this.tips.clear();
                cx.stop_propagation();
                cx.notify();
            },
        ));
        let outer = div()
            .id("live")
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.page_scroll.handle)
            .pl(px(18.));
        panel = panel.child(self.coop_card(cx));
        panel = panel.child(div().h(px(36.)).flex().items_center().text_size(px(38.)).child("LIVE SETTINGS"));
        for (text, color) in self.live_banner() {
            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .mt(px(6.))
                    .text_size(px(16.))
                    .text_color(c(color))
                    .child(div().size(px(8.)).flex_shrink_0().rounded_full().bg(c(color)))
                    .child(text),
            );
        }
        if self.live.files.is_empty() {
            panel = panel.child(
                div()
                    .mt(px(24.))
                    .text_size(px(18.))
                    .text_color(c(MUTED))
                    .child("NONE OF YOUR SWITCHED-ON MODS HAS SETTINGS THAT CHANGE WHILE YOU PLAY."),
            );
        }
        for f in 0..self.live.files.len() {
            panel = panel.child(self.live_mod(f, cx));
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
            "; x\r\nPid=42\r\nLive=1\r\nSync=1\r\nRole=guest\r\nMatch=1\r\nLocked=1\r\nHostSettings=ConvictionWhistle,ConvictionTaser\r\nRestart=\r\n",
        )
        .unwrap();
        assert!(SyncStatus::read(&dir, &[7]).is_none());
        let s = SyncStatus::read(&dir, &[42]).unwrap();
        assert!(s.live && s.locked && s.role == Role::Guest);
        assert_eq!(s.host_settings, vec!["ConvictionWhistle", "ConvictionTaser"]);
        assert!(s.restart.is_empty());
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
