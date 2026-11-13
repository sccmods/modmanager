//! The window's state and what the controls do: selecting mods, editing and saving settings, key
//! capture, switching mods on / off, and launching or stopping the game. Rendering is in `view`,
//! the download picker in `picker`, the MOD MENU page (live settings of every mod) in `live`, the
//! save backups (shown in the picker) in `backups`, PLAY WITH A FRIEND (top of MOD MENU) in `coop`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    point, prelude::*, px, size, App, Application, Bounds, ClipboardItem, Context, FocusHandle, KeyDownEvent, Pixels,
    Point, RenderImage, SharedString, Task, TitlebarOptions, Window, WindowBounds, WindowOptions,
};

use crate::ini::{self, IniFile};
use crate::mods::{self, Mod};
use crate::schema::{self, Ctl, Rule};
use crate::text::{self, TextEdit};
use crate::{fingerprint, game, keys, saves};

mod backups;
mod coop;
mod live;
mod picker;
pub(crate) mod view;

use view::{Smooth, TIP_DELAY};

// ---------------------------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------------------------

/// The text box being typed in.
struct Edit {
    idx: usize,
    t: TextEdit,
}

/// Waiting for a key press to bind to entry `idx`.
struct Capture {
    idx: usize,
    /// Keys already down when capture started (or since); only a fresh press counts.
    held: [bool; 256],
}

/// Cut / copy / paste menu for the text box, at a window position.
struct EditMenu {
    at: Point<Pixels>,
}

