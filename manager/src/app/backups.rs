//! The SAVES page (its button sits next to "+" under the mod list): where the saves are, the
//! backups made before PLAY / install / update / removal (see `crate::saves`), and RESTORE.

use std::path::PathBuf;

use gpui::{div, prelude::*, px, Context, PathPromptOptions, SharedString};

use super::view::*;
use super::{picker, ModManager};
use crate::i18n::{mark, tr, trf};
use crate::{game, saves};

const RESTORE_TIP: &str = mark("Puts these saves back (yours are backed up first). Close Ubisoft Connect first.");

/// The cached paths, or a fresh look when no save folder was found yet (the game may have made
/// one since).
pub(super) fn current_paths(cached: Option<saves::Paths>) -> saves::Paths {
    match cached {
        Some(p) if p.saves.is_some() => p,
        _ => saves::Paths::find(picker::settings_path().as_deref()),
    }
}

/// 4 GB MEMORY is on unless SCCModManager.ini [Game] LargeAddressAware is 0.
pub(super) fn laa_wanted() -> bool {
    let f = picker::settings_path().and_then(|p| crate::ini::IniFile::load_utf8(&p).ok());
    f.as_ref().and_then(|f| f.get("Game", "LargeAddressAware")).is_none_or(|v| v.trim() != "0")
}

const LAA_TIP: &str = mark("Lets the game use 4 GB of memory instead of 2 GB.");

/// An install / removal summary, plus a note if the backup before it failed.
pub(super) fn with_backup_note(summary: String, saved: Result<Option<String>, String>) -> String {
    match saved {
        Err(_) => trf("{0} · SAVE BACKUP FAILED", &[&summary]),
        Ok(_) => summary,
    }
}

