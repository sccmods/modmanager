//! Rendering: palette, icons, smooth scrolling, the mod list and the settings panel.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    anchored, deferred, div, img, point, prelude::*, px, relative, rgb, rgba, svg, AnyElement, App, AssetSource, Context,
    Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, RenderImage, ScrollHandle, ScrollWheelEvent,
    SharedString, Window,
};

use super::{EditMenu, ModManager};
use crate::schema::{self, Ctl, Rule, Vis};
use crate::keys;

// Pause-menu palette.
pub(super) const BG: u32 = 0x000000;
pub(super) const TEXT: u32 = 0xf2f2f2;
pub(super) const MUTED: u32 = 0x8c8c8c;
pub(super) const DIM: u32 = 0x5a5a5a;
pub(super) const LINE: u32 = 0xd8d8d8;
pub(super) const ROW: u32 = 0x18181a;
pub(super) const ROW_HOVER: u32 = 0x232326;
pub(super) const FIELD: u32 = 0x0f0f10;
pub(super) const FIELD_BORDER: u32 = 0x333336;
pub(super) const RED: u32 = 0xb00000;
pub(super) const RED_HOVER: u32 = 0xd40000;
pub(super) const GREEN: u32 = 0x6fbf4a;
pub(super) const ERROR: u32 = 0xff5555;

/// Hover time before a tooltip shows.
pub(super) const TIP_DELAY: Duration = Duration::from_millis(500);
/// Length of the ease-out after each wheel step.
pub(super) const SCROLL_TIME: Duration = Duration::from_millis(220);

pub(super) fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

// ---------------------------------------------------------------------------------------------
// Icons (drawn as single-colour masks and tinted with the text colour)
// ---------------------------------------------------------------------------------------------

pub(super) const ICON_PLAY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M7 4.5v15L19.5 12z" fill="#fff"/></svg>"##;
pub(super) const ICON_STOP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="5.5" y="5.5" width="13" height="13" fill="#fff"/></svg>"##;
pub(super) const ICON_RESTART: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M17.65 6.35A7.96 7.96 0 0 0 12 4a8 8 0 1 0 7.73 10h-2.08A6 6 0 1 1 12 6c1.66 0 3.14.69 4.22 1.78L13 11h7V4z" fill="#fff"/></svg>"##;

/// Server mod (`;@mod ... server`): two stacked rack units with status lights.
pub(super) const ICON_SERVER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill-rule="evenodd" d="M3 3.5h18v7H3zM3 13.5h18v7H3zM6 6v2h2V6zM6 16v2h2v-2zM10 6.25v1.5h8v-1.5zM10 16.25v1.5h8v-1.5z" fill="#fff"/></svg>"##;

pub(crate) struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(match path {
            "play.svg" => Some(Cow::Borrowed(ICON_PLAY.as_bytes())),
            "stop.svg" => Some(Cow::Borrowed(ICON_STOP.as_bytes())),
            "restart.svg" => Some(Cow::Borrowed(ICON_RESTART.as_bytes())),
            "server.svg" => Some(Cow::Borrowed(ICON_SERVER.as_bytes())),
            _ => None,
        })
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec!["play.svg".into(), "stop.svg".into(), "restart.svg".into(), "server.svg".into()])
    }
}

// ---------------------------------------------------------------------------------------------
// The selected tab's fade
// ---------------------------------------------------------------------------------------------

/// Size of a mod tab, in logical pixels (the list is 330 wide with 6 of right padding).
pub(super) const TAB_W: f32 = 324.;
pub(super) const TAB_H: f32 = 36.;

