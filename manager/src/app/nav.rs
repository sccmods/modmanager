//! Keyboard use and search. Tab / Shift+Tab and Down / Up walk every control in screen order,
//! Enter presses it (Space too; on a mod row Space switches the mod), Left / Right adjust sliders
//! and radios or jump between the list and the page, Escape backs out. The search box at the top
//! of the list takes /, Ctrl+F, Ctrl+K or Ctrl+L from anywhere and filters mods and settings.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{canvas, div, prelude::*, px, svg, App, Bounds, Context, Div, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, SharedString, Stateful, Window};

use super::view::{c, FIELD, FIELD_BORDER, LINE, MUTED, RED, TAB_H};
use super::ModManager;
use crate::i18n::tr;
use crate::ini::IniFile;
use crate::schema::{self, Rule};
use crate::text::TextEdit;

pub(super) type Act = Rc<dyn Fn(&mut ModManager, &mut Window, &mut Context<ModManager>)>;
pub(super) type Adjust = Rc<dyn Fn(&mut ModManager, i32, &mut Window, &mut Context<ModManager>)>;

/// What the keys do on one control.
#[derive(Clone, Default)]
pub(super) struct Acts {
    /// Enter (and Space unless `space` is set).
    pub press: Option<Act>,
    pub space: Option<Act>,
    /// Left / Right: -1 / +1.
    pub adjust: Option<Adjust>,
    /// Delete / Backspace.
    pub clear: Option<Act>,
    /// A text box (entry id): typing a character starts editing it.
    pub typed: Option<usize>,
}

#[derive(Default)]
pub(super) struct Nav {
    handles: RefCell<Vec<(SharedString, FocusHandle)>>,
    acts: RefCell<HashMap<SharedString, Acts>>,
    /// Controls drawn this frame (focus on one that is gone goes back to the window).
    drawn: RefCell<HashSet<SharedString>>,
    /// The keyboard moved the focus last: only then is it highlighted.
    pub keyboard: bool,
    /// The focused control while `keyboard` (worked out at the start of each frame).
    pub kb: Option<SharedString>,
    /// Scroll the focused control into view once its place is known.
    scroll: bool,
    bounds: Rc<RefCell<Option<(SharedString, Bounds<Pixels>)>>>,
    /// The `hov` row under the pointer when the last frame was painted.
    pub under: Rc<RefCell<Option<SharedString>>>,
    /// Frames left to take row hover from `under` (a scroll is moving rows under the pointer).
    pub rescan: u8,
}

/// Windows "Show animations in Windows" is off: no UI animations.
static STILL: AtomicBool = AtomicBool::new(false);

pub(super) fn still() -> bool {
    STILL.load(Ordering::Relaxed)
}

/// Re-reads the Windows animation setting (startup and whenever the window comes to the front).
pub(super) fn read_motion_setting() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
    let mut on: i32 = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the pointer.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as *mut _, 0) } != 0;
    STILL.store(ok && on == 0, Ordering::Relaxed);
}

#[derive(Default)]
pub(super) struct Search {
    pub t: TextEdit,
    /// Typing in the box.
    pub on: bool,
    /// The query's words, lowercase.
    pub words: Vec<String>,
    /// Mod name -> what can be found about it (lowercase): read when a search starts.
    index: HashMap<String, String>,
}

impl Search {
    /// Every word of the query is in `text`.
    pub fn hit(&self, text: &str) -> bool {
        let t = text.to_lowercase();
        self.words.iter().all(|w| t.contains(w.as_str()))
    }
}

/// A setting's searchable text.
fn row_text(stem: &str, ini: &IniFile, i: usize, r: &Rule) -> String {
    let e = &ini.entries[i];
    format!("{} {} {} {}", schema::label(r, e), r.tip, e.key, schema::section_title(stem, ini, &e.section))
}

/// Keys of the controls inside settings row `id`: <kind>:<id>[:...].
const ROW_KINDS: &[&str] = &["v", "k", "c", "o", "t", "s"];

impl ModManager {
    // ---- wiring controls

    fn handle(&self, key: &SharedString, cx: &App) -> FocusHandle {
        let mut hs = self.nav.handles.borrow_mut();
        if let Some((_, h)) = hs.iter().find(|(k, _)| k == key) {
            return h.clone();
        }
        let h = cx.focus_handle().tab_stop(true);
        hs.push((key.clone(), h.clone()));
        h
    }

