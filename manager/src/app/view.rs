//! Rendering: palette, icons, small animations, smooth scrolling, the mod list and the settings
//! panel.

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    anchored, deferred, div, img, point, prelude::*, pulsating_between, px, radians, relative, rgb, rgba, svg, Animation,
    AnimationExt, AnyElement, App, AssetSource, Context, ElementId, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, RenderImage, ScrollHandle, ScrollWheelEvent, SharedString, Transformation, Window, canvas, Div,
    HitboxBehavior, Stateful,
};

use super::{EditMenu, ModManager};
use crate::i18n::tr;
use crate::keys;
use crate::schema::{self, Ctl, Rule, Vis};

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
pub(super) const YELLOW: u32 = 0xe8c547;
// The game's checkboxes, radios and sliders.
pub(super) const BOX: u32 = 0xcccccc;
pub(super) const BOX_IN: u32 = 0x999999;
pub(super) const BOX_ON: u32 = 0x990000;
pub(super) const BAR_ON: u32 = 0x840a0a;
pub(super) const ERROR: u32 = 0xff5555;

/// Hover time before a tooltip shows.
pub(super) const TIP_DELAY: Duration = Duration::from_millis(500);
/// Moving from one tip to the next within this shows the next one at once.
pub(super) const TIP_WARM: Duration = Duration::from_millis(400);
/// Scroll glide time constant: 89% of the way after 110 ms, settled by about 250 ms.
pub(super) const SCROLL_TAU: Duration = Duration::from_millis(50);
/// Length of the small UI animations (switches, ticks, folds, fades).
pub(super) const FX: Duration = Duration::from_millis(160);

pub(super) fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub(super) fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

pub(super) fn anim() -> Animation {
    Animation::new(FX).with_easing(ease_out)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The colour `t` of the way from `a` to `b`.
pub(super) fn mix(a: u32, b: u32, t: f32) -> Hsla {
    let ch = |s: u32| lerp(((a >> s) & 0xff) as f32, ((b >> s) & 0xff) as f32, t).round().clamp(0., 255.) as u32;
    c((ch(16) << 16) | (ch(8) << 8) | ch(0))
}

// ---------------------------------------------------------------------------------------------
// Icons (drawn as single-colour masks and tinted with the text colour)
// ---------------------------------------------------------------------------------------------

pub(super) const ICON_PLAY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M7 4.5v15L19.5 12z" fill="#fff"/></svg>"##;
pub(super) const ICON_STOP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="5.5" y="5.5" width="13" height="13" fill="#fff"/></svg>"##;
pub(super) const ICON_RESTART: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M17.65 6.35A7.96 7.96 0 0 0 12 4a8 8 0 1 0 7.73 10h-2.08A6 6 0 1 1 12 6c1.66 0 3.14.69 4.22 1.78L13 11h7V4z" fill="#fff"/></svg>"##;
pub(super) const ICON_CHEVRON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 8.5l7 7 7-7" stroke="#fff" stroke-width="2.6" fill="none"/></svg>"##;
pub(super) const ICON_CROSS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18" stroke="#fff" stroke-width="2.6"/></svg>"##;
pub(super) const ICON_DISCORD: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 48"><path fill="#fff" d="m40.6 0-1.7 3.4a49 49 0 0 0-14.5 0L22.7 0Q16 1.2 9.7 4A53 53 0 0 0 .2 40a53 53 0 0 0 16 8q2-2.7 3.4-5.5-2.7-1-5.4-2.6l1.3-1a38 38 0 0 0 32 0l1.4 1q-2.5 1.5-5.4 2.6Q45 45.4 47 48a53 53 0 0 0 16-8 53 53 0 0 0-9.4-36 52 52 0 0 0-13-4M21 32.7c-3 0-5.7-2.8-5.7-6.3S18 20 21.1 20s5.8 2.9 5.7 6.4-2.5 6.3-5.7 6.3m21 0c-3 0-5.6-2.8-5.6-6.3S39 20 42.2 20s5.7 2.9 5.7 6.4-2.5 6.3-5.7 6.3"/></svg>"##;

/// The players' Discord server, opened by the icon in the header.
/// A redirect on sccmods.cc (Cloudflare), so the invite can change without a manager update.
pub(super) const DISCORD_URL: &str = "https://sccmods.cc/discord";

const ICONS: &[(&str, &str)] = &[
    ("play.svg", ICON_PLAY),
    ("stop.svg", ICON_STOP),
    ("restart.svg", ICON_RESTART),
    ("chevron.svg", ICON_CHEVRON),
    ("cross.svg", ICON_CROSS),
    ("discord.svg", ICON_DISCORD),
];

pub(crate) struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS.iter().find(|(p, _)| *p == path).map(|(_, s)| Cow::Borrowed(s.as_bytes())))
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS.iter().map(|(p, _)| (*p).into()).collect())
    }
}

// ---------------------------------------------------------------------------------------------
// Row fades (the game's rows: a colour fading out to the right, grey or red when selected)
// ---------------------------------------------------------------------------------------------

/// Size of a mod tab, in logical pixels (the list is 330 wide with 6 of right padding).
pub(super) const TAB_W: f32 = 324.;
pub(super) const TAB_H: f32 = 36.;
const LIST_W: f32 = 330.;
/// Settings rows.
const WIDE_W: f32 = 960.;
const WIDE_H: f32 = 44.;

pub(super) struct Fades {
    pub scale: f32,
    /// Fading to the left (right-to-left layout).
    pub rtl: bool,
    pub red: Arc<RenderImage>,
    pub grey: Arc<RenderImage>,
    pub hover: Arc<RenderImage>,
    pub wide: Arc<RenderImage>,
    pub wide_hover: Arc<RenderImage>,
}

impl Fades {
    pub(super) fn new(scale: f32, rtl: bool) -> Self {
        Fades {
            scale,
            rtl,
            red: fade(RED, TAB_W, TAB_H, scale, rtl),
            grey: fade(ROW, TAB_W, TAB_H, scale, rtl),
            hover: fade(ROW_HOVER, TAB_W, TAB_H, scale, rtl),
            wide: fade(ROW, WIDE_W, WIDE_H, scale, rtl),
            wide_hover: fade(ROW_HOVER, WIDE_W, WIDE_H, scale, rtl),
        }
    }
}

/// Right-to-left layout: a row's children run from the right.
pub(super) trait Mirror: Styled + Sized {
    fn mirror(self) -> Self {
        if crate::i18n::rtl() {
            self.flex_row_reverse()
        } else {
            self
        }
    }
}
impl<T: Styled> Mirror for T {}