impl ModManager {
    /// Looks for the save folder and lists the backups, off the UI thread.
    pub(super) fn find_saves(&mut self, cx: &mut Context<Self>) {
        let system = self.system_dir.clone();
        let requested = system.clone();
        cx.spawn(async move |this, cx| {
            let (p, list) = cx
                .background_executor()
                .spawn(async move { (saves::Paths::find(picker::settings_path().as_deref()), saves::list(&system)) })
                .await;
            this.update(cx, |this, cx| {
                if this.system_dir != requested { return; }
                if this.save_paths.is_none() {
                    this.save_paths = Some(p);
                }
                this.backups = list;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn restore_saves(&mut self, name: String, cx: &mut Context<Self>) {
        if self.running {
            self.set_error(tr("STOP THE GAME FIRST"));
            return;
        }
        if self.operation_busy() {
            return;
        }
        self.busy = true;
        self.set_status("");
        let dir = self.system_dir.clone();
        let paths = self.save_paths.clone();
        cx.spawn(async move |this, cx| {
            let (result, paths, list) = cx
                .background_executor()
                .spawn(async move {
                    let paths = current_paths(paths);
                    // The poll that sets `running` is up to a second behind.
                    let r = if game::is_running(&dir) { Err(tr("STOP THE GAME FIRST").to_string()) } else { saves::restore(&dir, &name, &paths) };
                    (r, paths, saves::list(&dir))
                })
                .await;
            this.update(cx, |this, cx| {
                this.busy = false;
                this.save_paths = Some(paths);
                this.backups = list;
                match result {
                    Ok(s) => this.set_status(s),
                    Err(e) => this.set_error(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Brings the exe's flag in line with `laa_want`, off the UI thread (it reads the whole exe).
    pub(super) fn apply_laa(&mut self, cx: &mut Context<Self>) {
        let (dir, want) = (self.system_dir.clone(), self.laa_want);
        let requested = dir.clone();
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { crate::laa::apply(&dir, want) }).await;
            this.update(cx, |this, cx| {
                if this.system_dir != requested { return; }
                match r {
                    Ok(s) => this.laa = Some(s),
                    Err(e) => this.set_error(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn toggle_laa(&mut self, cx: &mut Context<Self>) {
        if self.operation_busy() { return; }
        self.laa_want = !self.laa_want;
        let comment = "; 4 GB MEMORY under SAVES: the large address aware flag in Conviction_game.exe (1 on, 0 off).";
        if let Err(e) = picker::save_setting("Game", "LargeAddressAware", if self.laa_want { "1" } else { "0" }, comment) {
            self.laa_want = !self.laa_want;
            self.set_error(trf("CAN'T SAVE THE SETTING: {0}", &[&e]));
            return;
        }
        self.kick("tog-laa");
        if self.running {
            self.set_status(tr("APPLIES NEXT START"));
        } else {
            self.apply_laa(cx);
        }
    }

    /// The game build. An unknown one says what the mods and 4 GB MEMORY need.
    fn version_line(&self, w: f32) -> gpui::Div {
        let line = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_h(px(36.))
            .text_size(px(15.))
            .child(Self::info_label(w, tr("GAME VERSION")));
        match self.exe.map(|id| id.build()) {
            None => line.child(div().text_color(c(DIM)).child(tr("CAN'T READ THE GAME EXE"))),
            Some(game::Build::Unknown) => line.child(div().text_color(c(DIM)).child(tr("UNKNOWN: THE MODS NEED RETAIL 1.04, STEAM OR UBISOFT CONNECT"))),
            Some(b) => line.child(tr(b.label())),
        }
    }

    /// The 4 GB MEMORY checkbox; none for an unknown build.
    fn laa_line(&self, w: f32, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if self.laa == Some(crate::laa::State::Unknown) || self.exe.is_none_or(|id| !matches!(id, game::RETAIL | game::UBI2015)) {
            return None;
        }
        let line = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_h(px(36.))
            .text_size(px(15.))
            .child(Self::info_label(w, tr("4 GB MEMORY")));
        let group = SharedString::from("laa-g");
        let lit = self.kb_is("laa");
        let el = div().id("laa").group(group.clone()).h(px(32.)).pr(px(24.)).flex().items_center().cursor_pointer().child(self.mark(&group, "tog-laa", self.laa_want, false, lit));
        let el = self.nav("laa", el, cx, |this, _, cx| this.toggle_laa(cx));
        Some(line.child(Self::tipped("laa", tr(LAA_TIP), el, cx)))
    }

    /// Folder dialog; the choice is kept in SCCModManager.ini ([Game] SaveDir).
    fn pick_save_folder(&mut self, cx: &mut Context<Self>) {
        if self.operation_busy() { return; }
        let requested = self.system_dir.clone();
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(picked))) = rx.await else { return };
            let Some(dir) = picked.into_iter().next() else { return };
            this.update(cx, |this, cx| {
                if this.operation_busy() || this.system_dir != requested { return; }
                let saved = picker::save_setting("Game", "SaveDir", &dir.display().to_string(), "; Folder with the game's saves (1.save, 2.save ...), picked under SAVES.");
                let mut p = this.save_paths.clone().unwrap_or_default();
                p.saves = Some(dir.clone());
                this.save_paths = Some(p);
                match saved {
                    Err(e) => this.set_error(trf("CAN'T SAVE THE FOLDER: {0}", &[&e])),
                    Ok(()) if saves::save_time(&dir).is_none() => this.set_status(tr("SAVE FOLDER SET: NO SAVES IN IT YET")),
                    Ok(()) => this.set_status(tr("SAVE FOLDER SET")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---- rendering

    pub(super) fn open_saves(&mut self) {
        self.new_page();
        self.dl.open = false;
        self.prof.open = false;
        self.saves_open = true;
        self.backups = saves::list(&self.system_dir);
    }

    /// The SAVES button next to "+" under the mod list.
    pub(super) fn saves_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.saves_open && !self.prof.open;
        let el = div()
            .id("saves-open")
            .px(px(14.))
            .h(px(TAB_H))
            .flex()
            .flex_shrink_0()
            .items_center()
            .text_size(px(17.))
            .cursor_pointer()
            .border_1()
            .border_color(c(if open { RED } else if self.kb_is("saves-open") { LINE } else { FIELD_BORDER }))
            .text_color(c(if open || self.kb_is("saves-open") { TEXT } else { MUTED }))
            .hover(|s| s.border_color(c(LINE)).text_color(c(TEXT)))
            .child(tr("SAVES"));
        let el = self.nav("saves-open", el, cx, |this, _, _| if this.saves_open && !this.prof.open { this.close_overlay() } else { this.open_saves() });
        Self::tipped(
            "saves-open",
            tr("Backups of your saves, made automatically."),
            el,
            cx,
        )
    }

    /// Width of the label column at the top of SAVES: 130 px, wider when a label (in a long
    /// language) wouldn't fit on one line, so no label breaks mid-word.
    fn info_label_w(&self, cx: &Context<Self>) -> f32 {
        let font = gpui::font(self.font.clone());
        let labels = [tr("GAME FOLDER"), tr("GAME VERSION"), tr("SAVE FOLDER"), tr("GAME SETTINGS"), tr("4 GB MEMORY")];
        let mut wrapper = cx.text_system().line_wrapper(font.clone(), px(15.));
        let fits = |w: f32, wrapper: &mut gpui::LineWrapper| {
            labels.iter().all(|l| {
                let mut runs = vec![gpui::TextRun { len: l.len(), font: font.clone(), color: c(TEXT), background_color: None, underline: None, strikethrough: None }];
                wrapper.truncate_line(SharedString::from(*l), px(w), "", &mut runs).as_ref() == *l
            })
        };
        let mut w = 130.;
        while w < 260. && !fits(w, &mut wrapper) {
            w += 10.;
        }
        w
    }

    fn info_label(w: f32, text: &'static str) -> gpui::Div {
        div().w(px(w)).flex_shrink_0().whitespace_nowrap().text_color(c(MUTED)).child(text)
    }

    /// A label and a path. A path too long for the row is cut off: hovering it shows all of it.
    fn path_line(id: &'static str, w: f32, label: &'static str, path: Option<&PathBuf>, missing: &'static str, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_h(px(36.))
            .text_size(px(15.))
            .child(Self::info_label(w, label))
            .child(match path {
                Some(p) => {
                    let text = SharedString::from(p.display().to_string());
                    let el = div().id(id).flex_1().min_w_0().truncate().font_family("Consolas").child(text.clone());
                    Self::tipped_mono(id, text, el, cx).into_any_element()
                }
                None => div().flex_1().text_color(c(DIM)).child(missing).into_any_element(),
            })
    }

    /// Where the saves are, and the backups with RESTORE.
    pub(super) fn render_saves(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (outer, mut panel) = self.page("saves", cx);
        let p = self.save_paths.as_ref();
        let looking = if p.is_none() { tr("LOOKING...") } else { tr("NOT FOUND: PICK THE FOLDER") };
        let user_ini = p.and_then(|p| p.user_ini.as_ref()).filter(|f| f.is_file());
        let pick = self.action_button("saves-pick", tr("CHANGE").into(), !self.operation_busy(), false, cx, |this, _, cx| this.pick_save_folder(cx));
        let pick = Self::tipped("saves-pick", tr("Pick your save folder if this one is wrong."), pick, cx);
        let game = self.action_button("game-pick", tr("CHANGE").into(), !self.running && !self.operation_busy(), false, cx, |this, _, cx| this.pick_game(cx));
        let game = Self::tipped("game-pick", tr("Pick a different game folder."), game, cx);
        let w = self.info_label_w(cx);
        panel = panel
            .child(Self::path_line("path-game", w, tr("GAME FOLDER"), Some(&self.system_dir), "", cx).child(game))
            .child(self.version_line(w))
            .child(Self::path_line("path-saves", w, tr("SAVE FOLDER"), p.and_then(|p| p.saves.as_ref()), looking, cx).child(pick))
            .child(Self::path_line("path-ini", w, tr("GAME SETTINGS"), user_ini, if p.is_none() { tr("LOOKING...") } else { tr("NOT FOUND") }, cx))
            .children(self.laa_line(w, cx))
            .child(div().h(px(14.)).flex_shrink_0());
        if self.backups.is_empty() {
            panel = panel.child(div().text_color(c(MUTED)).child(tr("NO BACKUPS YET")));
        }
        let can = !self.running && !self.operation_busy();
        for (i, b) in self.backups.iter().enumerate() {
            let name = b.name.clone();
            let restore = self.action_button(format!("saves-restore-{i}"), tr("RESTORE").into(), can, false, cx, move |this, _, cx| this.restore_saves(name.clone(), cx));
            let row = div()
                .relative()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(14.))
                .pl(px(10.))
                .mb(px(3.))
                .child(self.wide_bg())
                .child(div().flex_1().min_w_0().text_size(px(19.)).child(b.date()))
                .child(div().w(px(90.)).flex_shrink_0().text_size(px(16.)).text_color(c(MUTED)).child(if b.files == 1 { trf("{0} FILE", &[&b.files]) } else { trf("{0} FILES", &[&b.files]) }))
                .child(Self::tipped(SharedString::from(format!("saves-restore-{i}")), tr(RESTORE_TIP), restore, cx));
            panel = panel.child(row);
        }
        if self.running {
            panel = panel.child(div().mt(px(6.)).text_size(px(15.)).text_color(c(MUTED)).child(tr("CLOSE THE GAME TO RESTORE")));
        }
        outer.child(panel.child(div().h(px(24.)).flex_shrink_0()))
    }
}
