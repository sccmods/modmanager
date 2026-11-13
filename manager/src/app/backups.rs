//! The SAVES row at the bottom of the download picker's list: where the saves are, the backups
//! made before PLAY / install / update / removal (see `crate::saves`), and RESTORE.

use std::path::PathBuf;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, PathPromptOptions, SharedString};

use super::view::*;
use super::{picker, ModManager};
use crate::{game, saves};

const RESTORE_TIP: &str = "Put these saves and game settings back. Yours are backed up first. Close Ubisoft Connect before you do this, or its cloud sync may overwrite the restored saves.";

/// The cached paths, or a fresh look when no save folder was found yet (the game may have made
/// one since).
pub(super) fn current_paths(cached: Option<saves::Paths>) -> saves::Paths {
    match cached {
        Some(p) if p.saves.is_some() => p,
        _ => saves::Paths::find(picker::settings_path().as_deref()),
    }
}

/// An install / removal summary, plus a note if the backup before it failed.
pub(super) fn with_backup_note(summary: String, saved: Result<Option<String>, String>) -> String {
    match saved {
        Err(_) => format!("{summary} · SAVE BACKUP FAILED"),
        Ok(_) => summary,
    }
}

impl ModManager {
    /// Looks for the save folder and lists the backups, off the UI thread.
    pub(super) fn find_saves(&mut self, cx: &mut Context<Self>) {
        let system = self.system_dir.clone();
        cx.spawn(async move |this, cx| {
            let (p, list) = cx
                .background_executor()
                .spawn(async move { (saves::Paths::find(picker::settings_path().as_deref()), saves::list(&system)) })
                .await;
            this.update(cx, |this, cx| {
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
            self.set_error("STOP THE GAME FIRST");
            return;
        }
        if self.busy {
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
                    let r = if game::is_running(&dir) { Err("STOP THE GAME FIRST".to_string()) } else { saves::restore(&dir, &name, &paths) };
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

    /// Folder dialog; the choice is kept in SCCModManager.ini ([Game] SaveDir).
    fn pick_save_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(picked))) = rx.await else { return };
            let Some(dir) = picked.into_iter().next() else { return };
            this.update(cx, |this, cx| {
                let saved = picker::save_setting("Game", "SaveDir", &dir.display().to_string(), "; Folder with the game's saves (1.save, 2.save ...), picked under SAVES.");
                let mut p = this.save_paths.clone().unwrap_or_default();
                p.saves = Some(dir.clone());
                this.save_paths = Some(p);
                match saved {
                    Err(e) => this.set_error(format!("CAN'T SAVE THE FOLDER: {e}")),
                    Ok(()) if saves::save_time(&dir).is_none() => this.set_status("SAVE FOLDER SET: NO SAVES IN IT YET"),
                    Ok(()) => this.set_status("SAVE FOLDER SET"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---- rendering

    /// The last row of the picker's list.
    pub(super) fn saves_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.dl.saves_open;
        let n = self.backups.len();
        let el = div()
            .id("dl-saves")
            .h(px(32.))
            .px(px(8.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .text_size(px(18.))
            .cursor_pointer()
            .map(|d| if selected { d.bg(c(RED)) } else { d.bg(c(ROW)).hover(|s| s.bg(c(ROW_HOVER))) })
            .on_mouse_down(
                MouseButton::Left,
                Self::press(cx, |this, _, _| {
                    this.dl.saves_open = true;
                    this.dl.page_scroll.reset();
                    this.backups = saves::list(&this.system_dir);
                }),
            )
            .child(div().truncate().child("SAVES"))
            .child(div().flex_shrink_0().text_size(px(13.)).text_color(c(MUTED)).child(if n == 0 { "NONE".to_string() } else { n.to_string() }));
        Self::tipped("dl-saves", "Backups of your saves and game settings, made before every PLAY, install, update and removal.", el, cx)
    }

    fn path_line(label: &'static str, path: Option<&PathBuf>, missing: &'static str) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .text_size(px(15.))
            .child(div().w(px(130.)).flex_shrink_0().text_color(c(MUTED)).child(label))
            .child(match path {
                Some(p) => div().min_w_0().truncate().font_family("Consolas").child(p.display().to_string()),
                None => div().text_color(c(DIM)).child(missing),
            })
    }

    /// Drawn in the picker's detail column when SAVES is selected.
    pub(super) fn render_saves(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.save_paths.as_ref();
        let looking = if p.is_none() { "LOOKING..." } else { "NOT FOUND: PICK THE FOLDER" };
        let user_ini = p.and_then(|p| p.user_ini.as_ref()).filter(|f| f.is_file());
        let pick = Self::action_button("saves-pick", "PICK FOLDER".into(), true, false, cx, |this, _, cx| this.pick_save_folder(cx));
        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().text_size(px(34.)).child("SAVES"))
            .child(div().text_size(px(17.)).pb(px(6.)).child(
                "Your saves and game settings are copied here before every PLAY, install, update and removal, when they have changed. The newest 20 are kept.",
            ))
            .child(Self::path_line("SAVE FOLDER", p.and_then(|p| p.saves.as_ref()), looking))
            .child(Self::path_line("GAME SETTINGS", user_ini, if p.is_none() { "LOOKING..." } else { "NOT FOUND" }))
            .child(div().flex().mt(px(8.)).child(Self::tipped(
                "saves-pick",
                "Choose the folder that holds your saves (1.save, 2.save ...) if the one found is wrong or none was found.",
                pick,
                cx,
            )));

        panel = panel.child(Self::section_header("BACKUPS".into()));
        if self.backups.is_empty() {
            panel = panel.child(div().text_color(c(MUTED)).child("NO BACKUPS YET: ONE IS MADE THE NEXT TIME YOU PRESS PLAY"));
        }
        let can = !self.running && !self.busy;
        for (i, b) in self.backups.iter().enumerate() {
            let name = b.name.clone();
            let restore = Self::action_button(("saves-restore", i), "RESTORE".into(), can, false, cx, move |this, _, cx| this.restore_saves(name.clone(), cx));
            let row = div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(14.))
                .pl(px(10.))
                .mb(px(3.))
                .bg(c(ROW))
                .child(div().flex_1().min_w_0().text_size(px(19.)).child(b.date()))
                .child(div().w(px(90.)).flex_shrink_0().text_size(px(16.)).text_color(c(MUTED)).child(format!("{} FILE{}", b.files, if b.files == 1 { "" } else { "S" })))
                .child(Self::tipped(SharedString::from(format!("saves-restore-{i}")), RESTORE_TIP, restore, cx));
            panel = panel.child(row);
        }
        if self.running {
            panel = panel.child(div().text_size(px(15.)).text_color(c(MUTED)).child("CLOSE THE GAME TO RESTORE."));
        }
        panel.into_any_element()
    }
}