/// `rgb` solid on the left fading to the window's black on the right, baked opaque. A dark grey
/// spans only ~24 levels over the row, so the final colour (not the alpha, whose noise would round
/// away when blended) is worked out in floating point and dithered (triangular noise). `rtl`: solid
/// on the right.
fn fade(rgb: u32, w: f32, h: f32, scale: f32, rtl: bool) -> Arc<RenderImage> {
    let w = (w * scale).round().max(1.) as u32;
    let h = (h * scale).round().max(1.) as u32;
    let (r, g, b) = ((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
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
            let t = if rtl { 1. - t } else { t };
            let i = y.wrapping_mul(0x9E37_79B9) ^ x.wrapping_mul(0x85EB_CA6B);
            let noise = hash(i) + hash(i ^ 0x68E3_1DA4) - 1.;
            // Same noise on every channel: no colour speckle. Zero channels stay zero.
            let ch = |v: u8| if v == 0 { 0 } else { (v as f32 * (1. - t) + noise).round().clamp(0., 255.) as u8 };
            px.extend_from_slice(&[ch(b), ch(g), ch(r), 255]); // gpui images are BGRA
        }
    }
    let buf = image::RgbaImage::from_raw(w, h, px).expect("fade image size");
    Arc::new(RenderImage::new([image::Frame::new(buf)]))
}

// ---------------------------------------------------------------------------------------------
// Smooth scrolling
// ---------------------------------------------------------------------------------------------

/// Wheel scrolling that glides to where the wheel has sent it. Each frame closes the same share
/// of the distance left per unit of screen time, so speed never jumps when a notch lands mid-glide.
/// Frames are timed by the vblank they show at (`frame::Frame`), and the offset is a whole number
/// of device pixels: GPUI snaps text and icons to pixels but not boxes, so a fractional offset
/// makes text twitch against its row.
#[derive(Default)]
pub(super) struct Smooth {
    pub(super) handle: ScrollHandle,
    /// Exact position (the handle gets it rounded).
    y: f32,
    to: f32,
    moving: bool,
    /// Screen time of the last frame drawn while moving.
    last: Option<Instant>,
}

impl Smooth {
    fn max(&self) -> f32 {
        f32::from(self.handle.max_offset().height).max(0.)
    }

    /// Picks up from where the list is unless a glide is already running.
    fn aim(&mut self, to: impl FnOnce(f32) -> f32) {
        if !self.moving {
            self.y = f32::from(self.handle.offset().y);
            self.to = self.y;
            self.last = None;
        }
        self.to = to(self.to).clamp(-self.max(), 0.);
        self.moving = true;
    }

    /// True if this starts a glide (one already running draws itself: no extra frame).
    pub(super) fn wheel(&mut self, ev: &ScrollWheelEvent, window: &Window) -> bool {
        let dy = f32::from(ev.delta.pixel_delta(window.line_height()).y);
        let started = !self.moving;
        // A fast wheel spin sends notches faster than the glide: they add to the target.
        self.aim(|to| to + dy);
        started
    }

    pub(super) fn moving(&self) -> bool {
        self.moving
    }

    /// Glides to offset `y` (clamped).
    pub(super) fn ease_to(&mut self, y: f32) {
        self.aim(|_| y);
    }

    pub(super) fn reset(&mut self) {
        (self.y, self.to, self.moving, self.last) = (0., 0., false, None);
        self.handle.set_offset(point(px(0.), px(0.)));
    }

    /// Moves to where frame `f` should show; true while still moving.
    pub(super) fn tick(&mut self, f: super::frame::Frame) -> bool {
        if !self.moving {
            return false;
        }
        self.to = self.to.clamp(-self.max(), 0.);
        let dt = self.last.map_or(f.period, |l| f.at.saturating_duration_since(l));
        self.last = Some(f.at);
        if super::nav::still() {
            self.y = self.to;
        } else {
            self.y += (self.to - self.y) * (1. - (-dt.as_secs_f32() / SCROLL_TAU.as_secs_f32()).exp());
        }
        let scale = f.scale.max(1.);
        if (self.to - self.y).abs() * scale < 0.25 {
            (self.y, self.moving, self.last) = (self.to, false, None);
        }
        let x = self.handle.offset().x;
        self.handle.set_offset(point(x, px((self.y * scale).round() / scale)));
        self.moving
    }
}

/// Off-screen culling for scroll panes. GPUI lays out every element on every frame, so a page
/// holding all mods' settings cost ~20 ms a frame. Each block remembers its height and where it
/// sat in the content; a block more than 150 px outside the pane (more than a frame of scrolling)
/// is drawn as an empty box of that height, so the content's height and scroll range stay the same.
#[derive(Default)]
pub(super) struct Cull {
    /// Key -> (top in window coordinates at offset 0, height, layout it was measured in).
    seen: Rc<std::cell::RefCell<std::collections::HashMap<SharedString, (f32, f32, u64)>>>,
    /// Blocks never measured that were built this frame (`block_est`).
    fresh: std::cell::Cell<usize>,
}

/// Never-measured blocks built per frame; the rest start as boxes of their estimated height.
const FRESH: usize = 4;

impl Cull {
    /// Start of a frame.
    pub(super) fn frame(&self) {
        self.fresh.set(0);
    }

    /// `keep`: always drawn (e.g. the selected row, which other code may focus this frame).
    pub(super) fn block(&self, s: &Smooth, key: SharedString, keep: bool, build: impl FnOnce() -> AnyElement) -> AnyElement {
        self.place(s, key, 0, None, keep, build)
    }

    /// `block` for long pages: measurements from another `layout` are not used, and past the
    /// first few never-measured blocks of a frame the rest are boxes `est` high until they come
    /// into view (a page of thousands of rows would otherwise all be built once).
    pub(super) fn block_est(&self, s: &Smooth, key: SharedString, layout: u64, est: f32, keep: bool, build: impl FnOnce() -> AnyElement) -> AnyElement {
        self.place(s, key, layout, Some(est), keep, build)
    }