/// Solid red on the left going to fully transparent on the right. The window is drawn into an
/// 8-bit buffer, where a plain gradient this long shows bands, so the alpha is worked out in
/// floating point and dithered (triangular noise, ~10-bit smoothness).
pub(super) fn tab_fade(scale: f32) -> Arc<RenderImage> {
    let w = (TAB_W * scale).round().max(1.) as u32;
    let h = (TAB_H * scale).round().max(1.) as u32;
    let (r, g, b) = ((RED >> 16) as u8, (RED >> 8) as u8, RED as u8);
    let hash = |mut x: u32| {
        x ^= x >> 16;
        x = x.wrapping_mul(0x7feb_352d);
        x ^= x >> 15;
        x = x.wrapping_mul(0x846c_a68b);
        x ^= x >> 16;
        x as f32 / u32::MAX as f32
    };
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let t = (x as f32 + 0.5) / w as f32;
            let a = (1. - t) * 255.;
            let i = y.wrapping_mul(0x9E37_79B9) ^ x.wrapping_mul(0x85EB_CA6B);
            let noise = hash(i) + hash(i ^ 0x68E3_1DA4) - 1.;
            let a = if a <= 0. { 0. } else { (a + noise).round().clamp(0., 255.) };
            px.extend_from_slice(&[b, g, r, a as u8]); // gpui images are BGRA, straight alpha
        }
    }
    let buf = image::RgbaImage::from_raw(w, h, px).expect("tab image size");
    Arc::new(RenderImage::new([image::Frame::new(buf)]))
}

// ---------------------------------------------------------------------------------------------
// Smooth scrolling
// ---------------------------------------------------------------------------------------------

/// Wheel scrolling with an ease-out. Each wheel step drops whatever motion is left and starts a
/// new ease from where the list is now.
#[derive(Default)]
pub(super) struct Smooth {
    pub(super) handle: ScrollHandle,
    from: f32,
    to: f32,
    start: Option<Instant>,
}

impl Smooth {
    pub(super) fn wheel(&mut self, ev: &ScrollWheelEvent, window: &Window) {
        let dy = f32::from(ev.delta.pixel_delta(window.line_height()).y);
        let max = f32::from(self.handle.max_offset().height).max(0.);
        let cur = f32::from(self.handle.offset().y);
        // A fast wheel spin sends notches faster than the animation runs: add to the target.
        let base = if self.start.is_some() { self.to } else { cur };
        self.from = cur;
        self.to = (base + dy).clamp(-max, 0.);
        self.start = Some(Instant::now());
    }

    pub(super) fn reset(&mut self) {
        self.start = None;
        self.handle.set_offset(point(px(0.), px(0.)));
    }

    /// Moves one frame along; true while still moving.
    pub(super) fn tick(&mut self) -> bool {
        let Some(start) = self.start else { return false };
        let t = (start.elapsed().as_secs_f32() / SCROLL_TIME.as_secs_f32()).min(1.);
        let e = 1. - (1. - t).powi(3);
        let y = self.from + (self.to - self.from) * e;
        let x = self.handle.offset().x;
        self.handle.set_offset(point(x, px(y)));
        if t >= 1. {
            self.start = None;
        }
        self.start.is_some()
    }
}

// ---------------------------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------------------------

pub(super) type Press = Box<dyn Fn(&mut ModManager, &mut Window, &mut Context<ModManager>)>;

impl ModManager {
    /// Mouse-down handler (acting on press, not release, feels immediate). It stops the event so
    /// the window-wide "click elsewhere" handler doesn't also run.
    pub(super) fn press(
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)> {
        Box::new(cx.listener(move |this, _: &MouseDownEvent, window, cx| {
            this.tips.clear();
            f(this, window, cx);
            cx.stop_propagation();
            cx.notify();
        }))
    }

    /// Gives an element a tooltip (`key` must be unique on screen).
    pub(super) fn tipped<E: StatefulInteractiveElement>(key: impl Into<SharedString>, text: &'static str, el: E, cx: &mut Context<Self>) -> E {
        if text.is_empty() {
            return el;
        }
        let key = key.into();
        el.on_hover(cx.listener(move |this, on: &bool, window, cx| {
            this.mouse = window.mouse_position();
            this.hover_tip(key.clone(), text, *on, cx);
        }))
    }