    fn key_of(&self, h: &FocusHandle) -> Option<SharedString> {
        self.nav.handles.borrow().iter().find(|(_, x)| x == h).map(|(k, _)| k.clone())
    }

    pub(super) fn focused_key(&self, window: &Window, cx: &App) -> Option<SharedString> {
        window.focused(cx).and_then(|h| self.key_of(&h))
    }

    /// The keyboard is on `key`.
    pub(super) fn kb_is(&self, key: &str) -> bool {
        self.nav.kb.as_ref().is_some_and(|k| k.as_ref() == key)
    }

    /// The keyboard is on a control of settings row `id`.
    pub(super) fn kb_row(&self, id: usize) -> bool {
        let Some(k) = self.nav.kb.as_ref().map(|k| k.as_ref()) else { return false };
        let mut parts = k.split(':');
        let (Some(kind), Some(n)) = (parts.next(), parts.next()) else { return false };
        ROW_KINDS.contains(&kind) && n.parse() == Ok(id)
    }

    /// A control that Enter / Space / a click presses.
    pub(super) fn nav(
        &self,
        key: impl Into<SharedString>,
        el: Stateful<Div>,
        cx: &mut Context<Self>,
        press: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let press: Act = Rc::new(press);
        let p = press.clone();
        let el = el.on_mouse_down(MouseButton::Left, Self::press(cx, move |this, window, cx| p(this, window, cx)));
        self.nav_keys(key, el, cx, Acts { press: Some(press), ..Default::default() })
    }