    fn place(&self, s: &Smooth, key: SharedString, layout: u64, est: Option<f32>, keep: bool, build: impl FnOnce() -> AnyElement) -> AnyElement {
        let y = f32::from(s.handle.offset().y);
        let vb = s.handle.bounds();
        let known = self.seen.borrow().get(&key).copied().filter(|k| k.2 == layout);
        let off = match known {
            Some((top, h, _)) if !keep && vb.size.height > px(0.) => {
                let (vt, vh) = (f32::from(vb.origin.y), f32::from(vb.size.height));
                let margin = 150.;
                let t = top + y;
                (t > vt + vh + margin || t + h < vt - margin).then_some(h)
            }
            Some(_) => None,
            None => match est {
                Some(e) if !keep && self.fresh.get() >= FRESH => Some(e),
                Some(_) => {
                    self.fresh.set(self.fresh.get() + 1);
                    None
                }
                None => None,
            },
        };
        let seen = self.seen.clone();
        let probe = canvas(
            move |b, _, _| {
                seen.borrow_mut().insert(key, (f32::from(b.origin.y) - y, f32::from(b.size.height), layout));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let wrap = div().relative().flex().flex_col().flex_shrink_0().child(probe);
        match off {
            Some(h) => wrap.h(px(h)).into_any_element(),
            None => wrap.child(build()).into_any_element(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------------------------

thread_local! {
    /// Width each mod list title had when last drawn (mod name -> px), to tell when it is cut.
    static TITLE_W: std::cell::RefCell<std::collections::HashMap<String, f32>> = Default::default();
}

pub(super) type Press =Box<dyn Fn(&mut ModManager, &mut Window, &mut Context<ModManager>)>;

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
            this.hover_tip(key.clone(), text.into(), false, *on, cx);
        }))
    }

    /// `tipped` for text known only at run time (a path), shown in a monospaced font.
    pub(super) fn tipped_mono<E: StatefulInteractiveElement>(key: impl Into<SharedString>, text: SharedString, el: E, cx: &mut Context<Self>) -> E {
        let key = key.into();
        el.on_hover(cx.listener(move |this, on: &bool, window, cx| {
            this.mouse = window.mouse_position();
            this.hover_tip(key.clone(), text.clone(), true, *on, cx);
        }))
    }

    /// A list row: its background fades on hover (`hover_bg`), and it may have a tooltip.
    pub(super) fn hov(&self, key: impl Into<SharedString>, tip: &'static str, el: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let key = key.into();
        // GPUI only reports hover on mouse moves: while a list scrolls under a still pointer,
        // each frame's hit test says which row is under it (`Nav::under`).
        let (under, k) = (self.nav.under.clone(), key.clone());
        let probe = canvas(
            |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
            move |_, hit, window, _| {
                if hit.is_hovered(window) {
                    *under.borrow_mut() = Some(k);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        el.child(probe).on_hover(cx.listener(move |this, on: &bool, window, cx| {
            this.hover_row(key.clone(), *on);
            if !tip.is_empty() {
                this.mouse = window.mouse_position();
                this.hover_tip(key.clone(), tip.into(), false, *on, cx);
            }
            cx.notify();
        }))
    }

    /// The background of a `hov` row: grey fade, lighter on hover, red when selected (put it
    /// first in the row, which must be `relative`).
    pub(super) fn row_bg(&self, key: &str, selected: bool) -> AnyElement {
        let Some(f) = &self.fades else { return div().into_any_element() };
        if selected {
            return Self::fade_layer(&f.red).into_any_element();
        }
        let on = self.hovered.as_ref().is_some_and(|h| h.as_ref() == key);
        let over = Self::fade_layer(&f.hover);
        let over = match self.fx(&format!("h:{key}")) {
            Some(n) => over.with_animation(("hov", n), anim(), move |d, t| d.opacity(if on { t } else { 1. - t })).into_any_element(),
            None => over.opacity(if on { 1. } else { 0. }).into_any_element(),
        };
        div().absolute().top_0().left_0().size_full().child(Self::fade_layer(&f.grey)).child(over).into_any_element()
    }

    /// The grey fade behind a settings row (first child of a `relative` row).
    pub(super) fn wide_bg(&self) -> AnyElement {
        match &self.fades {
            Some(f) => Self::fade_layer(&f.wide).into_any_element(),
            None => div().into_any_element(),
        }
    }

    /// `wide_bg`, lighter while the keyboard is on a control of settings row `id`.
    pub(super) fn row_wide(&self, id: usize) -> AnyElement {
        match &self.fades {
            Some(f) => Self::fade_layer(if self.kb_row(id) { &f.wide_hover } else { &f.wide }).into_any_element(),
            None => div().into_any_element(),
        }
    }

    fn fade_layer(image: &Arc<RenderImage>) -> gpui::Img {
        img(image.clone()).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Fill)
    }

    /// The game's checkbox (square) or radio (`round`): light grey, its middle grey when off and
    /// red when on; it lights up while the pointer is over `group` (or `lit`: the keyboard is on it).
    pub(super) fn mark(&self, group: &SharedString, key: &str, on: bool, round: bool, lit: bool) -> AnyElement {
        let inner = div().size(px(12.)).when(round, |d| d.rounded_full());
        let inner = match self.fx(key) {
            Some(n) => inner
                .with_animation(("mark", n), anim(), move |d, t| d.bg(if on { mix(BOX_IN, BOX_ON, t) } else { mix(BOX_ON, BOX_IN, t) }))
                .into_any_element(),
            None => inner.bg(c(if on { BOX_ON } else { BOX_IN })).into_any_element(),
        };
        div()
            .size(px(24.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .when(round, |d| d.rounded_full())
            .bg(c(if lit { TEXT } else { BOX }))
            .group_hover(group.clone(), |s| s.bg(c(TEXT)))
            .child(inner)
            .into_any_element()
    }

    /// A chevron that turns between `closed` and `opened` degrees (0 = pointing down).
    pub(super) fn chevron(&self, key: &str, open: bool, closed: f32, opened: f32, size: f32, color: u32) -> AnyElement {
        let (from, to) = if open { (closed, opened) } else { (opened, closed) };
        let rot = |deg: f32| Transformation::rotate(radians(deg.to_radians()));
        let icon = svg().path("chevron.svg").size(px(size)).flex_shrink_0().text_color(c(color));
        match self.fx(key) {
            Some(n) => icon.with_animation(("chev", n), anim(), move |s, t| s.with_transformation(rot(lerp(from, to, t)))).into_any_element(),
            None => icon.with_transformation(rot(to)).into_any_element(),
        }
    }

    /// Content that fades in (and drops into place) after `key` changed.
    pub(super) fn fade_in(&self, key: &str, el: gpui::Div) -> AnyElement {
        match self.fx(key) {
            Some(n) => el.with_animation(("fade", n), anim(), |d, t| d.opacity(t).relative().top(px(lerp(-6., 0., t)))).into_any_element(),
            None => el.into_any_element(),
        }
    }

    /// Marks a server mod: both co-op players need it.
    pub(super) fn coop_tag(id: impl Into<ElementId>, cx: &mut Context<Self>) -> impl IntoElement {
        let id = id.into();
        let key = SharedString::from(format!("{id}"));
        let tag = div()
            .id(id)
            .flex_shrink_0()
            .px(px(4.))
            .border_1()
            .border_color(c(FIELD_BORDER))
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(c(MUTED))
            .child(tr("CO-OP"));
        Self::tipped(key, tr("Both players need this mod."), tag, cx)
    }

    /// Yellow tag for a mod marked `experimental` (unfinished, may not work as described).
    pub(super) fn experimental_tag(id: impl Into<ElementId>, cx: &mut Context<Self>) -> impl IntoElement {
        let id = id.into();
        let key = SharedString::from(format!("{id}"));
        let tag = div()
            .id(id)
            .flex_shrink_0()
            .px(px(4.))
            .border_1()
            .border_color(c(YELLOW))
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(c(YELLOW))
            .child(tr("EXPERIMENTAL"));
        Self::tipped(key, tr("Not finished: it may not work as described."), tag, cx)
    }

    /// The three red dots of the window icon (assets\app.ico), `h` high: each dot 64/156 of the
    /// height across, the whole 171/156 of it wide.
    pub(super) fn logo(h: f32) -> impl IntoElement {
        let (d, w) = (h * 64. / 156., h * 171. / 156.);
        let dot = |x: f32, y: f32| div().absolute().left(px(x)).top(px(y)).size(px(d)).rounded_full().bg(c(0xd40000));
        div().relative().flex_shrink_0().w(px(w)).h(px(h)).child(dot((w - d) / 2., 0.)).child(dot(0., h - d)).child(dot(w - d, h - d))
    }

    pub(super) fn hline() -> impl IntoElement {
        div().h(px(2.)).w_full().bg(c(LINE)).flex_shrink_0()
    }

    /// Square icon button. `primary` = the action that makes sense right now, drawn red.
    pub(super) fn icon_button(
        &self,
        id: &'static str,
        icon: &'static str,
        hint: &'static str,
        enabled: bool,
        primary: bool,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let red = enabled && primary;
        let lit = enabled && self.kb_is(id);
        let el = div()
            .id(id)
            .w(px(54.))
            .h(px(40.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .bg(c(match (red, lit) {
                (true, true) => RED_HOVER,
                (true, false) | (false, true) => RED,
                (false, false) => ROW,
            }))
            .when(enabled, |d| d.cursor_pointer().hover(move |s| s.bg(c(if red { RED_HOVER } else { RED }))))
            .child(svg().path(icon).size(px(20.)).text_color(c(if enabled { TEXT } else { DIM })));
        let el = if enabled { self.nav(id, el, cx, on) } else { el };
        Self::tipped(id, hint, el, cx)
    }

    fn render_header(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.operation_busy();
        let (tip, color) = match (busy, self.running) {
            (true, _) => (tr("Working..."), MUTED),
            (false, true) => (tr("The game is running."), GREEN),
            (false, false) => (tr("The game isn't running."), DIM),
        };
        let dot = Self::tipped("game-dot", tip, div().id("game-dot").size(px(10.)).mr(px(14.)).rounded_full().bg(c(color)), cx);
        // A gentle pulse while the game runs (only while the window is in front: it redraws).
        let dot = if (busy || self.running) && window.is_window_active() && !super::nav::still() {
            let period = if busy { 900 } else { 1800 };
            dot.with_animation(
                ("pulse", busy as u64),
                Animation::new(Duration::from_millis(period)).repeat().with_easing(pulsating_between(0.35, 1.)),
                |d, t| d.opacity(t),
            )
            .into_any_element()
        } else {
            dot.into_any_element()
        };
        // The Discord icon: grey, white on hover or with the keyboard on it; opens the invite.
        let discord = div()
            .id("discord")
            .group("discord-g")
            .h(px(40.))
            .px(px(8.))
            .mr(px(10.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(
                svg()
                    .path("discord.svg")
                    .w(px(30.))
                    .h(px(22.5))
                    .text_color(c(if self.kb_is("discord") { TEXT } else { MUTED }))
                    .group_hover("discord-g", |s| s.text_color(c(TEXT))),
            );
        let discord = self.nav("discord", discord, cx, |_, _, cx| cx.open_url(DISCORD_URL));
        let discord = Self::tipped("discord", tr("Join the SCC Mods Discord."), discord, cx);
        let idle = !busy;
        let mut buttons = div().flex().mirror().items_center().gap(px(6.));
        if self.running {
            buttons = buttons
                .child(self.icon_button("restart", "restart.svg", tr("Restart the game."), idle, false, cx, |t, _, cx| t.restart(cx)))
                .child(self.icon_button("stop", "stop.svg", tr("Close the game."), idle, true, cx, |t, _, cx| t.stop(cx)));
        } else {
            buttons = buttons.child(self.icon_button("launch", "play.svg", tr("Launch the game."), idle, true, cx, |t, _, cx| t.launch(cx)));
        }
        let buttons = match self.fx("game") {
            Some(n) => buttons.with_animation(("swap", n), anim(), |d, t| d.opacity(t).relative().left(px(lerp(10., 0., t)))).into_any_element(),
            None => buttons.into_any_element(),
        };
        // The dots are as tall as the title's capitals (Zekton's are 803/1024 of the size; the font
        // claims more) and level with them: on the title's baseline, which is where GPUI puts it,
        // from the line's own ascent and descent centred in the line height.
        const SIZE: f32 = 58.;
        const LINE: f32 = 62.;
        let title = tr("MOD MANAGER");
        let run = gpui::TextRun {
            len: title.len(),
            font: gpui::font(self.font.clone()),
            color: c(TEXT),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().layout_line(title, px(SIZE), &[run], None);
        let (ascent, descent) = (f32::from(line.ascent), f32::from(line.descent));
        let cap = SIZE * 803. / 1024.;
        // Measured on screen the dots' centre sits ~0.9 px below the capitals' centre: 1 px up.
        let cap_top = ((LINE - ascent - descent) / 2. + ascent - cap - 1.).max(0.);
        div()
            .flex()
            .mirror()
            .items_end()
            .justify_between()
            .pt(px(22.))
            .pb(px(14.))
            .child(
                div()
                    .flex()
                    .mirror()
                    .items_center()
                    .gap(px(18.))
                    .child(div().h(px(LINE)).pt(px(cap_top)).child(Self::logo(cap)))
                    .child(div().text_size(px(SIZE)).line_height(px(LINE)).child(title)),
            )
            .child(
                div()
                    .h(px(40.))
                    .flex()
                    .mirror()
                    .items_center()
                    .child(discord)
                    .when(!self.need_game, |d| d.child(dot).child(buttons)),
            )
    }

    /// The mod's on / off checkbox at the left of its row.
    fn checkbox(&self, i: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.mods[i];
        let on = m.on();
        let lock = self.mod_lock(i);
        let group = SharedString::from(format!("chk-g{i}"));
        let bx = self.mark(&group, &format!("chk{}", m.name), on, false, self.kb_is(&format!("mod-{i}")));
        let hit = div()
            .id(("chk", i))
            .group(group)
            .relative()
            .h_full()
            .pl(px(10.))
            .pr(px(10.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .when(lock.is_some() || self.operation_busy(), |d| d.opacity(0.4))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, Self::press(cx, move |this, _, _| this.toggle_mod(i)))
            .child(bx);
        Self::tipped(SharedString::from(format!("chk-{i}")), lock.unwrap_or(""), hit, cx)
    }

    /// A list title, cut with an ellipsis when it doesn't fit (true if cut). GPUI's own
    /// `truncate` measures a flex item before its width is known and keeps that, so the title is
    /// cut here to the width its box had last frame (a guess the first time).
    fn list_title(&self, name: &str, title: &str, server: bool, experimental: bool, cx: &App) -> (AnyElement, bool) {
        let guess = TAB_W - 52. - if server { 60. } else { 0. } - if experimental { 110. } else { 0. };
        let w = TITLE_W.with(|t| t.borrow().get(name).copied()).unwrap_or(guess);
        let font = gpui::font(self.font.clone());
        let mut runs = vec![gpui::TextRun { len: title.len(), font: font.clone(), color: c(TEXT), background_color: None, underline: None, strikethrough: None }];
        let shown = cx.text_system().line_wrapper(font, px(20.)).truncate_line(SharedString::from(title.to_string()), px(w), "\u{2026}", &mut runs);
        let cut = shown != title;
        let name = name.to_string();
        let probe = canvas(
            move |b, window, _| {
                let now = f32::from(b.size.width);
                let old = TITLE_W.with(|t| t.borrow_mut().insert(name, now));
                if old.is_none_or(|o| (o - now).abs() > 0.5) {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let el = div().relative().flex_1().min_w_0().h_full().flex().items_center().overflow_hidden().whitespace_nowrap().child(probe).child(shown);
        (el.into_any_element(), cut)
    }

    fn mod_row(&self, i: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.mods[i];
        let selected = self.selected == Some(i) && !self.live.open && !self.dl.open && !self.saves_open && !self.prof.open;
        let key = SharedString::from(format!("mod-{i}"));
        let (title, cut) = self.list_title(&m.name, &m.title, m.server, m.experimental, cx);
        let name = div()
            .id(("mod-name", i))
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .pr(px(8.))
            .flex()
            .mirror()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .when(!m.on(), |d| d.text_color(c(DIM)))
            .on_mouse_down(MouseButton::Left, Self::press(cx, move |this, _, _| this.select(i)))
            .child(title)
            .children(self.guard_tag(i, cx))
            .when(m.server, |d| d.child(Self::coop_tag(("coop", i), cx)))
            .when(m.experimental, |d| d.child(Self::experimental_tag(("experimental", i), cx)));
        // A title cut short shows in full in the tooltip.
        let tip = match (cut, m.tip.is_empty()) {
            (false, _) => m.tip,
            (true, true) => schema::intern(&m.title),
            (true, false) => schema::intern(&format!("{}\n{}", m.title, m.tip)),
        };
        let name = Self::tipped(SharedString::from(format!("mod-name-{i}")), tip, name, cx);
        let el = div()
            .id(("mod", i))
            .relative()
            .h(px(TAB_H))
            .flex()
            .mirror()
            .flex_shrink_0()
            .items_center()
            .text_size(px(20.))
            .child(self.row_bg(&key, selected))
            .child(self.checkbox(i, cx))
            .child(name);
        let acts = super::nav::Acts {
            press: Some(Rc::new(move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.select(i);
                this.side(1, window, cx);
            })),
            space: Some(Rc::new(move |this: &mut Self, _: &mut Window, _: &mut Context<Self>| this.toggle_mod(i))),
            ..Default::default()
        };
        let el = self.nav_keys(key.clone(), el, cx, acts);
        self.hov(key, "", el, cx)
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div().w_full().flex().flex_col().gap(px(3.)).pr(px(6.)).on_scroll_wheel(cx.listener(
            |this, ev: &ScrollWheelEvent, window, cx| {
                this.mouse_back();
                // Only a new glide or a tip going away needs a frame: a running glide draws itself.
                let draw = this.list_scroll.wheel(ev, window) | !this.tips.is_empty();
                this.tips.clear();
                cx.stop_propagation();
                if draw {
                    cx.notify();
                }
            },
        ));
        let mut any = false;
        for i in (0..self.mods.len()).filter(|&i| self.mod_shown(i)) {
            let key = SharedString::from(format!("mod:{}", self.mods[i].name));
            content = content.child(self.cull.block(&self.list_scroll, key, self.selected == Some(i), || self.mod_row(i, cx).into_any_element()));
            any = true;
        }
        if !any && self.searching() {
            content = content.child(div().px(px(10.)).py(px(6.)).text_size(px(18.)).text_color(c(MUTED)).child(tr("NO MATCH")));
        }
        let mut col = div().w(px(LIST_W)).flex_shrink_0().h_full().flex().flex_col();
        if !self.mods.is_empty() {
            col = col.child(div().pr(px(6.)).mb(px(8.)).child(self.search_box(cx)));
        }
        // The profile, MOD MENU (live settings of every mod), the divider, the mods, then downloads and saves.
        if !self.mods.is_empty() {
            col = col
                .child(div().pr(px(6.)).mb(px(3.)).child(self.profile_row(cx)))
                .child(div().pr(px(6.)).child(self.live_row(cx)))
                .child(div().h(px(2.)).my(px(8.)).mr(px(6.)).flex_shrink_0().bg(c(FIELD_BORDER)));
        }
        col.child(div().id("mod-list").flex_1().min_h(px(0.)).overflow_y_scroll().track_scroll(&self.list_scroll.handle).child(content))
            .child(div().flex().mirror().gap(px(6.)).mt(px(8.)).pr(px(6.)).child(self.plus_row(cx)).child(self.saves_row(cx)).child(self.lang_row(cx)))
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

    /// Room after a field for its unit, so fields line up.
    fn unit_col(unit: &'static str) -> impl IntoElement {
        div().w(px(70.)).flex_shrink_0().text_size(px(16.)).text_color(c(MUTED)).child(unit)
    }

    pub(super) fn value_field(&self, idx: usize, rule: &Rule, value: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let editing = self.edit.as_ref().filter(|e| e.idx == idx);
        let mut word = false;
        let kb = editing.is_none() && self.kb_is(&format!("v:{idx}"));
        let mut field = Self::field_box(("val", idx), editing.is_some())
            .cursor_text()
            .when(kb, |d| d.border_color(c(LINE)))
            .when(editing.is_none(), |d| d.hover(|s| s.border_color(c(MUTED))))
            .on_mouse_down(
                MouseButton::Left,
                Self::press(cx, move |this, window, cx| {
                    this.menu = None;
                    match this.edit.as_mut().filter(|e| e.idx == idx) {
                        Some(e) => e.t.anchor = None, // already typing: a click drops the selection
                        None => this.begin_edit(idx, window, cx),
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    let fresh = !this.edit.as_ref().is_some_and(|e| e.idx == idx);
                    this.begin_edit(idx, window, cx);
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
        let acts = super::nav::Acts {
            press: Some(Rc::new(move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.begin_edit(idx, window, cx);
                if let Some(e) = this.edit.as_mut() {
                    e.t.select_all();
                }
            })),
            typed: Some(idx),
            ..Default::default()
        };
        let field = self.nav_keys(format!("v:{idx}"), field, cx, acts);
        // No unit after a word such as DEFAULT or NEVER.
        let unit = if word { "" } else { rule.unit };
        div().flex_1().min_w(px(0.)).flex().mirror().items_center().gap(px(10.)).child(field).child(Self::unit_col(unit))
    }

    /// Click to bind; a small x inside the field (on hover) unbinds.
    fn key_field(&self, idx: usize, value: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let waiting = self.capture.as_ref().is_some_and(|k| k.idx == idx);
        let v = value.trim();
        let unbound = v.is_empty() || v == "0" || v.eq_ignore_ascii_case("none");
        let (label, dim) = if waiting {
            (tr("PRESS A KEY").to_string(), true)
        } else if unbound {
            (tr("UNBOUND").to_string(), true)
        } else {
            (keys::label(v), false)
        };
        let group = SharedString::from(format!("key-{idx}"));
        let clear = div()
            .id(("unbind", idx))
            .absolute()
            .right(px(4.))
            .top_0()
            .bottom_0()
            .w(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .opacity(0.)
            .group_hover(group.clone(), |s| s.opacity(1.))
            .cursor_pointer()
            .text_color(c(MUTED))
            .hover(|s| s.text_color(c(TEXT)))
            .on_mouse_down(
                MouseButton::Left,
                Self::press(cx, move |this, _, _| {
                    this.capture = None;
                    this.commit_edit();
                    this.write_value(idx, "None".to_string());
                }),
            )
            .child(svg().path("cross.svg").size(px(14.)).text_color(c(MUTED)));
        let clear = Self::tipped(SharedString::from(format!("unbind-{idx}")), tr("Unbind this key."), clear, cx);
        let clash = if waiting || unbound { None } else { self.key_clash(idx) };
        let field = Self::field_box(("key", idx), waiting)
            .group(group)
            .relative()
            .cursor_pointer()
            .when(clash.is_some(), |d| d.border_color(c(ERROR)))
            .when(!waiting && self.kb_is(&format!("k:{idx}")), |d| d.border_color(c(LINE)))
            .when(!waiting, |d| d.hover(|s| s.border_color(c(MUTED))))
            .on_mouse_down(MouseButton::Left, Self::press(cx, move |this, _, cx| this.start_capture(idx, cx)))
            .child(div().when(dim, |d| d.text_color(c(MUTED))).child(label))
            .when(!unbound && !waiting, |d| d.child(clear));
        let acts = super::nav::Acts {
            press: Some(Rc::new(move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| this.start_capture(idx, cx))),
            clear: Some(Rc::new(move |this: &mut Self, _: &mut Window, _: &mut Context<Self>| {
                this.capture = None;
                this.commit_edit();
                this.write_value(idx, "None".to_string());
            })),
            ..Default::default()
        };
        let field = self.nav_keys(format!("k:{idx}"), field, cx, acts);
        div().flex_1().min_w(px(0.)).flex().mirror().items_center().gap(px(10.)).child(field).child(Self::unit_col(""))
    }

    /// One option of a choice: the game's radio button and its label.
    /// `side`: the whole set when the options sit side by side (Left / Right move along them).
    fn option_chip(
        &self,
        idx: usize,
        value: &'static str,
        label: &'static str,
        on: bool,
        side: Option<&'static [(&'static str, &'static str)]>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = SharedString::from(format!("opt-{idx}-{value}"));
        let key = format!("o:{idx}:{value}");
        let lit = self.kb_is(&key);
        let chip = div()
            .id(id.clone())
            .group(id.clone())
            .pr(px(18.))
            .h(px(32.))
            .flex()
            .mirror()
            .flex_shrink_0()
            .items_center()
            .gap(px(10.))
            .text_size(px(17.))
            .cursor_pointer()
            .when(!on && !lit, |d| d.text_color(c(MUTED)).hover(|s| s.text_color(c(TEXT))))
            .on_mouse_down(MouseButton::Left, Self::press(cx, move |this, _, _| this.pick_choice(idx, value)))
            .child(self.mark(&id, &format!("radio{idx}"), on, true, lit))
            .child(label);
        let press: super::nav::Act = Rc::new(move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.pick_choice(idx, value);
            if side.is_none() {
                this.focus_key(&format!("c:{idx}"), window, cx);
            }
        });
        let adjust: Option<super::nav::Adjust> = side.map(|opts| {
            Rc::new(move |this: &mut Self, dir: i32, window: &mut Window, cx: &mut Context<Self>| {
                let Some(at) = opts.iter().position(|(o, _)| *o == value) else { return };
                let to = (at as i32 + dir).clamp(0, opts.len() as i32 - 1) as usize;
                let next = opts[to].0;
                if next != value {
                    this.pick_choice(idx, next);
                    this.focus_key(&format!("o:{idx}:{next}"), window, cx);
                }
            }) as super::nav::Adjust
        });
        self.nav_keys(key, chip, cx, super::nav::Acts { press: Some(press), adjust, ..Default::default() })
    }

    /// Up to three options sit side by side; longer lists open below the row.
    fn choice_field(&self, idx: usize, rule: &Rule, opts: &'static [(&'static str, &'static str)], value: &str, cx: &mut Context<Self>) -> AnyElement {
        let v = value.trim();
        if opts.len() <= 3 {
            let mut row = div().flex_1().flex().mirror().flex_wrap();
            for &(o, l) in opts {
                row = row.child(self.option_chip(idx, o, l, o.eq_ignore_ascii_case(v), Some(opts), cx));
            }
            return row.into_any_element();
        }
        let open = self.open_choice == Some(idx);
        let (text, _) = schema::shown_value(rule, value);
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .mirror()
            .items_center()
            .gap(px(10.))
            .child(
                self.nav(
                    format!("c:{idx}"),
                    Self::field_box(("choice", idx), open)
                        .cursor_pointer()
                        .when(!open && self.kb_is(&format!("c:{idx}")), |d| d.border_color(c(LINE)))
                        .when(!open, |d| d.hover(|s| s.border_color(c(MUTED))))
                        .mirror()
                        .justify_between()
                        .child(div().min_w_0().truncate().child(text))
                        .child(self.chevron(&format!("choice{idx}"), open, 0., 180., 16., MUTED)),
                    cx,
                    move |this, _, _| {
                        this.commit_edit();
                        this.capture = None;
                        this.open_choice = if this.open_choice == Some(idx) { None } else { Some(idx) };
                        this.kick(format!("choice{idx}"));
                    },
                ),
            )
            .child(Self::unit_col(""))
            .into_any_element()
    }

    pub(super) fn option_list(&self, idx: usize, opts: &'static [(&'static str, &'static str)], value: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let v = value.trim();
        // Same columns as the row above, so the options line up under the field.
        let mut grid = div().relative().flex().mirror().gap(px(14.)).flex_shrink_0().px(px(10.)).pb(px(8.)).mb(px(3.)).child(self.wide_bg());
        grid = grid.child(div().w(relative(0.42)).flex_shrink_0());
        let mut chips = div().flex_1().min_w(px(0.)).flex().flex_col();
        for &(o, l) in opts {
            chips = chips.child(self.option_chip(idx, o, l, o.eq_ignore_ascii_case(v), None, cx));
        }
        self.fade_in(&format!("choice{idx}"), grid.child(chips).child(div().w(px(66.)).flex_shrink_0()))
    }

    /// An on / off setting: the game's checkbox.
    fn switch_box(&self, idx: usize, on: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let group = SharedString::from(format!("tog-g{idx}"));
        let key = format!("t:{idx}");
        let lit = self.kb_is(&key);
        let el = div()
            .id(("tog", idx))
            .group(group.clone())
            .h(px(32.))
            .pr(px(24.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .cursor_pointer()
            .child(self.mark(&group, &format!("tog{idx}"), on, false, lit));
        self.nav(key, el, cx, move |this, _, _| this.toggle_value(idx))
    }

    fn section_header(title: String, first: bool) -> impl IntoElement {
        div()
            .flex_shrink_0()
            .when(!first, |d| d.mt(px(14.)))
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
            Ctl::Switch => self.switch_box(id, value.trim() == "1", cx).into_any_element(),
            Ctl::Key => self.key_field(id, value, cx).into_any_element(),
            Ctl::Choice(opts) => self.choice_field(id, rule, opts, value, cx),
            _ if rule.range.is_some() => self.slider_field(id, rule, value, cx),
            _ => self.value_field(id, rule, value, cx).into_any_element(),
        }
    }

    /// Adds `rows` (grouped by section, see `schema::rows`) to `panel`, with section headers when
    /// `headers`. Drawn in culled blocks of a few rows: only what is near the view is built.
    fn add_rows(&self, mut panel: gpui::Div, rows: &[&(usize, Rule)], headers: bool, part: &str, cx: &mut Context<Self>) -> gpui::Div {
        const CHUNK: usize = 16;
        let Some(ini) = &self.ini else { return panel };
        let stem = self.selected.map(|i| self.mods[i].name.as_str()).unwrap_or("");
        // Where rows sit changes with the mod, the search and the language.
        let layout = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (stem, &self.search.words, crate::i18n::current()).hash(&mut h);
            h.finish()
        };
        // A first section titled like the mod itself (BLOOM in BLOOM) or with a name that says
        // nothing (MAIN, GENERAL...) gets no header: its rows are simply the mod's own.
        let mod_title = self.selected.map(|i| self.mods[i].title.as_str()).unwrap_or("");
        let says_nothing = |sec: &str| {
            let t = schema::section_title(stem, ini, sec);
            t.eq_ignore_ascii_case(mod_title)
                || t == tr("GENERAL")
                || ["", "main", "general", "options", "settings", "config"].iter().any(|g| sec.eq_ignore_ascii_case(g))
        };
        // (row, starts a section: is it the first one)
        let mut items: Vec<(&(usize, Rule), Option<bool>)> = Vec::with_capacity(rows.len());
        let mut last: Option<&str> = None;
        for &r in rows {
            let sec = ini.entries[r.0].section.as_str();
            let head = (headers && last != Some(sec)).then_some(last.is_none()).filter(|&first| !(first && says_nothing(sec)));
            last = Some(sec);
            items.push((r, head));
        }
        for (n, chunk) in items.chunks(CHUNK).enumerate() {
            let busy = |i: usize| {
                self.kb_row(i) || self.open_choice == Some(i) || self.edit.as_ref().is_some_and(|e| e.idx == i) || self.capture.as_ref().is_some_and(|k| k.idx == i)
            };
            let keep = chunk.iter().any(|((i, _), _)| busy(*i));
            let est: f32 = chunk.iter().map(|(_, h)| if h.is_some() { 115. } else { 47. }).sum();
            let key = SharedString::from(format!("set-{part}{n}"));
            panel = panel.child(self.cull.block_est(&self.page_scroll, key, layout, est, keep, || {
                let mut block = div().flex().flex_col();
                for &(&(idx, rule), head) in chunk {
                    let e = &ini.entries[idx];
                    if let Some(first) = head {
                        block = block.child(Self::section_header(schema::section_title(stem, ini, &e.section), first));
                    }
                    let value = self.value_control(idx, &rule, &e.value, cx);
                    let label = div().w(relative(0.42)).flex_shrink_0().min_w_0().truncate().text_size(px(19.)).child(schema::label(&rule, e));
                    let row = div()
                        .id(("row", idx))
                        .relative()
                        .flex()
                        .mirror()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(14.))
                        .px(px(10.))
                        .py(px(6.))
                        .mb(px(3.))
                        .child(self.row_wide(idx))
                        .child(label)
                        .child(div().flex_1().min_w(px(0.)).flex().mirror().child(value));
                    block = block.child(Self::tipped(SharedString::from(format!("row-{idx}")), self.row_tip(idx, &rule), row, cx));
                    if let (Ctl::Choice(opts), true) = (rule.ctl, self.open_choice == Some(idx)) {
                        block = block.child(self.option_list(idx, opts, &e.value, cx));
                    }
                }
                block.into_any_element()
            }));
        }
        panel
    }

    /// A page's scrolling column (wheel eases through `page_scroll`).
    pub(super) fn page(&self, id: &'static str, cx: &mut Context<Self>) -> (gpui::Stateful<gpui::Div>, gpui::Div) {
        let panel = div().w_full().min_h_full().flex().flex_col().on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, window, cx| {
            this.mouse_back();
            // Only a new glide or a tip going away needs a frame: a running glide draws itself.
            let draw = this.page_scroll.wheel(ev, window) | !this.tips.is_empty();
            this.tips.clear();
            cx.stop_propagation();
            if draw {
                cx.notify();
            }
        }));
        let outer = div().id(id).flex_1().min_w(px(0.)).h_full().overflow_y_scroll().track_scroll(&self.page_scroll.handle);
        let outer = if crate::i18n::rtl() { outer.pr(px(18.)) } else { outer.pl(px(18.)) };
        (outer, panel)
    }

    /// The selected mod's settings: no title (the list shows which mod), sections only when
    /// there are several, the rest under ADVANCED.
    fn render_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (outer, mut panel) = self.page("settings", cx);
        if self.mods.is_empty() {
            return outer.child(panel.child(div().text_size(px(18.)).text_color(c(MUTED)).child(tr("NO MODS YET: PRESS + TO DOWNLOAD SOME"))));
        }
        if self.selected.is_none() {
            return outer.child(panel);
        }
        if let Some(err) = &self.ini_error {
            return outer.child(panel.child(div().text_color(c(ERROR)).child(err.clone())));
        }
        if let Some(row) = self.preset_row(cx) {
            panel = panel.child(row);
        }
        let (basic, advanced): (Vec<&(usize, Rule)>, Vec<_>) = self.rows.iter().partition(|(_, r)| r.vis != Vis::Advanced);
        // More than one section (rows come grouped by section).
        let headers = |rows: &[&(usize, Rule)]| {
            self.ini.as_ref().is_some_and(|ini| rows.windows(2).any(|w| ini.entries[w[0].0].section != ini.entries[w[1].0].section))
        };
        if self.rows.is_empty() {
            panel = panel.child(div().text_size(px(18.)).text_color(c(MUTED)).child(tr("NO OTHER SETTINGS")));
        } else if basic.is_empty() || self.searching() {
            // Nothing but advanced settings, or a search: no point hiding them behind a fold.
            let found = match (self.selected, &self.ini) {
                (Some(mi), Some(ini)) if self.searching() => self.rows_shown(mi, ini, &self.rows),
                _ => Vec::new(),
            };
            let all: Vec<&(usize, Rule)> = if self.searching() { found.iter().collect() } else { self.rows.iter().collect() };
            panel = self.add_rows(panel, &all, headers(&all), "all", cx);
        } else {
            panel = self.add_rows(panel, &basic, headers(&basic), "basic", cx);
            if !advanced.is_empty() {
                let open = self.show_advanced;
                let fold = div()
                    .id("advanced")
                    .mt(px(18.))
                    .px(px(10.))
                    .h(px(36.))
                    .flex()
                    .mirror()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .text_size(px(20.))
                    .cursor_pointer()
                    .text_color(c(if open { TEXT } else { MUTED }))
                    .border_b_1()
                    .border_color(c(if open { LINE } else { FIELD_BORDER }))
                    .when(self.kb_is("advanced"), |d| d.text_color(c(TEXT)))
                    .hover(|s| s.text_color(c(TEXT)))
                    .child(tr("ADVANCED"))
                    .child(self.chevron("adv", open, -90., 0., 18., if open { TEXT } else { MUTED }));
                let fold = self.nav("advanced", fold, cx, |this, _, _| {
                    this.show_advanced = !this.show_advanced;
                    this.kick("adv");
                });
                panel = panel.child(Self::tipped("advanced", tr("Fine-tuning. Most players can leave these alone."), fold, cx));
                if open {
                    let rows = self.add_rows(div().flex().flex_col().pt(px(8.)), &advanced, headers(&advanced), "adv", cx);
                    panel = panel.child(self.fade_in("adv", rows));
                }
            }
        }
        outer.child(panel.child(div().h(px(24.)).flex_shrink_0()))
    }

    /// First run: the game isn't where it was expected.
    fn render_find_game(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pick = self.action_button("pick-game", tr("PICK FOLDER").into(), true, true, cx, |this, _, cx| this.pick_game(cx));
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(18.))
            .child(div().text_size(px(38.)).child(tr("WHERE IS THE GAME?")))
            // Said up front, not in a tooltip: a first-time user doesn't know what to pick.
            .child(
                div()
                    .max_w(px(560.))
                    .text_size(px(17.))
                    .text_color(c(MUTED))
                    .text_center()
                    .child(tr("Pick the folder Splinter Cell: Conviction is installed in.")),
            )
            .child(pick)
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let fp = div()
            .id("fingerprint")
            .flex()
            .mirror()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.))
            .child(div().text_size(px(12.)).text_color(c(DIM)).child(tr("CO-OP CODE")))
            .child(div().font_family("Consolas").text_size(px(12.)).text_color(c(MUTED)).child(self.fp_text.clone()));
        let msg = div().truncate().text_size(px(16.)).text_color(c(if self.status_err { ERROR } else { MUTED })).child(self.status.clone());
        let msg = match (self.status_fading, self.fx("status-out"), self.fx("status")) {
            (true, Some(n), _) => Some(msg.with_animation(("note-out", n), anim(), |d, t| d.opacity(1. - t)).into_any_element()),
            (true, None, _) => None,
            (false, _, Some(n)) => Some(msg.with_animation(("note-in", n), anim(), |d, t| d.opacity(t)).into_any_element()),
            (false, _, None) => Some(msg.into_any_element()),
        };
        let copy = self.action_button("copy-logs", tr("COPY LOGS").into(), !self.copying_logs, false, cx, |this, _, cx| this.copy_logs(cx));
        let copy = Self::tipped("copy-logs", tr("Copy recent mod and crash logs for troubleshooting."), copy, cx);
        div()
            .h(px(36.))
            .flex()
            .mirror()
            .items_center()
            .gap(px(16.))
            .when(!self.need_game, |d| d.child(Self::tipped("fingerprint", tr("Same code on both PCs = same game version and mods."), fp, cx)))
            .child(div().flex_1().min_w_0().overflow_hidden().children(msg))
            .child(copy)
    }

    fn render_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.menu.as_ref()?.at;
        let e = self.edit.as_ref()?;
        let has_sel = e.t.selection().is_some();
        let can_paste = cx.read_from_clipboard().and_then(|c| c.text()).is_some_and(|t| !t.is_empty());
        let items: [(&'static str, bool, Press); 3] = [
            (tr("CUT"), has_sel, Box::new(|t, _, cx| t.cut(cx))),
            (tr("COPY"), has_sel, Box::new(|t, _, cx| t.copy(cx))),
            (tr("PASTE"), can_paste, Box::new(|t, _, cx| t.paste(cx))),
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

    fn render_tip(&mut self, window: &Window) -> Option<AnyElement> {
        let (_, text, mono) = self.tips.last()?.clone();
        if !window.is_window_active() || self.menu.is_some() || self.tip_since.elapsed() < TIP_DELAY {
            return None;
        }
        let at = *self.tip_at.get_or_insert(self.mouse + point(px(14.), px(22.)));
        let tip = div()
            .max_w(px(380.))
            .px(px(10.))
            .py(px(6.))
            .bg(c(0x141416))
            .border_1()
            .border_color(c(FIELD_BORDER))
            .text_color(c(TEXT))
            .text_size(px(16.))
            .map(|d| if mono { d.max_w(px(640.)).text_size(px(14.)).font_family("Consolas") } else { d.font_family(self.font.clone()) })
            .child(text);
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(tip)).with_priority(2).into_any_element())
    }

    /// The page right of the list, faded in after each switch.
    fn render_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = if self.prof.open {
            self.render_profiles(cx).into_any_element()
        } else if self.saves_open {
            self.render_saves(cx).into_any_element()
        } else if self.dl.open {
            self.render_downloads(cx).into_any_element()
        } else if self.live.open {
            self.render_live(cx).into_any_element()
        } else {
            self.render_settings(cx).into_any_element()
        };
        let area = self.nav_area("#page", div().id("page-area").flex_1().min_w(px(0.)).h_full().flex().child(page), cx);
        if super::nav::still() {
            return area.into_any_element();
        }
        area.with_animation(("page", self.page_gen), Animation::new(Duration::from_millis(140)).with_easing(ease_out), |d, t| d.opacity(t))
            .into_any_element()
    }
}

impl Render for ModManager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let built = Instant::now();
        self.cull.frame();
        self.nav_frame(window, cx);
        let scale = window.scale_factor();
        let rtl = crate::i18n::rtl();
        if self.fades.as_ref().is_none_or(|f| f.scale != scale || f.rtl != rtl) {
            self.fades = Some(super::view::Fades::new(scale, rtl));
        }
        // Scrolling moves on every `d`-th refresh (the pacer's), placed at the vblank it shows at.
        let f = super::frame::Frame::next(scale);
        let moving = self.list_scroll.tick(f) | self.page_scroll.tick(f) | self.dl.list_scroll.tick(f) | self.dl.page_scroll.tick(f);
        if moving {
            self.nav.rescan = 2;
            self.pace.next(window, cx.entity_id(), built, f.period);
        }
        let menu = self.render_menu(cx);
        let lang_menu = self.render_lang_menu(cx);
        let tip = self.render_tip(window);
        let body = if self.need_game {
            div().flex().flex_1().min_h(px(0.)).child(self.render_find_game(cx))
        } else {
            div().flex().mirror().flex_1().min_h(px(0.)).py(px(14.)).child(self.render_list(cx)).child(self.render_page(cx))
        };
        let root = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if ev.position != this.mouse && this.nav.keyboard {
                    this.mouse_back();
                    cx.notify();
                }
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
                    this.lang.open = false;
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
            .when(crate::i18n::rtl(), |d| d.text_right())
            .child(self.render_header(window, cx))
            .child(Self::hline())
            .child(body)
            .child(Self::hline())
            .child(self.render_footer(cx))
            .children(menu)
            .children(lang_menu)
            .children(tip);
        self.frame_stats.record(f, moving, built.elapsed(), self.pace.d());
        root
    }
}