    pub(super) fn logo() -> impl IntoElement {
        let dot = |x: f32, y: f32| div().absolute().left(px(x)).top(px(y)).size(px(9.)).rounded_full().bg(c(0xd40000));
        div().relative().w(px(26.)).h(px(22.)).child(dot(8.5, 0.)).child(dot(0., 12.)).child(dot(17., 12.))
    }

    pub(super) fn hline() -> impl IntoElement {
        div().h(px(2.)).w_full().bg(c(LINE)).flex_shrink_0()
    }

    /// Square icon button. `primary` = the action that makes sense right now, drawn red.
    pub(super) fn icon_button(
        id: &'static str,
        icon: &'static str,
        hint: &'static str,
        enabled: bool,
        primary: bool,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let red = enabled && primary;
        let el = div()
            .id(id)
            .w(px(54.))
            .h(px(40.))
            .flex()
            .items_center()
            .justify_center()
            .bg(c(if red { RED } else { ROW }))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.bg(c(if red { RED_HOVER } else { RED })))
                    .on_mouse_down(MouseButton::Left, Self::press(cx, on))
            })
            .child(svg().path(icon).size(px(20.)).text_color(c(if enabled { TEXT } else { DIM })));
        Self::tipped(id, hint, el, cx)
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (state, color) = match (self.busy, self.running) {
            (true, _) => ("WORKING", MUTED),
            (false, true) => ("GAME RUNNING", GREEN),
            (false, false) => ("GAME STOPPED", MUTED),
        };
        let idle = !self.busy;
        div()
            .flex()
            .items_end()
            .justify_between()
            .pt(px(22.))
            .pb(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(18.))
                    .child(Self::logo())
                    .child(div().text_size(px(58.)).line_height(px(62.)).child("MOD MANAGER")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .mr(px(14.))
                            .text_size(px(18.))
                            .text_color(c(color))
                            .child(div().size(px(8.)).rounded_full().bg(c(color)))
                            .child(state),
                    )
                    .child(Self::icon_button("launch", "play.svg", "Launch the game.", idle && !self.running, true, cx, |t, _, cx| t.launch(cx)))
                    .child(Self::icon_button("restart", "restart.svg", "Restart the game.", idle && self.running, false, cx, |t, _, cx| t.restart(cx)))
                    .child(Self::icon_button("stop", "stop.svg", "Close the game.", idle && self.running, true, cx, |t, _, cx| t.stop(cx))),
            )
    }

    fn mod_row(&self, i: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.mods[i];
        let selected = self.selected == Some(i) && !self.live.open;
        let el = div()
            .id(("mod", i))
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
            .when(!selected, |d| d.hover(|s| s.bg(c(ROW_HOVER))))
            .when_some(self.tab_img.as_ref().filter(|_| selected), |d, (_, image)| {
                d.child(img(image.clone()).absolute().top_0().left_0().w(px(TAB_W)).h(px(TAB_H)).object_fit(ObjectFit::Fill))
            })
            .when(!m.enabled, |d| d.text_color(c(DIM)))
            .on_mouse_down(MouseButton::Left, Self::press(cx, move |this, _, _| this.select(i)))
            .child(div().truncate().child(m.title.clone()))
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(6.))
                    .when(!m.enabled, |d| d.child(div().text_size(px(14.)).child("OFF")))
                    .when(m.server, |d| d.child(Self::server_icon(px(16.), if m.enabled { MUTED } else { DIM }))),
            );
        Self::tipped(SharedString::from(format!("mod-{i}")), m.tip, el, cx)
    }

    /// Marks a server mod: one that changes the co-op game, so both players need the same copy.
    pub(super) fn server_icon(size: gpui::Pixels, color: u32) -> impl IntoElement {
        svg().path("server.svg").flex_shrink_0().size(size).text_color(c(color))
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div().w_full().min_h_full().flex().flex_col().gap(px(3.)).pr(px(6.)).on_scroll_wheel(cx.listener(
            |this, ev: &ScrollWheelEvent, window, cx| {
                this.list_scroll.wheel(ev, window);
                this.tips.clear();
                cx.stop_propagation();
                cx.notify();
            },
        ));
        // MOD MENU (live settings of every mod), then the divider, then the mods.
        if !self.mods.is_empty() {
            content = content.child(self.live_row(cx)).child(div().h(px(2.)).my(px(6.)).flex_shrink_0().bg(c(FIELD_BORDER)));
        }
        for i in 0..self.mods.len() {
            content = content.child(self.mod_row(i, cx));
        }
        content = content.child(self.plus_row(cx));
        div()
            .id("mod-list")
            .w(px(330.))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll.handle)
            .child(content)
    }

    /// The common box behind text fields, key bindings and option pickers.
    pub(super) fn field_box(id: (&'static str, usize), active: bool) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex_1()
            .min_w(px(0.))
            .min_h(px(32.))
            .px(px(10.))
            .py(px(4.))
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(c(FIELD))
            .border_1()
            .border_color(c(if active { RED } else { FIELD_BORDER }))
            .text_size(px(18.))
    }

    pub(super) fn caret() -> impl IntoElement {
        div().relative().w(px(0.)).h(px(20.)).flex_shrink_0().child(div().absolute().left(px(-1.)).top_0().w(px(2.)).h_full().bg(c(RED)))
    }

    pub(super) fn value_field(&self, idx: usize, rule: &Rule, value: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let editing = self.edit.as_ref().filter(|e| e.idx == idx);
        let mut word = false;
        let mut field = Self::field_box(("val", idx), editing.is_some())
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                Self::press(cx, move |this, window, _| {
                    this.menu = None;
                    match this.edit.as_mut().filter(|e| e.idx == idx) {
                        Some(e) => e.t.anchor = None, // already typing: a click drops the selection
                        None => this.begin_edit(idx, window),
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    let fresh = !this.edit.as_ref().is_some_and(|e| e.idx == idx);
                    this.begin_edit(idx, window);
                    if let (true, Some(e)) = (fresh, this.edit.as_mut()) {
                        e.t.select_all();
                    }
                    this.menu = Some(EditMenu { at: ev.position });
                    this.tips.clear();
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        match editing {
            Some(e) => {
                let (before, sel, after) = e.t.parts();
                let caret_first = e.t.anchor.is_some_and(|a| e.t.cursor < a);
                let seg = |s: String| div().whitespace_nowrap().flex_shrink_0().child(s);
                field = field.when(!before.is_empty(), |d| d.child(seg(before)));
                if sel.is_empty() {
                    field = field.child(Self::caret());
                } else {
                    let sel_el = div().whitespace_nowrap().flex_shrink_0().bg(rgba(0xb000_00a0)).child(sel);
                    field = if caret_first { field.child(Self::caret()).child(sel_el) } else { field.child(sel_el).child(Self::caret()) };
                }
                field = field.when(!after.is_empty(), |d| d.child(seg(after)));
            }
            None => {
                let (text, dim) = schema::shown_value(rule, value);
                word = dim;
                field = field.child(div().min_w(px(0.)).truncate().when(dim, |d| d.text_color(c(MUTED))).child(text));
            }
        }
        // No unit after a word such as DEFAULT or NEVER.
        let unit = if word { "" } else { rule.unit };
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(field)
            .child(div().w(px(70.)).flex_shrink_0().text_size(px(16.)).text_color(c(MUTED)).child(unit))
    }

    fn key_field(&self, idx: usize, value: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let waiting = self.capture.as_ref().is_some_and(|k| k.idx == idx);
        let v = value.trim();
        let unbound = v.is_empty() || v == "0" || v.eq_ignore_ascii_case("none");
        let (label, dim) = if waiting {
            ("PRESS A KEY".to_string(), true)
        } else if unbound {
            ("UNBOUND".to_string(), true)
        } else {
            (keys::label(v), false)
        };
        let field = Self::field_box(("key", idx), waiting)
            .cursor_pointer()
            .when(!waiting, |d| d.hover(|s| s.border_color(c(LINE))))
            .on_mouse_down(MouseButton::Left, Self::press(cx, move |this, _, cx| this.start_capture(idx, cx)))
            .child(div().when(dim, |d| d.text_color(c(MUTED))).child(label));
        let clear = div()
            .id(("unbind", idx))
            .w(px(70.))
            .h(px(32.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(16.))
            .text_color(c(MUTED))
            .when(!unbound && !waiting, |d| {
                d.bg(c(ROW_HOVER))
                    .cursor_pointer()
                    .hover(|s| s.text_color(c(TEXT)).bg(c(RED)))
                    .on_mouse_down(
                        MouseButton::Left,
                        Self::press(cx, move |this, _, _| {
                            this.capture = None;
                            this.commit_edit();
                            this.write_value(idx, "None".to_string());
                        }),
                    )
                    .child("CLEAR")
            });
        let clear = if !unbound && !waiting { Self::tipped(SharedString::from(format!("unbind-{idx}")), "Unbind this key.", clear, cx) } else { clear };
        div().flex_1().min_w(px(0.)).flex().items_center().gap(px(10.)).child(field).child(clear)
    }

    fn option_chip(&self, idx: usize, value: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("opt-{idx}-{value}")))
            .px(px(14.))
            .h(px(32.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .text_size(px(17.))
            .cursor_pointer()
            .map(|d| if on { d.bg(c(RED)) } else { d.bg(c(ROW_HOVER)).text_color(c(MUTED)) })
            .hover(|s| s.border_1().border_color(c(LINE)))
            .on_mouse_down(MouseButton::Left, Self::press(cx, move |this, _, _| this.pick_choice(idx, value)))
            .child(label)
    }

    /// Up to three options sit side by side; longer lists open below the row.
    fn choice_field(&self, idx: usize, rule: &Rule, opts: &'static [(&'static str, &'static str)], value: &str, cx: &mut Context<Self>) -> AnyElement {
        let v = value.trim();
        if opts.len() <= 3 {
            let mut row = div().flex_1().flex().flex_wrap().gap(px(4.));
            for &(o, l) in opts {
                row = row.child(self.option_chip(idx, o, l, o.eq_ignore_ascii_case(v), cx));
            }
            return row.into_any_element();
        }
        let open = self.open_choice == Some(idx);
        let (text, _) = schema::shown_value(rule, value);
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                Self::field_box(("choice", idx), open)
                    .cursor_pointer()
                    .when(!open, |d| d.hover(|s| s.border_color(c(LINE))))
                    .justify_between()
                    .on_mouse_down(
                        MouseButton::Left,
                        Self::press(cx, move |this, _, _| {
                            this.commit_edit();
                            this.capture = None;
                            this.open_choice = if this.open_choice == Some(idx) { None } else { Some(idx) };
                        }),
                    )
                    .child(text)
                    .child(div().text_color(c(MUTED)).child(if open { "-" } else { "+" })),
            )
            .child(div().w(px(70.)).flex_shrink_0())
            .into_any_element()
    }

    pub(super) fn option_list(&self, idx: usize, opts: &'static [(&'static str, &'static str)], value: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let v = value.trim();
        // Same columns as the row above, so the options line up under the field.
        let mut grid = div().flex().gap(px(14.)).flex_shrink_0().px(px(10.)).pb(px(8.)).mb(px(3.)).bg(c(ROW));
        grid = grid.child(div().w(relative(0.42)).flex_shrink_0());
        let mut chips = div().flex_1().min_w(px(0.)).flex().flex_wrap().gap(px(4.));
        for &(o, l) in opts {
            chips = chips.child(self.option_chip(idx, o, l, o.eq_ignore_ascii_case(v), cx));
        }
        grid.child(chips).child(div().w(px(66.)).flex_shrink_0())
    }

    fn toggle_pill(&self, idx: usize, on: bool, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(("tog", idx))
            .w(px(64.))
            .h(px(32.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(17.))
            .cursor_pointer()
            .map(|d| if on { d.bg(c(RED)) } else { d.bg(c(ROW_HOVER)).text_color(c(MUTED)) })
            .hover(|s| s.border_1().border_color(c(LINE)))
            .on_mouse_down(MouseButton::Left, Self::press(cx, move |this, _, _| this.toggle_value(idx)))
            .child(if on { "ON" } else { "OFF" })
    }

    pub(super) fn section_header(title: String) -> impl IntoElement {
        div()
            .flex_shrink_0()
            .mt(px(14.))
            .mb(px(6.))
            .pb(px(4.))
            .border_b_1()
            .border_color(c(LINE))
            .text_size(px(22.))
            .child(title)
    }

    /// The control for one setting (by entry id): locked, switch, key, choice, slider or text box.
    pub(super) fn value_control(&self, id: usize, rule: &Rule, value: &str, cx: &mut Context<Self>) -> AnyElement {
        if let Some(why) = self.lock_reason(id) {
            let v = self.host_value(id).unwrap_or_else(|| value.to_string());
            return self.locked_value(id, rule, &v, why, cx);
        }
        match rule.ctl {
            Ctl::Switch => self.toggle_pill(id, value.trim() == "1", cx).into_any_element(),
            Ctl::Key => self.key_field(id, value, cx).into_any_element(),
            Ctl::Choice(opts) => self.choice_field(id, rule, opts, value, cx),
            _ if rule.range.is_some() => self.slider_field(id, rule, value, cx),
            _ => self.value_field(id, rule, value, cx).into_any_element(),
        }
    }

    /// Adds `rows` to `panel` in file order, with section headers when they span more than one.
    fn add_rows(&self, mut panel: gpui::Div, rows: &[(usize, Rule)], cx: &mut Context<Self>) -> gpui::Div {
        let Some(ini) = &self.ini else { return panel };
        let stem = self.selected.map(|i| self.mods[i].name.as_str()).unwrap_or("");
        let mut sections: Vec<&str> = Vec::new();
        for (i, _) in rows {
            let s = ini.entries[*i].section.as_str();
            if !sections.contains(&s) {
                sections.push(s);
            }
        }
        let headers = sections.len() > 1;
        for sec in sections {
            if headers {
                panel = panel.child(Self::section_header(schema::section_title(stem, ini, sec)));
            }
            for (idx, rule) in rows.iter().filter(|(i, _)| ini.entries[*i].section == sec) {
                let (idx, rule) = (*idx, *rule);
                let e = &ini.entries[idx];
                let value = self.value_control(idx, &rule, &e.value, cx);
                // While the game runs: settings it only reads at start-up say so.
                let later = self.running && (rule.restart || !self.sel_live || !self.live.status.as_ref().is_some_and(|s| s.live));
                let label = div()
                    .w(relative(0.42))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(19.))
                    .child(div().min_w_0().truncate().child(schema::label(&rule, e)))
                    .when(later, |d| d.child(div().flex_shrink_0().text_size(px(13.)).text_color(c(DIM)).child("NEXT START")));
                let row = div()
                    .id(("row", idx))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(14.))
                    .px(px(10.))
                    .py(px(6.))
                    .mb(px(3.))
                    .bg(c(ROW))
                    .child(label)
                    .child(div().flex_1().min_w(px(0.)).flex().child(value));
                panel = panel.child(Self::tipped(SharedString::from(format!("row-{idx}")), rule.tip, row, cx));
                if let (Ctl::Choice(opts), true) = (rule.ctl, self.open_choice == Some(idx)) {
                    panel = panel.child(self.option_list(idx, opts, &e.value, cx));
                }
            }
        }
        panel
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div().w_full().min_h_full().flex().flex_col().on_scroll_wheel(cx.listener(
            |this, ev: &ScrollWheelEvent, window, cx| {
                this.page_scroll.wheel(ev, window);
                this.tips.clear();
                cx.stop_propagation();
                cx.notify();
            },
        ));
        let outer = div()
            .id("settings")
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.page_scroll.handle)
            .pl(px(18.));
        let Some(i) = self.selected else { return outer.child(panel) };
        let m = &self.mods[i];

        let enabled = m.enabled;
        let enable_btn = div()
            .id("mod-enable")
            .px(px(16.))
            .h(px(36.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .text_size(px(19.))
            .cursor_pointer()
            .map(|d| if enabled { d.bg(c(RED)).hover(|s| s.bg(c(RED_HOVER))) } else { d.bg(c(ROW)).text_color(c(MUTED)).hover(|s| s.bg(c(ROW_HOVER))) })
            .on_mouse_down(MouseButton::Left, Self::press(cx, |this, _, _| this.toggle_mod()))
            .child(if enabled { "ENABLED" } else { "DISABLED" });
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .pb(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .min_w_0()
                        .child(div().truncate().text_size(px(38.)).child(m.title.clone()))
                        .when(m.server, |d| {
                            let icon = div().id("server-mod").flex_shrink_0().child(Self::server_icon(px(26.), MUTED));
                            d.child(Self::tipped(
                                "server-mod",
                                "Server mod: changes the co-op game, so both players need the same version and settings. Counts towards the fingerprint.",
                                icon,
                                cx,
                            ))
                        }),
                )
                .child(Self::tipped("mod-enable", "Turn this whole mod on or off. Applies the next time the game starts.", enable_btn, cx)),
        );

        if let Some(err) = &self.ini_error {
            return outer.child(panel.child(div().text_color(c(ERROR)).child(err.clone())));
        }
        let (basic, advanced): (Vec<_>, Vec<_>) = self.rows.iter().copied().partition(|(_, r)| r.vis != Vis::Advanced);
        if basic.is_empty() {
            // Nothing but advanced settings: no point hiding them behind a fold.
            panel = self.add_rows(panel, &advanced, cx);
        } else {
            panel = self.add_rows(panel, &basic, cx);
            if !advanced.is_empty() {
                let open = self.show_advanced;
                let fold = div()
                    .id("advanced")
                    .mt(px(18.))
                    .px(px(10.))
                    .h(px(36.))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .text_size(px(20.))
                    .cursor_pointer()
                    .text_color(c(if open { TEXT } else { MUTED }))
                    .border_b_1()
                    .border_color(c(if open { LINE } else { FIELD_BORDER }))
                    .hover(|s| s.text_color(c(TEXT)))
                    .on_mouse_down(MouseButton::Left, Self::press(cx, |this, _, _| this.show_advanced = !this.show_advanced))
                    .child("ADVANCED")
                    .child(if open { "-" } else { "+" });
                panel = panel.child(Self::tipped("advanced", "Fine-tuning. Most players can leave these alone.", fold, cx));
                if open {
                    panel = panel.child(div().h(px(8.)).flex_shrink_0());
                    panel = self.add_rows(panel, &advanced, cx);
                }
            }
        }
        outer.child(panel.child(div().h(px(24.)).flex_shrink_0()))
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let fp = div()
            .id("fingerprint")
            .flex_shrink_0()
            .font_family("Consolas")
            .text_size(px(12.))
            .text_color(c(DIM))
            .child(self.fp_text.clone());
        div()
            .h(px(36.))
            .flex()
            .items_center()
            .gap(px(16.))
            .child(Self::tipped("fingerprint", "Fingerprint of your switched-on server mods and their settings. Two players with the same code can play co-op together. Client-side mods don't count.", fp, cx))
            .child(
                div()
                    .text_size(px(16.))
                    .text_color(c(if self.status_err { ERROR } else { MUTED }))
                    .child(self.status.clone()),
            )
    }

    fn render_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.menu.as_ref()?.at;
        let e = self.edit.as_ref()?;
        let has_sel = e.t.selection().is_some();
        let can_paste = cx.read_from_clipboard().and_then(|c| c.text()).is_some_and(|t| !t.is_empty());
        let items: [(&'static str, bool, Press); 3] = [
            ("CUT", has_sel, Box::new(|t, _, cx| t.cut(cx))),
            ("COPY", has_sel, Box::new(|t, _, cx| t.copy(cx))),
            ("PASTE", can_paste, Box::new(|t, _, cx| t.paste(cx))),
        ];
        let mut menu = div()
            .id("edit-menu")
            .w(px(150.))
            .py(px(4.))
            .flex()
            .flex_col()
            .bg(c(0x141416))
            .border_1()
            .border_color(c(FIELD_BORDER))
            .font_family(self.font.clone())
            .text_color(c(TEXT))
            .text_size(px(17.))
            // Clicks on the menu's own padding do nothing (and don't close the text box).
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()))
            .on_mouse_down(MouseButton::Right, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()));
        for (label, enabled, action) in items {
            let action: Arc<Press> = Arc::new(action);
            menu = menu.child(
                div()
                    .id(label)
                    .h(px(30.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .when(!enabled, |d| d.text_color(c(DIM)))
                    .when(enabled, |d| {
                        d.cursor_pointer().hover(|s| s.bg(c(RED))).on_mouse_down(
                            MouseButton::Left,
                            Self::press(cx, move |this, window, cx| {
                                action(this, window, cx);
                                this.menu = None;
                            }),
                        )
                    })
                    .child(label),
            );
        }
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(menu)).with_priority(1).into_any_element())
    }

    fn render_tip(&self, window: &Window) -> Option<AnyElement> {
        let (_, text) = self.tips.last()?;
        if !window.is_window_active() || self.menu.is_some() || self.tip_since.elapsed() < TIP_DELAY {
            return None;
        }
        let tip = div()
            .max_w(px(380.))
            .px(px(10.))
            .py(px(6.))
            .bg(c(0x141416))
            .border_1()
            .border_color(c(FIELD_BORDER))
            .text_color(c(TEXT))
            .text_size(px(16.))
            .font_family(self.font.clone())
            .child(*text);
        let at = self.mouse + point(px(14.), px(22.));
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(tip)).with_priority(2).into_any_element())
    }
}