struct ModManager {
    system_dir: PathBuf,
    scripts: PathBuf,
    mods: Vec<Mod>,
    selected: Option<usize>,
    ini: Option<IniFile>,
    ini_error: Option<String>,
    edit: Option<Edit>,
    menu: Option<EditMenu>,
    status: String,
    status_err: bool,
    running: bool,
    busy: bool,
    /// Rows shown for the selected mod: entry index and how it is presented.
    rows: Vec<(usize, Rule)>,
    show_advanced: bool,
    /// Entry whose option list is open.
    open_choice: Option<usize>,
    capture: Option<Capture>,
    _capture_task: Option<Task<()>>,
    /// Hovered elements that have a tooltip, innermost last: (element key, text).
    tips: Vec<(SharedString, &'static str)>,
    tip_since: Instant,
    mouse: Point<Pixels>,
    _tip_timer: Option<Task<()>>,
    list_scroll: Smooth,
    page_scroll: Smooth,
    font: SharedString,
    focus: FocusHandle,
    _poll: Task<()>,
    _activation: Option<gpui::Subscription>,
    /// Selected-tab fade, built for the window's current scale factor.
    tab_img: Option<(f32, Arc<RenderImage>)>,
    /// Short BLAKE3 of the enabled mods and their INIs, shown bottom left.
    fp: fingerprint::Fingerprint,
    fp_text: String,
    /// The download picker and what it knows about GitHub releases.
    dl: picker::Downloads,
    /// UPDATE ALL is running: install the next update when the current one is done.
    update_queue: bool,
    /// The MOD MENU page and what Conviction.Sync reports.
    live: live::Live,
    /// The selected mod re-reads its settings while the game runs.
    sel_live: bool,
    /// Where the saves and the user INI are (None until the first look has finished).
    save_paths: Option<saves::Paths>,
    /// Save backups, newest first.
    backups: Vec<saves::Backup>,
    /// PLAY WITH A FRIEND (ZeroTier co-op).
    coop: coop::Coop,
}

impl ModManager {
    fn new(system_dir: PathBuf, font: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scripts = system_dir.join("scripts");
        let dir = system_dir.clone();
        let poll = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1000)).await;
            let d = dir.clone();
            let (running, status) = cx
                .background_executor()
                .spawn(async move {
                    let pids = game::running_pids(&d);
                    (!pids.is_empty(), live::SyncStatus::read(&d.join("scripts"), &pids))
                })
                .await;
            let alive = this.update(cx, |this, cx| {
                // Also picks up files changed outside the manager (cheap: metadata only unless changed).
                let fp_changed = this.refresh_fingerprint();
                this.continue_update_all(cx);
                this.coop_tick(cx);
                let st_changed = this.set_sync_status(status);
                let page_changed = this.live.open && this.live_reload_if_changed();
                if this.running != running || fp_changed || st_changed || page_changed {
                    this.running = running;
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
        });
        // Leaving the window hides the tooltip; coming back picks up edits made elsewhere.
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            this.tips.clear();
            if window.is_window_active() {
                this.reload_if_changed();
                if this.live.open {
                    this.live_reload_if_changed();
                }
            } else {
                this.menu = None;
            }
            cx.notify();
        });
        let mut me = ModManager {
            mods: Vec::new(),
            selected: None,
            ini: None,
            ini_error: None,
            edit: None,
            menu: None,
            status: String::new(),
            status_err: false,
            running: game::is_running(&system_dir),
            busy: false,
            rows: Vec::new(),
            show_advanced: false,
            open_choice: None,
            capture: None,
            _capture_task: None,
            tips: Vec::new(),
            tip_since: Instant::now(),
            mouse: point(px(0.), px(0.)),
            _tip_timer: None,
            list_scroll: Smooth::default(),
            page_scroll: Smooth::default(),
            font,
            focus: cx.focus_handle(),
            _poll: poll,
            _activation: Some(activation),
            tab_img: None,
            fp: Default::default(),
            fp_text: String::new(),
            dl: picker::Downloads::new(&system_dir),
            update_queue: false,
            live: Default::default(),
            sel_live: false,
            save_paths: None,
            backups: Vec::new(),
            coop: coop::Coop::load(),
            system_dir,
            scripts,
        };
        me.mods = mods::scan(&me.scripts);
        me.refresh_fingerprint();
        // Checks GitHub in the background so the "+" row can show how many updates there are.
        me.refresh_downloads(cx);
        me.find_saves(cx);
        if me.mods.is_empty() {
            me.set_status("NO MODS INSTALLED YET: PRESS + TO DOWNLOAD SOME");
        } else {
            me.select(0);
            me.open_live();
        }
        me
    }

    /// Recomputes the setup fingerprint. Returns true if it changed.
    fn refresh_fingerprint(&mut self) -> bool {
        let new = self.fp.compute(&self.scripts);
        std::mem::replace(&mut self.fp_text, new) != self.fp_text
    }

    fn set_status(&mut self, s: impl Into<String>) {
        self.status = s.into();
        self.status_err = false;
    }

    fn set_error(&mut self, s: impl Into<String>) {
        self.status = s.into();
        self.status_err = true;
    }

    fn stem(&self) -> String {
        self.selected.and_then(|i| self.mods.get(i)).map(|m| m.name.clone()).unwrap_or_default()
    }

    fn load_selected(&mut self) {
        self.ini = None;
        self.ini_error = None;
        self.rows.clear();
        self.sel_live = false;
        let Some(m) = self.selected.and_then(|i| self.mods.get(i)) else { return };
        self.sel_live = m.enabled && self.live.reloads(&m.asi_path());
        let Some(path) = m.ini.clone() else { return };
        match IniFile::load(&path) {
            Ok(f) => {
                self.rows = schema::rows(&m.name, &f);
                self.ini = Some(f);
            }
            Err(_) => self.ini_error = Some("CAN'T READ THIS MOD'S SETTINGS".to_string()),
        }
    }

    fn select(&mut self, i: usize) {
        self.commit_edit();
        self.dl.open = false;
        self.live.open = false;
        self.live.drag = None;
        self.selected = Some(i);
        self.show_advanced = false;
        self.open_choice = None;
        self.capture = None;
        self.menu = None;
        self.page_scroll.reset();
        self.load_selected();
    }

    /// The settings file was changed in another program: show what is on disk now.
    fn reload_if_changed(&mut self) {
        if self.edit.is_none() && self.ini.as_ref().is_some_and(|f| f.changed_on_disk()) {
            self.load_selected();
        }
    }

    /// Saves one setting. `id` is an entry id (see `live::FILE`): the selected mod's page or the
    /// MOD MENU page.
    fn write_value(&mut self, id: usize, value: String) {
        if !text::valid_value(&value) {
            self.set_error("THAT VALUE CAN'T BE SAVED");
            return;
        }
        if self.lock_reason(id).is_some() {
            self.set_error("LOCKED RIGHT NOW: HOVER THE LOCK TO SEE WHY");
            return;
        }
        let Some(mi) = self.mod_of(id) else { return };
        let stem = self.mods[mi].name.clone();
        let (slot, idx) = live::split(id);
        let Some(ini) = self.file_mut(id) else { return };
        let result = save_value(ini, idx, &value);
        // Rows hold entry indexes, and a re-read from disk can move them.
        match slot {
            None => {
                if let Some(ini) = &self.ini {
                    self.rows = schema::rows(&stem, ini);
                }
            }
            Some(f) => self.refresh_live_rows(f),
        }
        match result {
            Ok(true) if self.running && !self.applies_live(id) => self.set_status("SAVED: APPLIES THE NEXT TIME THE GAME STARTS"),
            Ok(true) if self.running => self.set_status("SAVED: APPLIED IN THE GAME"),
            Ok(true) => self.set_status("SAVED"),
            Ok(false) => {}
            Err(e) => self.set_error(e),
        }
        self.refresh_fingerprint();
    }

    fn commit_edit(&mut self) {
        self.menu = None;
        if let Some(e) = self.edit.take() {
            self.write_value(e.idx, e.t.text().trim().to_string());
        }
    }

    fn begin_edit(&mut self, idx: usize, window: &mut Window) {
        if self.edit.as_ref().is_some_and(|e| e.idx == idx) {
            return;
        }
        self.commit_edit();
        self.capture = None;
        self.open_choice = None;
        let Some(v) = self.value_of(idx) else { return };
        self.edit = Some(Edit { idx, t: TextEdit::new(&v) });
        window.focus(&self.focus);
    }

    fn toggle_value(&mut self, idx: usize) {
        self.commit_edit();
        let Some(v) = self.value_of(idx) else { return };
        let v = if v.trim() == "0" { "1" } else { "0" };
        self.write_value(idx, v.to_string());
    }

    fn pick_choice(&mut self, idx: usize, value: &str) {
        self.commit_edit();
        self.open_choice = None;
        self.write_value(idx, value.to_string());
    }

    fn start_capture(&mut self, idx: usize, cx: &mut Context<Self>) {
        self.commit_edit();
        self.open_choice = None;
        self.set_status("");
        self.capture = Some(Capture { idx, held: keys::held() });
        self._capture_task = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(8)).await;
            let done = this.update(cx, |this, cx| this.poll_capture(cx)).unwrap_or(true);
            if done {
                break;
            }
        }));
    }

    /// One look at the keyboard while waiting for a binding. Returns true when capture is over.
    fn poll_capture(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(cap) = self.capture.as_mut() else { return true };
        if !keys::app_in_front() {
            cap.held = keys::held();
            return false;
        }
        let mut pressed = None;
        for vk in 1..=255u8 {
            let down = keys::down(vk);
            let was = std::mem::replace(&mut cap.held[vk as usize], down);
            if down && !was && pressed.is_none() && (vk == 0x01 || vk == 0x1B || keys::is_candidate(vk)) {
                pressed = Some(vk);
            }
        }
        let Some(vk) = pressed else { return false };
        let idx = cap.idx;
        match vk {
            // Escape, or a click anywhere: leave the binding as it was.
            0x01 | 0x1B => self.capture = None,
            _ => match keys::name(vk) {
                Some(name) => {
                    self.capture = None;
                    self.write_value(idx, name.clone());
                    if let Some(other) = self.key_used_elsewhere(idx, &name) {
                        self.set_status(format!("{} IS ALSO {other}", keys::label(&name)));
                    }
                }
                None => {
                    self.set_error("THE GAME CAN'T USE THAT KEY");
                    cx.notify();
                    return false;
                }
            },
        }
        cx.notify();
        true
    }

    /// Another key binding (in any mod) already set to `name`, as "MOD: SETTING".
    fn key_used_elsewhere(&self, id: usize, name: &str) -> Option<String> {
        let cur = self.mod_of(id)?;
        let idx = live::split(id).1;
        for (mi, m) in self.mods.iter().enumerate() {
            let loaded;
            let ini = if mi == cur {
                let Some(f) = self.file(id) else { continue };
                f
            } else {
                let Some(f) = m.ini.as_ref().and_then(|p| IniFile::load(p).ok()) else { continue };
                loaded = f;
                &loaded
            };
            for (i, r) in schema::rows(&m.name, ini) {
                let e = &ini.entries[i];
                if r.ctl == Ctl::Key && !(mi == cur && i == idx) && e.value.trim().eq_ignore_ascii_case(name) {
                    return Some(format!("{}: {}", m.title, schema::label(&r, e)));
                }
            }
        }
        None
    }

    fn toggle_mod(&mut self) {
        let Some(i) = self.selected else { return };
        if self.running {
            self.set_error("STOP THE GAME FIRST");
            return;
        }
        let m = &mut self.mods[i];
        let on = !m.enabled;
        match m.set_enabled(on) {
            Ok(()) => self.set_status(""),
            Err(_) => self.set_error("COULDN'T SWITCH THIS MOD"),
        }
        self.refresh_fingerprint();
    }

    // ---- text box keys and clipboard

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = &self.edit {
            let s = e.t.selected_text();
            if !s.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(s));
            }
        }
    }

    fn cut(&mut self, cx: &mut Context<Self>) {
        self.copy(cx);
        if let Some(e) = self.edit.as_mut() {
            e.t.delete_selection();
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else { return };
        let Some(e) = self.edit.as_mut() else { return };
        if !e.t.insert(&text) {
            self.set_error("SOME CHARACTERS CAN'T BE USED");
        }
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        if self.edit.is_none() {
            if ks.key == "escape" && (self.open_choice.is_some() || self.menu.is_some()) {
                self.open_choice = None;
                self.menu = None;
                cx.notify();
            } else if ks.key == "escape" && self.dl.open {
                self.dl.open = false;
                cx.notify();
            }
            return;
        }
        self.menu = None;
        let ctrl = ks.modifiers.control;
        let shift = ks.modifiers.shift;
        // AltGr arrives as Ctrl+Alt: still a typed character.
        let typing = !ctrl || ks.modifiers.alt;
        match ks.key.as_str() {
            "enter" | "tab" => self.commit_edit(),
            "escape" => {
                self.edit = None;
                self.set_status("");
            }
            "a" if ctrl && !ks.modifiers.alt => self.edit.as_mut().unwrap().t.select_all(),
            "c" if ctrl && !ks.modifiers.alt => self.copy(cx),
            "x" if ctrl && !ks.modifiers.alt => self.cut(cx),
            "v" if ctrl && !ks.modifiers.alt => self.paste(cx),
            "left" => self.edit.as_mut().unwrap().t.left(ctrl, shift),
            "right" => self.edit.as_mut().unwrap().t.right(ctrl, shift),
            "home" | "up" => self.edit.as_mut().unwrap().t.home(shift),
            "end" | "down" => self.edit.as_mut().unwrap().t.end(shift),
            "backspace" => self.edit.as_mut().unwrap().t.backspace(ctrl),
            "delete" => self.edit.as_mut().unwrap().t.delete(ctrl),
            _ => {
                let Some(ch) = ks.key_char.clone().filter(|_| typing) else { return };
                if !self.edit.as_mut().unwrap().t.insert(&ch) {
                    self.set_error("SOME CHARACTERS CAN'T BE USED");
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    // ---- tooltips

    fn hover_tip(&mut self, key: SharedString, text: &'static str, on: bool, cx: &mut Context<Self>) {
        let top = self.tips.last().map(|t| t.0.clone());
        self.tips.retain(|t| t.0 != key);
        if on {
            self.tips.push((key, text));
        }
        if self.tips.last().map(|t| t.0.clone()) != top {
            self.tip_since = Instant::now();
            if !self.tips.is_empty() {
                // Redraw once the delay is up, so the tip appears without the mouse moving.
                self._tip_timer = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(TIP_DELAY + Duration::from_millis(5)).await;
                    this.update(cx, |_, cx| cx.notify()).ok();
                }));
            }
        }
        cx.notify();
    }

    // ---- game

    /// Backs up the saves, fixes the pad type, then starts the game, off the UI thread. A failed
    /// backup or fix only shows in the status line; the game still starts.
    fn launch(&mut self, cx: &mut Context<Self>) {
        if self.running || self.busy {
            return;
        }
        self.commit_edit();
        self.busy = true;
        self.set_status("");
        let dir = self.system_dir.clone();
        let paths = self.save_paths.clone();
        cx.spawn(async move |this, cx| {
            let d = dir.clone();
            let (paths, note, launched, list) = cx
                .background_executor()
                .spawn(async move {
                    let paths = backups::current_paths(paths);
                    let note = saves::before_play(&d, &paths);
                    let launched = game::launch(&d);
                    (paths, note, launched, saves::list(&d))
                })
                .await;
            this.update(cx, |this, cx| {
                this.busy = false;
                this.save_paths = Some(paths);
                this.backups = list;
                match launched {
                    Ok(()) => {
                        this.running = true;
                        this.show_note(note);
                    }
                    Err(e) if note.0.is_empty() => this.set_error(e),
                    Err(e) => this.set_error(format!("{e} · {}", note.0)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// A (text, is error) note from `saves::before_play` in the status line.
    fn show_note(&mut self, (text, err): (String, bool)) {
        if err {
            self.set_error(text);
        } else {
            self.set_status(text);
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        if self.running {
            self.run_game_job(false, cx);
        }
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        self.commit_edit();
        self.run_game_job(true, cx);
    }

    /// Stops the game (and optionally launches it again) off the UI thread.
    fn run_game_job(&mut self, relaunch: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.set_status("");
        let dir = self.system_dir.clone();
        let paths = self.save_paths.clone();
        cx.spawn(async move |this, cx| {
            let d = dir.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    if game::is_running(&d) {
                        game::stop(&d);
                        if !game::wait_stopped(&d, 15_000) {
                            return Err("THE GAME DIDN'T CLOSE".to_string());
                        }
                        // Give Windows a moment to release the exe and the plugin files.
                        std::thread::sleep(Duration::from_millis(750));
                    }
                    if relaunch {
                        // Same as PLAY: back up and fix the pad type first.
                        let note = saves::before_play(&d, &backups::current_paths(paths));
                        game::launch(&d).map(|_| note)
                    } else {
                        Ok((String::new(), false))
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.busy = false;
                this.running = game::is_running(&dir) || (relaunch && result.is_ok());
                match result {
                    Ok(note) => this.show_note(note),
                    Err(e) => this.set_error(e),
                }
                if relaunch {
                    this.backups = saves::list(&this.system_dir);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

/// Writes one value, first re-reading the file if another program changed it since it was loaded
/// (so those edits are kept; the same section, key and occurrence gets the new value).
/// Ok(false): it already had that value.
fn save_value(ini: &mut IniFile, mut idx: usize, value: &str) -> Result<bool, &'static str> {
    if ini.changed_on_disk() {
        let (sec, key) = (ini.entries[idx].section.clone(), ini.entries[idx].key.clone());
        let same = |e: &ini::Entry| e.section.eq_ignore_ascii_case(&sec) && e.key.eq_ignore_ascii_case(&key);
        let nth = ini.entries[..idx].iter().filter(|e| same(e)).count();
        let fresh = IniFile::load(&ini.path).map_err(|_| "CAN'T READ THIS MOD'S SETTINGS")?;
        let found = fresh.entries.iter().enumerate().filter(|(_, e)| same(e)).nth(nth).map(|(i, _)| i);
        *ini = fresh;
        idx = found.ok_or("THAT SETTING IS GONE FROM THE FILE")?;
    }
    if ini.entries[idx].value == value {
        return Ok(false);
    }
    ini.set(idx, value);
    ini.save().map(|_| true).map_err(|_| "SAVE FAILED")
}

/// Opens the window and runs until it is closed.
pub fn run(system_dir: PathBuf) {
    Application::new().with_assets(view::Assets).run(move |cx: &mut App| {
        // Zekton is used from the user's installed fonts (its licence does not allow bundling it).
        let font: SharedString = if cx.text_system().all_font_names().iter().any(|n| n.eq_ignore_ascii_case("Zekton")) {
            "Zekton".into()
        } else {
            "Segoe UI".into()
        };
        let bounds = Bounds::centered(None, size(px(1320.), px(860.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some("SCC Mod Manager".into()), ..Default::default() }),
                window_min_size: Some(size(px(960.), px(600.))),
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| ModManager::new(system_dir, font, window, cx));
                window.focus(&view.read(cx).focus.clone());
                view
            },
        )
        .unwrap();
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