    /// Makes `el` focusable with these keys (its mouse handling stays as it is).
    pub(super) fn nav_keys(&self, key: impl Into<SharedString>, el: Stateful<Div>, cx: &mut Context<Self>, acts: Acts) -> Stateful<Div> {
        let key = key.into();
        let h = self.handle(&key, cx);
        self.nav.drawn.borrow_mut().insert(key.clone());
        self.nav.acts.borrow_mut().insert(key.clone(), acts);
        let fh = h.clone();
        // Capture phase: runs before any inner control's press handler stops the click.
        let el = el.relative().track_focus(&h).capture_any_mouse_down(cx.listener(move |this, ev: &MouseDownEvent, window, _| {
            if ev.button == MouseButton::Left {
                this.nav.keyboard = false;
                this.search.on = false;
                window.focus(&fh);
            }
        }));
        if !self.kb_is(&key) {
            return el;
        }
        let out = self.nav.bounds.clone();
        el.child(canvas(move |b, _, _| *out.borrow_mut() = Some((key.clone(), b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
    }

    // ---- each frame

    /// Start of a frame: forgets the last frame's controls, drops focus that has nothing to show
    /// it, and scrolls the keyboard's control into view.
    pub(super) fn nav_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let under = self.nav.under.borrow_mut().take();
        if self.nav.rescan > 0 {
            self.nav.rescan -= 1;
            if !self.nav.keyboard && under != self.hovered {
                match under {
                    Some(k) => self.hover_row(k, true),
                    None => {
                        if let Some(h) = self.hovered.clone() {
                            self.hover_row(h, false);
                        }
                    }
                }
            }
            // While a list glides the pacer asks for frames (on its own cadence).
            if self.nav.rescan > 0 && !self.gliding() {
                window.request_animation_frame();
            }
        }
        let last = std::mem::take(self.nav.drawn.get_mut());
        self.nav.acts.get_mut().clear();
        let mut key = self.focused_key(window, cx);
        if key.as_ref().is_some_and(|k| !last.contains(k)) {
            window.focus(&self.focus);
            key = None;
        }
        self.nav.kb = if self.nav.keyboard { key } else { None };
        if !self.nav.scroll {
            return;
        }
        let Some(k) = self.nav.kb.clone() else {
            self.nav.scroll = false;
            return;
        };
        let b = self.nav.bounds.borrow().clone();
        match b {
            Some((bk, b)) if bk == k => {
                self.nav.scroll = false;
                for s in [&mut self.list_scroll, &mut self.page_scroll, &mut self.dl.list_scroll, &mut self.dl.page_scroll] {
                    if s.show(b) {
                        window.request_animation_frame();
                    }
                }
            }
            // Drawn next frame.
            _ => window.request_animation_frame(),
        }
    }

    /// The mouse is in use again: no keyboard highlight, and hover goes back to what is under the
    /// pointer (`hovered` still points at the keyboard's row).
    pub(super) fn mouse_back(&mut self) {
        if self.nav.keyboard {
            self.nav.keyboard = false;
            self.nav.rescan = self.nav.rescan.max(2);
        }
    }

    // ---- keys

    fn acts_of(&self, key: &SharedString) -> Acts {
        self.nav.acts.borrow().get(key).cloned().unwrap_or_default()
    }

    /// Focus a control introduced by the current action, before its first frame.
    pub(super) fn focus_new_control(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.drawn.borrow_mut().insert(key.to_string().into());
        self.focus_key(key, window, cx);
    }

    /// Moves the keyboard focus to `key` if it is on screen.
    pub(super) fn focus_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let key = SharedString::from(key.to_string());
        if !self.nav.drawn.borrow().contains(&key) {
            return false;
        }
        let h = self.handle(&key, cx);
        window.focus(&h);
        self.landed(window, cx);
        true
    }

    /// After a keyboard move: highlight it like a hover, open what it stands for.
    fn landed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.keyboard = true;
        self.nav.scroll = true;
        self.tips.clear();
        let Some(k) = self.focused_key(window, cx) else { return };
        self.hover_row(k.clone(), true);
        if let Some(i) = k.strip_prefix("mod-").and_then(|n| n.parse().ok()) {
            self.select(i);
        } else if k == "live-open" && !self.live.open {
            self.new_page();
            self.open_live();
        } else if let Some(i) = k.strip_prefix("dl-").and_then(|n| n.parse::<usize>().ok()) {
            self.pick_item(i);
        }
    }

    pub(super) fn step(&mut self, fwd: bool, window: &mut Window, cx: &mut Context<Self>) {
        if fwd {
            window.focus_next();
        } else {
            window.focus_prev();
        }
        self.landed(window, cx);
    }

    /// The list entry for the page that is open.
    pub(super) fn list_key(&self) -> Option<String> {
        Some(if self.prof.open {
            "prof-open".into()
        } else if self.saves_open {
            "saves-open".into()
        } else if self.dl.open {
            "downloads-open".into()
        } else if self.live.open {
            "live-open".into()
        } else {
            format!("mod-{}", self.selected?)
        })
    }

    fn in_list(k: &str) -> bool {
        matches!(k, "search" | "prof-open" | "live-open" | "downloads-open" | "saves-open") || k.starts_with("mod-")
    }

    fn is_picker_row(k: &str) -> bool {
        k.strip_prefix("dl-").is_some_and(|n| n.parse::<usize>().is_ok())
    }

    /// Left / Right that no control used: between the list and the page (and, in downloads,
    /// between its list and the selected item).
    pub(super) fn side(&mut self, dir: i32, window: &mut Window, cx: &mut Context<Self>) {
        let k = self.focused_key(window, cx).unwrap_or_default();
        let picker = Self::is_picker_row(&k) || k == "dl-refresh" || k == "dl-update-all";
        if dir > 0 {
            let into = if Self::in_list(&k) { "#page" } else if picker { "#detail" } else { return };
            let h = self.handle(&into.into(), cx);
            if !self.nav.drawn.borrow().contains(into) {
                return;
            }
            window.focus(&h);
            window.focus_next();
            self.landed(window, cx);
        } else if picker {
            self.focus_key("downloads-open", window, cx);
        } else if self.dl.open && self.handle(&"#detail".into(), cx).contains_focused(window, cx) {
            self.focus_key(&format!("dl-{}", self.dl.selected), window, cx);
        } else if !Self::in_list(&k) {
            if let Some(b) = self.list_key() {
                self.focus_key(&b, window, cx);
            }
        }
    }

    /// A container the keyboard can jump into (Right from the list): focusable, not a stop.
    pub(super) fn nav_area(&self, key: &'static str, el: Stateful<Div>, cx: &App) -> Stateful<Div> {
        let key = SharedString::from(key);
        let h = {
            let mut hs = self.nav.handles.borrow_mut();
            match hs.iter().find(|(k, _)| *k == key) {
                Some((_, h)) => h.clone(),
                None => {
                    let h = cx.focus_handle();
                    hs.push((key.clone(), h.clone()));
                    h
                }
            }
        };
        self.nav.drawn.borrow_mut().insert(key);
        el.track_focus(&h)
    }

    /// Keys while nothing is being typed. True if the key was used.
    pub(super) fn nav_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let ks = &ev.keystroke;
        let m = &ks.modifiers;
        if m.control || m.alt || m.platform {
            return false;
        }
        let key = self.focused_key(window, cx);
        let acts = key.as_ref().map(|k| self.acts_of(k)).unwrap_or_default();
        let run = |a: &Option<Act>, this: &mut Self, window: &mut Window, cx: &mut Context<Self>| match a {
            Some(f) => {
                this.nav.keyboard = true;
                f(this, window, cx);
                true
            }
            None => false,
        };
        match ks.key.as_str() {
            "tab" => self.step(!m.shift, window, cx),
            "down" => self.step(true, window, cx),
            "up" => self.step(false, window, cx),
            "left" | "right" => {
                // Right-to-left: the layout is mirrored, so are the arrows.
                let dir = if (ks.key == "left") != crate::i18n::rtl() { -1 } else { 1 };
                match &acts.adjust {
                    Some(f) => {
                        self.nav.keyboard = true;
                        f(self, dir, window, cx);
                    }
                    None => self.side(dir, window, cx),
                }
            }
            "enter" => return run(&acts.press, self, window, cx),
            "space" => return run(if acts.space.is_some() { &acts.space } else { &acts.press }, self, window, cx),
            "delete" | "backspace" => return run(&acts.clear, self, window, cx),
            // The caller's notify draws the first frame; the glide asks for the rest. (No
            // request_animation_frame here: it panics outside a draw.)
            "pageup" | "pagedown" => {
                let s = if self.dl.open { &mut self.dl.page_scroll } else { &mut self.page_scroll };
                s.page(ks.key == "pagedown");
            }
            "escape" => {
                if !self.search.t.text().is_empty() {
                    self.clear_search();
                } else if key.as_deref().is_some_and(|k| !Self::in_list(k)) {
                    if let Some(b) = self.list_key() {
                        self.focus_key(&b, window, cx);
                    }
                } else {
                    return false;
                }
            }
            "/" => self.open_search(window, cx),
            _ => {
                // Typing on a text box starts editing it with that character.
                let (Some(idx), Some(ch)) = (acts.typed, ks.key_char.clone()) else { return false };
                if ch.chars().any(char::is_control) {
                    return false;
                }
                self.begin_edit(idx, window, cx);
                if let Some(e) = self.edit.as_mut() {
                    e.t.select_all();
                    e.t.insert(&ch);
                }
            }
        }
        true
    }

