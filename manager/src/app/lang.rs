//! Language: the flag button under the mod list and the list it opens. The choice is kept in
//! SCCModManager.ini ([Manager] Language; none = Windows' language) and copied to
//! `<system>\.sccmodmanager\language` for the mods' own text.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

use gpui::{anchored, canvas, deferred, div, img, point, prelude::*, px, AnyElement, Bounds, Context, Corner, Image, ImageFormat, MouseButton, MouseDownEvent, Pixels, SharedString};

use super::view::{c, FIELD_BORDER, LINE, MUTED, RED, TAB_H, TEXT};
use super::ModManager;
use crate::i18n::{self, tr};

include!(concat!(env!("OUT_DIR"), "/flags.rs"));

/// Language picker state.
#[derive(Default)]
pub(super) struct LangMenu {
    pub open: bool,
    /// Where the flag button was last drawn (the list opens above it).
    at: Rc<Cell<Bounds<Pixels>>>,
}

/// The flag of language `i` as an SVG image `px_h` device pixels high. gpui rasterizes an SVG at
/// its own size and scales the bitmap, so each size gets its own copy sized to match (sharp at any
/// DPI instead of a 640x480 bitmap shrunk without filtering).
fn flag(i: usize, px_h: u32) -> Arc<Image> {
    static SVGS: OnceLock<Vec<String>> = OnceLock::new();
    static SIZED: OnceLock<Mutex<HashMap<(usize, u32), Arc<Image>>>> = OnceLock::new();
    let svgs = SVGS.get_or_init(|| {
        i18n::FLAGS
            .iter()
            .map(|name| {
                use std::io::Read;
                let packed = FLAGS.iter().find(|(n, _)| n == name).map(|(_, b)| *b).unwrap_or(&[]);
                let mut svg = String::new();
                let _ = flate2::read::DeflateDecoder::new(packed).read_to_string(&mut svg);
                swap_red_blue(&svg)
            })
            .collect()
    });
    let i = i.min(svgs.len() - 1);
    let mut sized = SIZED.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    sized
        .entry((i, px_h))
        .or_insert_with(|| {
            let sized = svgs[i].replacen("<svg ", &format!("<svg width=\"{}\" height=\"{px_h}\" ", (px_h * 4).div_ceil(3)), 1);
            Arc::new(Image::from_bytes(ImageFormat::Svg, sized.into_bytes()))
        })
        .clone()
}

/// gpui hands an SVG's RGBA pixels on as if they were BGRA (its PNG path swaps, the SVG path
/// doesn't), so the colours are swapped in the source first.
fn swap_red_blue(svg: &str) -> String {
    let svg = svg.replace("\"red\"", "\"#f00\"").replace("\"gold\"", "\"#ffd700\"");
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg.as_str();
    while let Some(at) = rest.find('#') {
        out.push_str(&rest[..=at]);
        rest = &rest[at + 1..];
        let n = rest.bytes().take_while(u8::is_ascii_hexdigit).count();
        let h = &rest[..n];
        match n {
            3 => out.extend([&h[2..3], &h[1..2], &h[0..1]]),
            6 => out.extend([&h[4..6], &h[2..4], &h[0..2]]),
            _ => out.push_str(h),
        }
        rest = &rest[n..];
    }
    out.push_str(rest);
    out
}

/// A 4:3 flag `h` px high (inside a 1 px border) at display `scale`.
fn flag_img(i: usize, h: f32, scale: f32) -> impl IntoElement {
    let inner = h - 2.;
    let px_h = (inner * scale).round().max(1.) as u32;
    div()
        .flex_shrink_0()
        .w(px(inner * 4. / 3. + 2.))
        .h(px(h))
        .border_1()
        .border_color(c(FIELD_BORDER))
        .child(img(flag(i, px_h)).size_full())
}

/// The saved choice (None = Windows' language).
pub(crate) fn saved() -> Option<usize> {
    let f = crate::ini::IniFile::load_utf8(&super::picker::settings_path()?).ok()?;
    f.get("Manager", "Language").and_then(i18n::from_code)
}

/// Sets the language at start-up.
pub(crate) fn startup() {
    i18n::set(saved().unwrap_or_else(i18n::system));
}

