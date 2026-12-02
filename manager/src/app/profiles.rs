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
    pub edit_username: bool,
    /// A switch is being written: settings and mods can't change meanwhile.
    pub switching: bool,
    /// The switch is written: `switching` ends once the next read of `scripts\` is shown.
    pub settle: bool,
}

impl ModManager {
    pub(super) fn open_profiles(&mut self) {
        self.new_page();
        self.dl.open = false;
        self.saves_open = false;
        self.prof.open = true;
        self.load_profiles();
    }

    /// Reads the stored profiles; a damaged file was set aside, and the error says where.
    pub(super) fn load_profiles(&mut self) {
        match profiles::Store::try_load(&self.system_dir) {
            Ok(s) => self.prof.store = s,
            Err(e) => {
                self.prof.store = Default::default();
                self.set_error(e);
            }
        }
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

    /// Runs `job` on a copy of the profiles in the background (busy meanwhile, settings and mods
    /// locked), then keeps the copy and calls `done` with the job's result. `job` gets `scripts\`
    /// and what is on disk now, already stored in the active profile.
    fn profile_job<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        job: impl FnOnce(&std::path::Path, &mut profiles::Store) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, Result<(), String>) + 'static,
    ) {
        self.commit_rename();
        self.commit_edit();
        self.capture = None;
        self.open_choice = None;
        self.busy = true;
        self.prof.switching = true;
        let (scripts, system, mut store) = (self.scripts.clone(), self.system_dir.clone(), self.prof.store.clone());
        cx.spawn(async move |this, cx| {
            let (store, out, saved) = cx
                .background_executor()
                .spawn(async move {
                    let a = store.active_index();
                    store.profiles[a].mods = profiles::snapshot(&scripts);
                    let out = job(&scripts, &mut store);
                    let saved = store.save(&system);
                    (store, out, saved)
                })
                .await;
            this.update(cx, |this, cx| {
                this.prof.store = store;
                done(this, out, saved);
                // Busy until the mods as they are now are shown.
                this.prof.settle = true;
                this.disk_gen += 1;
                this.refresh_disk(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn use_profile(&mut self, i: usize, cx: &mut Context<Self>) {
        self.commit_rename();
        if self.running || self.busy || i == self.prof.store.active_index() {
            return;
        }
        self.profile_job(
            cx,
            move |scripts, store| {
                // Only values that differ are written, only mods that differ renamed.
                let result = profiles::apply(scripts, &store.profiles[i].mods);
                store.active = store.profiles[i].name.clone();
                result
            },
            move |this, result, saved| {
                this.kick(format!("prof-{i}"));
                this.kick("prof-name");
                match (saved, result) {
                    (Err(e), _) | (Ok(()), Err(e)) => this.set_error(e),
                    _ => {}
                }
            },
        );
    }

    /// A copy of the current setup, made active and named at once.
    fn new_profile(&mut self, cx: &mut Context<Self>) {
        self.commit_rename();
        if self.busy {
            return;
        }
        self.profile_job(
            cx,
            |_, store| {
                let name = store.new_name();
                let a = store.active_index();
                let mods = store.profiles[a].mods.clone();
                let username = store.profiles[a].username.clone();
                store.profiles.push(Profile { name: name.clone(), username, mods });
                store.active = name.clone();
                name
            },
            |this, name, saved| match saved {
                Err(e) => this.set_error(e),
                Ok(()) => {
                    let i = this.prof.store.profiles.len() - 1;
                    this.kick(format!("prof-{i}"));
                    this.kick("prof-name");
                    let mut t = TextEdit::new(&name);
                    t.select_all();
                    this.prof.edit = Some((i, t));
                    this.prof.edit_username = false;
                }
            },
        );
    }

    fn delete_profile(&mut self, i: usize) {
        self.commit_rename();
        if self.prof.switching || i == self.prof.store.active_index() || self.prof.store.profiles.len() < 2 {
            return;
        }
        self.prof.store.profiles.remove(i);
        self.save_profiles();
    }

    fn begin_rename(&mut self, i: usize) {
        if self.prof.switching {
            return;
        }
        self.commit_rename();
        let mut t = TextEdit::new(&self.prof.store.profiles[i].name);
        t.select_all();
        self.prof.edit = Some((i, t));
        self.prof.edit_username = false;
    }

    fn begin_username(&mut self, i: usize) {
        if self.running || self.busy || self.prof.switching { return; }
        self.commit_rename();
        let mut t = TextEdit::new(&self.prof.store.profiles[i].username);
        t.select_all();
        self.prof.edit = Some((i, t));
        self.prof.edit_username = true;
    }

    /// Keeps the typed name if it can be used.
    pub(super) fn commit_rename(&mut self) {
        let Some((i, t)) = self.prof.edit.take() else { return };
        if self.prof.edit_username {
            self.prof.edit_username = false;
            let old = self.prof.store.profiles[i].username.clone();
            self.prof.store.profiles[i].username = profiles::sanitize_username(&t.text());
            if !self.save_profiles() { self.prof.store.profiles[i].username = old; }
            return;
        }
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
    pub(super) fn rename_key(&mut self, ev: &gpui::KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some((_, t)) = self.prof.edit.as_mut() else { return false };
        let ks = &ev.keystroke;
        let (ctrl, shift) = (ks.modifiers.control && !ks.modifiers.alt, ks.modifiers.shift);
        match ks.key.as_str() {
            "enter" | "tab" => self.commit_rename(),
            "escape" => self.prof.edit = None,
            "a" if ctrl => t.select_all(),
            "c" if ctrl => cx.write_to_clipboard(gpui::ClipboardItem::new_string(t.selected_text())),
            "x" if ctrl => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(t.selected_text()));
                t.delete_selection();
            }
            "v" if ctrl => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    let text = if self.prof.edit_username { profiles::sanitize_username(&text) } else { text };
                    t.insert(&text);
                }
            }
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
            let name: gpui::AnyElement = match self.prof.edit.as_ref().filter(|(j, _)| *j == i && !self.prof.edit_username) {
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
                let use_ = self.action_button(format!("prof-use-{i}"), tr("USE").into(), can_switch, false, cx, move |this, _, cx| this.use_profile(i, cx));
                let tip = if can_switch { tr("Switch to this profile. The current one keeps your changes.") } else { tr("Close the game to switch profiles.") };
                row = row.child(Self::tipped(SharedString::from(format!("prof-use-{i}")), tip, use_, cx));
            }
            if let Some((_, t)) = self.prof.edit.as_ref().filter(|(j, _)| *j == i && self.prof.edit_username) {
                let (before, sel, after) = t.parts();
                let seg = |x: String| div().whitespace_nowrap().flex_shrink_0().child(x);
                let field = Self::field_box(("prof-user-edit", i), true)
                    .max_w(px(300.))
                    .child(before)
                    .when(!sel.is_empty(), |d| d.child(div().bg(gpui::rgba(0xb000_00a0)).child(sel)))
                    .child(Self::caret())
                    .when(!after.is_empty(), |d| d.child(seg(after)));
                row = row.child(div().child(tr("USERNAME")).child(field));
            } else {
                let player = self.action_button(format!("prof-user-{i}"), format!("{}: {}", tr("USERNAME"), p.username).into(), can_switch, false, cx, move |this, _, _| this.begin_username(i));
                row = row.child(Self::tipped(SharedString::from(format!("prof-user-{i}")), tr("Your in-game name for this profile. Applies next launch."), player, cx));
            }
            let ren = self.action_button(format!("prof-ren-{i}"), tr("RENAME").into(), true, false, cx, move |this, _, _| this.begin_rename(i));
            row = row.child(ren);
            if !is_active {
                let del = self.action_button(format!("prof-del-{i}"), tr("DELETE").into(), true, false, cx, move |this, _, _| this.delete_profile(i));
                row = row.child(del);
            }
            panel = panel.child(row);
        }
        let new = self.action_button("prof-new", tr("NEW PROFILE").into(), true, true, cx, |this, _, cx| this.new_profile(cx));
        let new = Self::tipped("prof-new", tr("A copy of your current mods and settings, made the active profile."), new, cx);
        panel = panel.child(div().mt(px(10.)).flex().child(new));
        outer.child(panel.child(div().h(px(24.)).flex_shrink_0()))
    }
}