    // ---- search

    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_edit();
        self.capture = None;
        self.open_choice = None;
        self.menu = None;
        self.search.on = true;
        self.search.t.select_all();
        self.build_index();
        self.nav.keyboard = false;
        let h = self.handle(&"search".into(), cx);
        window.focus(&h);
    }

    /// Reads every mod's settings for the search (only when a search starts).
    fn build_index(&mut self) {
        let mut index = HashMap::new();
        for m in &self.mods {
            let mut text = format!("{} {} {}", m.title, m.name, m.tip);
            if let Some(ini) = m.ini.as_ref().and_then(|p| IniFile::load(p).ok()) {
                for (i, r) in schema::rows(&m.name, &ini) {
                    text.push(' ');
                    text.push_str(&row_text(&m.name, &ini, i, &r));
                }
            }
            index.insert(m.name.clone(), text.to_lowercase());
        }
        self.search.index = index;
    }

    /// The query changed.
    pub(super) fn search_changed(&mut self) {
        let words: Vec<String> = self.search.t.text().to_lowercase().split_whitespace().map(str::to_string).collect();
        if words != self.search.words {
            self.search.words = words;
            self.list_scroll.reset();
            self.page_scroll.reset();
        }
    }

    pub(super) fn clear_search(&mut self) {
        self.search.t = TextEdit::default();
        self.search.on = false;
        self.search_changed();
    }

    /// Enter / Down in the box: on to the first mod found.
    pub(super) fn search_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.on = false;
        if let Some(i) = (0..self.mods.len()).find(|&i| self.mod_shown(i)) {
            self.focus_key(&format!("mod-{i}"), window, cx);
        }
    }

    pub(super) fn searching(&self) -> bool {
        !self.search.words.is_empty()
    }

    /// Mod `i` is in the list (always, without a search).
    pub(super) fn mod_shown(&self, i: usize) -> bool {
        if !self.searching() {
            return true;
        }
        let m = &self.mods[i];
        match self.search.index.get(&m.name) {
            Some(t) => self.search.words.iter().all(|w| t.contains(w.as_str())),
            None => self.search.hit(&format!("{} {} {}", m.title, m.name, m.tip)),
        }
    }

    /// The rows of mod `mi` (from `ini`) to show: all without a search, when the mod itself
    /// matches, or when no single row does; else the rows that match.
    pub(super) fn rows_shown(&self, mi: usize, ini: &IniFile, rows: &[(usize, Rule)]) -> Vec<(usize, Rule)> {
        if !self.searching() {
            return rows.to_vec();
        }
        let m = &self.mods[mi];
        if self.search.hit(&format!("{} {} {}", m.title, m.name, m.tip)) {
            return rows.to_vec();
        }
        let hits: Vec<(usize, Rule)> = rows.iter().copied().filter(|(i, r)| self.search.hit(&row_text(&m.name, ini, *i, r))).collect();
        if hits.is_empty() { rows.to_vec() } else { hits }
    }

    /// The search box at the top of the list.
    pub(super) fn search_box(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.search;
        let kb = self.kb_is("search");
        let text = s.t.text();
        let mut field = div()
            .id("search")
            .h(px(TAB_H))
            .px(px(10.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .overflow_hidden()
            .bg(c(FIELD))
            .border_1()
            .border_color(c(if s.on { RED } else if kb { LINE } else { FIELD_BORDER }))
            .text_size(px(18.))
            .cursor_text()
            .when(!s.on, |d| d.hover(|st| st.border_color(c(MUTED))));
        if s.on {
            let (before, sel, after) = s.t.parts();
            let seg = |x: String| div().whitespace_nowrap().flex_shrink_0().child(x);
            field = field.when(!before.is_empty(), |d| d.child(seg(before)));
            if sel.is_empty() {
                field = field.child(Self::caret());
            } else {
                field = field.child(div().whitespace_nowrap().flex_shrink_0().bg(gpui::rgba(0xb000_00a0)).child(sel)).child(Self::caret());
            }
            field = field.when(!after.is_empty(), |d| d.child(seg(after)));
        } else if text.is_empty() {
            field = field.child(div().text_color(c(MUTED)).child(tr("SEARCH")));
        } else {
            field = field.child(div().flex_1().min_w_0().truncate().child(text.clone()));
        }
        if !text.is_empty() {
            let clear = div()
                .id("search-clear")
                .ml_auto()
                .w(px(26.))
                .h_full()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, Self::press(cx, |this, _, _| this.clear_search()))
                .child(svg().path("cross.svg").size(px(14.)).text_color(c(MUTED)));
            field = field.child(clear);
        }
        let field = self.nav("search", field, cx, |this, window, cx| this.open_search(window, cx));
        Self::tipped("search", tr("Find mods and settings. From anywhere: / or Ctrl+F."), field, cx)
    }
}

