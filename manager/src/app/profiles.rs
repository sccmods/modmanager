//! PROFILES: the row above MOD MENU shows the active profile; its page lists them with USE,
//! RENAME, DELETE and NEW (see `crate::profiles`).

use std::rc::Rc;

use gpui::{div, prelude::*, px, svg, AnimationExt, Context, MouseButton, SharedString};

use super::view::*;
use super::ModManager;
use crate::i18n::tr;
use crate::profiles::{self, Profile};
use crate::text::TextEdit;

#[derive(Default)]
pub(super) struct Profiles {
    pub store: profiles::Store,
    pub open: bool,
    /// Profile being renamed and the text typed so far.
    pub edit: Option<(usize, TextEdit)>,
}

impl ModManager {
    pub(super) fn open_profiles(&mut self) {
        self.new_page();
        self.dl.open = false;
        self.saves_open = false;
        self.prof.open = true;
        self.prof.store = profiles::Store::load(&self.system_dir);
    }

    fn save_profiles(&mut self) -> bool {
        match self.prof.store.save(&self.system_dir) {
            Ok(()) => true,
            Err(e) => {
                self.set_error(e);
                false
            }
        }
    }

    /// Stores what is on disk in the active profile.
    fn keep_active(&mut self) {
        let a = self.prof.store.active_index();
        self.prof.store.profiles[a].mods = profiles::snapshot(&self.scripts);
    }

    fn use_profile(&mut self, i: usize) {
        self.commit_rename();
        if self.running || self.busy || i == self.prof.store.active_index() {
            return;
        }
        self.commit_edit();
        self.keep_active();
        let want = self.prof.store.profiles[i].mods.clone();
        let result = profiles::apply(&self.scripts, &want);
        self.prof.store.active = self.prof.store.profiles[i].name.clone();
        let saved = self.save_profiles();
        self.mods = crate::mods::scan(&self.scripts);
        if self.selected.is_some_and(|s| s >= self.mods.len()) {
            self.selected = None;
        }
        self.load_selected();
        if self.live.open {
            self.refresh_live();
        }
        self.refresh_fingerprint();
        self.kick(format!("prof-{i}"));
        self.kick("prof-name");
        if let (Err(e), true) = (result, saved) {
            self.set_error(e);
        }
    }

    /// A copy of the current setup, made active and named at once.
    fn new_profile(&mut self) {
        self.commit_rename();
        self.commit_edit();
        self.keep_active();
        let name = self.prof.store.new_name();
        let mods = profiles::snapshot(&self.scripts);
        self.prof.store.profiles.push(Profile { name: name.clone(), mods });
        self.prof.store.active = name.clone();
        if self.save_profiles() {
            let i = self.prof.store.profiles.len() - 1;
            self.kick(format!("prof-{i}"));
            self.kick("prof-name");
            self.prof.edit = Some((i, TextEdit::new(&name)));
            if let Some((_, t)) = self.prof.edit.as_mut() {
                t.select_all();
            }
        }
    }

    fn delete_profile(&mut self, i: usize) {
        self.commit_rename();
        if i == self.prof.store.active_index() || self.prof.store.profiles.len() < 2 {
            return;
        }
        self.prof.store.profiles.remove(i);
        self.save_profiles();
    }

    fn begin_rename(&mut self, i: usize) {
        self.commit_rename();
        let mut t = TextEdit::new(&self.prof.store.profiles[i].name);
        t.select_all();
        self.prof.edit = Some((i, t));
    }

    /// Keeps the typed name if it can be used.
    pub(super) fn commit_rename(&mut self) {
        let Some((i, t)) = self.prof.edit.take() else { return };
        let name = t.text().trim().to_string();
        let old = self.prof.store.profiles[i].name.clone();
        if name == old {
            return;
        }
        if let Some(why) = self.prof.store.bad_name(i, &name) {
            self.set_error(why);
            return;
        }
        if self.prof.store.active == old {
            self.prof.store.active = name.clone();
        }
        self.prof.store.profiles[i].name = name;
        self.save_profiles();
    }

    /// Keys while renaming. True if used.
    pub(super) fn rename_key(&mut self, ev: &gpui::KeyDownEvent) -> bool {
        let Some((_, t)) = self.prof.edit.as_mut() else { return false };
        let ks = &ev.keystroke;
        let (ctrl, shift) = (ks.modifiers.control && !ks.modifiers.alt, ks.modifiers.shift);
        match ks.key.as_str() {
            "enter" | "tab" => self.commit_rename(),
            "escape" => self.prof.edit = None,
            "a" if ctrl => t.select_all(),
            "left" => t.left(ctrl, shift),
            "right" => t.right(ctrl, shift),
            "home" | "up" => t.home(shift),
            "end" | "down" => t.end(shift),
            "backspace" => t.backspace(ctrl),
            "delete" => t.delete(ctrl),
            _ => {
                let typing = !ks.modifiers.control || ks.modifiers.alt;
                if let Some(ch) = ks.key_char.clone().filter(|_| typing) {
                    if t.text().chars().count() < profiles::MAX_NAME || t.selection().is_some_and(|(a, b)| a != b) {
                        t.insert(&ch);
                    }
                }
            }
        }
        true
    }