impl Render for ModManager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        if self.tab_img.as_ref().is_none_or(|(s, _)| *s != scale) {
            self.tab_img = Some((scale, tab_fade(scale)));
        }
        // Scrolling eases at the display's refresh rate.
        let moving = self.list_scroll.tick() | self.page_scroll.tick() | self.dl.list_scroll.tick() | self.dl.page_scroll.tick();
        if moving {
            window.request_animation_frame();
        }
        let menu = self.render_menu(cx);
        let tip = self.render_tip(window);
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                this.mouse = ev.position;
                // Dragging a slider (anywhere in the window, until the button comes up).
                if let Some(id) = this.live.drag.as_ref().map(|d| d.0) {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        let rule = this.slider_rule(id);
                        if let Some(r) = rule {
                            this.slide(id, ev.position.x, &r);
                        }
                    } else {
                        this.end_slide();
                    }
                    cx.notify();
                }
                if !this.tips.is_empty() {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if this.live.drag.is_some() {
                        this.end_slide();
                        cx.notify();
                    }
                }),
            )
            // A click anywhere that isn't a control finishes typing and closes menus.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.tips.clear();
                    this.commit_edit();
                    this.open_choice = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.tips.clear();
                    this.menu = None;
                    cx.notify();
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .px(px(36.))
            .bg(c(BG))
            .text_color(c(TEXT))
            .font_family(self.font.clone())
            .child(self.render_header(cx))
            .child(Self::hline())
            .child(div().flex().flex_1().min_h(px(0.)).py(px(14.)).child(self.render_list(cx)).map(|d| {
                if self.dl.open {
                    d.child(self.render_downloads(cx).into_any_element())
                } else if self.live.open {
                    d.child(self.render_live(cx).into_any_element())
                } else {
                    d.child(self.render_settings(cx).into_any_element())
                }
            }))
            .child(Self::hline())
            .child(self.render_footer(cx))
            .children(menu)
            .children(tip)
    }
}