impl super::view::Smooth {
    /// Scrolls (eased) so that `b` (window coordinates) is in view, if it is in this list's column.
    /// True if it moves.
    pub(super) fn show(&mut self, b: Bounds<Pixels>) -> bool {
        let vb = self.handle.bounds();
        let (l, r) = (f32::from(vb.origin.x), f32::from(vb.origin.x + vb.size.width));
        let (bl, br) = (f32::from(b.origin.x), f32::from(b.origin.x + b.size.width));
        if vb.size.width <= px(0.) || bl < l - 1. || br > r + 1. {
            return false;
        }
        let margin = 12.;
        let (top, bottom) = (f32::from(vb.origin.y) + margin, f32::from(vb.origin.y + vb.size.height) - margin);
        let (bt, bb) = (f32::from(b.origin.y), f32::from(b.origin.y + b.size.height));
        let cur = f32::from(self.handle.offset().y);
        let target = if bt < top {
            cur + (top - bt)
        } else if bb > bottom {
            cur - (bb - bottom).min(bt - top)
        } else {
            return false;
        };
        self.ease_to(target);
        true
    }

    /// Page Up / Page Down.
    pub(super) fn page(&mut self, down: bool) {
        let h = f32::from(self.handle.bounds().size.height) * 0.85;
        let cur = f32::from(self.handle.offset().y);
        self.ease_to(if down { cur - h } else { cur + h });
    }
}