/// Tells the mods the language: `<system>\.sccmodmanager\language` holds its code, or is removed
/// when the manager follows Windows (the mods then ask Windows themselves).
pub(super) fn tell_mods(system: &std::path::Path, choice: Option<usize>) -> std::io::Result<()> {
    let f = system.join(crate::install::STATE_DIR).join("language");
    match choice {
        Some(l) => {
            std::fs::create_dir_all(f.parent().unwrap_or(system))?;
            std::fs::write(&f, i18n::CODES[l])
        }
        None => match std::fs::remove_file(&f) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

impl ModManager {
    /// Display scale as of the last frame.
    fn scale(&self) -> f32 {
        self.fades.as_ref().map_or(1., |f| f.scale)
    }

    /// The flag button next to SAVES.
    pub(super) fn lang_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.lang.open;
        let at = self.lang.at.clone();
        let probe = canvas(move |b, _, _| at.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full();
        let el = div()
            .id("lang-open")
            .relative()
            .px(px(12.))
            .h(px(TAB_H))
            .flex()
            .flex_shrink_0()
            .items_center()
            .cursor_pointer()
            .border_1()
            .border_color(c(if open { RED } else if self.kb_is("lang-open") { LINE } else { FIELD_BORDER }))
            .hover(|s| s.border_color(c(LINE)))
            .child(probe)
            .child(flag_img(i18n::current(), 15., self.scale()));
        let el = self.nav("lang-open", el, cx, |this, _, _| this.lang.open = !this.lang.open);
        Self::tipped("lang-open", tr("Language."), el, cx)
    }

    /// The list of languages, above the flag button.
    pub(super) fn render_lang_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.lang.open {
            return None;
        }
        let chosen = saved();
        let system = i18n::system();
        let mut list = div()
            .id("lang-menu")
            .w(px(300.))
            .py(px(4.))
            .flex()
            .flex_col()
            .bg(c(0x141416))
            .border_1()
            .border_color(c(FIELD_BORDER))
            .font_family(self.font.clone())
            .text_color(c(TEXT))
            .text_size(px(17.))
            .when(i18n::rtl(), |d| d.text_right())
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()));
        let rows = std::iter::once(None).chain((0..i18n::COUNT).map(Some));
        for choice in rows {
            let (fl, name): (usize, SharedString) = match choice {
                None => (system, tr("SYSTEM").into()),
                Some(l) if i18n::is_rtl(l) => (l, i18n::bidi::visual(i18n::NAMES[l]).into()),
                Some(l) => (l, i18n::NAMES[l].into()),
            };
            let on = chosen == choice;
            let key = SharedString::from(format!("lang-{}", choice.map_or("sys", |l| i18n::CODES[l])));
            let group = key.clone();
            let row = div()
                .id(key.clone())
                .group(group.clone())
                .h(px(32.))
                .px(px(12.))
                .flex()
                .when(i18n::rtl(), |d| d.flex_row_reverse())
                .items_center()
                .gap(px(10.))
                .cursor_pointer()
                .when(!on && !self.kb_is(&key), |d| d.text_color(c(MUTED)).hover(|s| s.text_color(c(TEXT))))
                .child(self.mark(&group, &key, on, true, self.kb_is(&key)))
                .child(flag_img(fl, 15., self.scale()))
                .child(div().flex_1().min_w_0().truncate().child(name));
            list = list.child(self.nav(key, row, cx, move |this, _, cx| this.pick_lang(choice, cx)));
        }
        let b = self.lang.at.get();
        let (corner, x) = if i18n::rtl() { (Corner::BottomRight, b.right()) } else { (Corner::BottomLeft, b.left()) };
        let menu = anchored().anchor(corner).position(point(x, b.top() - px(6.))).snap_to_window_with_margin(px(8.)).child(list);
        Some(deferred(menu).with_priority(1).into_any_element())
    }

    /// Switches language (None = follow Windows) and redraws everything in it.
    fn pick_lang(&mut self, choice: Option<usize>, cx: &mut Context<Self>) {
        self.lang.open = false;
        let code = choice.map_or("", |l| i18n::CODES[l]);
        let saved = super::picker::save_setting("Manager", "Language", code, "; Language code (en, fr, de...); empty = the Windows language.");
        let told = tell_mods(&self.system_dir, choice);
        i18n::set(choice.unwrap_or_else(i18n::system));
        self.relocalize();
        match (saved, told) {
            (Err(e), _) => self.set_error(e),
            (_, Err(e)) => self.set_error(e.to_string()),
            _ => {}
        }
        cx.notify();
    }

    /// Rebuilds everything that holds translated text.
    fn relocalize(&mut self) {
        let keep = self.selected.and_then(|i| self.mods.get(i)).map(|m| m.name.clone());
        self.mods = crate::mods::scan(&self.scripts);
        self.selected = keep.and_then(|n| self.mods.iter().position(|m| m.name == n));
        // MOD MENU files point into the list, which is sorted by the new names.
        let mods = &self.mods;
        self.live.files.retain_mut(|f| {
            let Some(i) = mods.iter().position(|m| m.ini.as_ref() == Some(&f.ini.path)) else { return false };
            f.m = i;
            f.rows = super::live::live_rows(&mods[i].name, &f.ini);
            true
        });
        self.load_selected();
        // The background read keeps text from each INI: read them all again in this language.
        self.disk_changed();
        self.dl.relocalize();
        self.new_page();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_swap_cleanly() {
        assert_eq!(swap_red_blue(r##"<p fill="#ee1c25"/><p fill="red"/><p fill="#fc0"/><use href="#a"/>"##), r##"<p fill="#251cee"/><p fill="#00f"/><p fill="#0cf"/><use href="#a"/>"##);
        // Every flag uses only colours the swap knows (hex, red, gold, none).
        for name in i18n::FLAGS {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("assets/flags/{name}.svg"));
            let svg = std::fs::read_to_string(&path).unwrap();
            for attr in ["fill=\"", "stroke=\"", "stop-color=\""] {
                for (at, _) in svg.match_indices(attr) {
                    let v = &svg[at + attr.len()..];
                    let v = &v[..v.find('"').unwrap()];
                    assert!(v.starts_with('#') || ["red", "gold", "none"].contains(&v), "{name}.svg: colour {v}");
                }
            }
            assert!(!svg.contains("style=") && !svg.contains("rgb("), "{name}.svg: CSS colours");
            // `flag` sets the size; a second width / height on the tag would make it invalid.
            let tag = &svg[svg.find("<svg ").unwrap()..];
            let tag = &tag[..tag.find('>').unwrap()];
            assert!(!tag.contains(" width=") && !tag.contains(" height="), "{name}.svg: sized <svg>");
        }
    }

    #[test]
    fn flags_are_sized_in_device_pixels() {
        // 4K at 200%: a 15 px flag box is 26 device pixels inside its border.
        let svg = String::from_utf8(flag(0, 26).bytes().to_vec()).unwrap();
        assert!(svg.contains("<svg width=\"35\" height=\"26\" "), "{}", &svg[..80.min(svg.len())]);
        assert!(Arc::ptr_eq(&flag(0, 26), &flag(0, 26)));
    }
}