    // ---- rendering

    /// The active profile, above MOD MENU.
    pub(super) fn profile_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.prof.open;
        let name = if self.prof.store.active.eq_ignore_ascii_case(profiles::DEFAULT) { tr(profiles::DEFAULT).to_string() } else { self.prof.store.active.to_uppercase() };
        let el = div()
            .id("prof-open")
            .relative()
            .h(px(TAB_H))
            .px(px(10.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.))
            .text_size(px(21.))
            .cursor_pointer()
            .child(self.row_bg("prof-open", on))
            .on_mouse_down(MouseButton::Left, Self::press(cx, |this, _, _| if this.prof.open { this.close_overlay() } else { this.open_profiles() }))
            .child(div().relative().flex_1().min_w_0().truncate().child(self.flash("prof-name", name)))
            .child(svg().relative().path("chevron.svg").size(px(14.)).flex_shrink_0().text_color(c(if on { TEXT } else { MUTED })));
        let acts = super::nav::Acts {
            press: Some(Rc::new(|this: &mut Self, window: &mut gpui::Window, cx: &mut Context<Self>| {
                if !this.prof.open {
                    this.open_profiles();
                }
                this.side(1, window, cx);
            })),
            ..Default::default()
        };
        let el = self.nav_keys("prof-open", el, cx, acts);
        self.hov("prof-open", tr("Profiles: each keeps which mods are on and all their settings."), el, cx)
    }

    /// Text that fades in when `key` was just kicked.
    fn flash(&self, key: &str, text: String) -> gpui::AnyElement {
        match self.fx(key) {
            Some(n) => div().child(text).with_animation(("prof-flash", n), anim(), |d, t| d.opacity(t)).into_any_element(),
            None => div().child(text).into_any_element(),
        }
    }

    pub(super) fn render_profiles(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (outer, mut panel) = self.page("profiles", cx);
        let s = &self.prof.store;
        let active = s.active_index();
        let can_switch = !self.running && !self.busy;
        for (i, p) in s.profiles.iter().enumerate() {
            let is_active = i == active;
            let name: gpui::AnyElement = match self.prof.edit.as_ref().filter(|(j, _)| *j == i) {
                Some((_, t)) => {
                    let (before, sel, after) = t.parts();
                    let seg = |x: String| div().whitespace_nowrap().flex_shrink_0().child(x);
                    let mut f = Self::field_box(("prof-name-edit", i), true).max_w(px(420.));
                    f = f.when(!before.is_empty(), |d| d.child(seg(before)));
                    if !sel.is_empty() {
                        f = f.child(div().whitespace_nowrap().flex_shrink_0().bg(gpui::rgba(0xb000_00a0)).child(sel));
                    }
                    f = f.child(Self::caret()).when(!after.is_empty(), |d| d.child(seg(after)));
                    div().flex_1().min_w_0().child(f).into_any_element()
                }
                None => {
                    let d = div().flex_1().min_w_0().truncate().text_size(px(19.)).text_color(c(if is_active { TEXT } else { MUTED }));
                    let d = d.child(if p.name.eq_ignore_ascii_case(profiles::DEFAULT) { tr(profiles::DEFAULT).to_string() } else { p.name.to_uppercase() });
                    match self.fx(&format!("prof-{i}")) {
                        Some(n) => d.with_animation(("prof-row", n), anim(), |d, t| d.opacity(t)).into_any_element(),
                        None => d.into_any_element(),
                    }
                }
            };
            let mut row = div()
                .relative()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(10.))
                .pl(px(10.))
                .mb(px(3.))
                .min_h(px(36.))
                .child(if is_active { self.row_bg("prof-active", true) } else { self.wide_bg() })
                .child(name);
            if !is_active {
                let use_ = self.action_button(format!("prof-use-{i}"), tr("USE").into(), can_switch, false, cx, move |this, _, _| this.use_profile(i));
                let tip = if can_switch { tr("Switch to this profile. The current one keeps your changes.") } else { tr("Close the game to switch profiles.") };
                row = row.child(Self::tipped(SharedString::from(format!("prof-use-{i}")), tip, use_, cx));
            }
            let ren = self.action_button(format!("prof-ren-{i}"), tr("RENAME").into(), true, false, cx, move |this, _, _| this.begin_rename(i));
            row = row.child(ren);
            if !is_active {
                let del = self.action_button(format!("prof-del-{i}"), tr("DELETE").into(), true, false, cx, move |this, _, _| this.delete_profile(i));
                row = row.child(del);
            }
            panel = panel.child(row);
        }
        let new = self.action_button("prof-new", tr("NEW PROFILE").into(), true, true, cx, |this, _, _| this.new_profile());
        let new = Self::tipped("prof-new", tr("A copy of your current mods and settings, made the active profile."), new, cx);
        panel = panel.child(div().mt(px(10.)).flex().child(new));
        outer.child(panel.child(div().h(px(24.)).flex_shrink_0()))
    }
}
