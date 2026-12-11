//! The window's state and what the controls do: selecting mods, editing and saving settings, key
//! capture, switching mods on / off, and launching or stopping the game. Rendering is in `view`,
//! the download picker in `picker`, the MOD MENU page (live settings of every mod) in `live`, the
//! SAVES page in `backups`, PLAY WITH A FRIEND (top of MOD MENU) in `coop`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    point, prelude::*, px, size, App, Application, Bounds, ClipboardItem, Context, FocusHandle, KeyDownEvent,
    Pixels, Point, SharedString, Task, TitlebarOptions, Window, WindowBounds, WindowOptions,
};

use crate::i18n::{tr, trf};
use crate::ini::{self, IniFile};
use crate::mods::{self, Mod};
use crate::schema::{self, Ctl, Rule};
use crate::text::{self, TextEdit};
use crate::{fingerprint, game, keys, saves};

mod backups;
mod coop;
mod diagnostics;
mod disk;
mod frame;
mod guard;
mod lang;
mod live;
mod nav;
mod picker;
mod presets;
mod profiles;

/// Sets the language (saved choice, else Windows') before any window exists.
pub(crate) use lang::startup as lang_startup;
pub(crate) mod view;

use view::{Smooth, FX, TIP_DELAY, TIP_WARM};

/// How long a footer message stays (errors a little longer).
const NOTE_LIFE: Duration = Duration::from_secs(5);
const ERROR_LIFE: Duration = Duration::from_secs(9);
/// How long a game PLAY asked Ubisoft Connect to start counts as running before it shows up.
const CONNECT_WAIT: Duration = Duration::from_secs(60);
const CONNECT_NOTE: &str = crate::i18n::mark("UBISOFT CONNECT IS STARTING THE GAME");
const STEAM_NOTE: &str = crate::i18n::mark("STEAM IS STARTING THE GAME");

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
    status_at: Instant,
    /// The footer message is fading out.
    status_fading: bool,
    copying_logs: bool,
    running: bool,
    /// Mods whose ASI was on when the game started (only these can change while it runs).
    loaded: HashSet<String>,
    /// The game isn't in the configured folder: the page asks where it is.
    need_game: bool,
    /// The SAVES page is open.
    saves_open: bool,
    lang: lang::LangMenu,
    /// PROFILES page and the profile list.
    prof: profiles::Profiles,
    /// Bumped on every page switch (restarts the page fade).
    page_gen: u64,
    /// Things that just changed, for their animations: key -> (animation id, when).
    fx: HashMap<SharedString, (u64, Instant)>,
    fx_n: u64,
    /// List row under the mouse (its background fades).
    hovered: Option<SharedString>,
    busy: bool,
    /// Rows shown for the selected mod: entry index and how it is presented.
    rows: Vec<(usize, Rule)>,
    show_advanced: bool,
    /// Entry whose option list is open.
    open_choice: Option<usize>,
    capture: Option<Capture>,
    _capture_task: Option<Task<()>>,
    /// Hovered elements that have a tooltip, innermost last: (element key, text).
    /// Hovered tooltips, innermost last: (key, text, monospaced).
    tips: Vec<(SharedString, SharedString, bool)>,
    tip_since: Instant,
    /// Where the shown tip sits: the pointer when it appeared (it doesn't follow the pointer).
    tip_at: Option<Point<Pixels>>,
    /// When a shown tip last went away: the next one within TIP_WARM shows at once.
    tip_warm: Option<Instant>,
    mouse: Point<Pixels>,
    _tip_timer: Option<Task<()>>,
    list_scroll: Smooth,
    page_scroll: Smooth,
    font: SharedString,
    focus: FocusHandle,
    _poll: Task<()>,
    _activation: Option<gpui::Subscription>,
    /// Selected-tab fade, built for the window's current scale factor.
    fades: Option<view::Fades>,
    /// Short BLAKE3 of the enabled mods and their INIs, shown bottom left.
    fp_text: String,
    /// The download picker and what it knows about GitHub releases.
    dl: picker::Downloads,
    /// UPDATE ALL is running: install the next update when the current one is done.
    update_queue: bool,
    /// The automatic manager update had its one chance this run.
    auto_update_tried: bool,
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
    /// What Conviction.Guard found in the last game run.
    guard: guard::GuardState,
    /// Keyboard focus and what the keys do.
    nav: nav::Nav,
    search: nav::Search,
    /// 4 GB MEMORY: wanted (SCCModManager.ini [Game] LargeAddressAware, on unless set to 0) and
    /// what the exe has (None until looked at).
    laa_want: bool,
    laa: Option<crate::laa::State>,
    /// When PLAY asked Ubisoft Connect to start the game, until the game is up.
    connect_wait: Option<Instant>,
    /// The game exe's build (None: unreadable), read at start and by the poll.
    exe: Option<game::ExeId>,
    /// `fingerprint::disk_stamp` at the last poll.
    disk_stamp: Option<u64>,
    /// `scripts\` should be read again (see `disk`).
    disk_dirty: bool,
    /// What earlier reads found; None while a read runs.
    disk: Option<Box<disk::Disk>>,
    /// Bumped by every change made here: a read that started before it is dropped.
    disk_gen: u64,
    /// A read is queued from a place without a `Context`.
    disk_queued: bool,
    disk_wake: Option<(gpui::AsyncApp, gpui::WeakEntity<Self>)>,
    /// The first read is in.
    disk_ready: bool,
    /// Each mod's master switch: (solo, synced), by mod name.
    masters: HashMap<String, (bool, bool)>,
    frame_stats: frame::Stats,
    cull: view::Cull,
    pace: frame::Pace,
}

impl ModManager {
    fn new(system_dir: PathBuf, found: bool, font: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scripts = system_dir.join("scripts");
        let poll = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1000)).await;
            let Ok((d, frames)) = this.update(cx, |this, _| (this.system_dir.clone(), this.frame_stats.take_line())) else { break };
            // File checks run in the background, not on the UI thread, where they cost a frame
            // every second; the UI thread only swaps the results in.
            let poll_dir = d.clone();
            let (running, status, report, stamp, exe) = cx
                .background_executor()
                .spawn(async move {
                    let pids = game::running_pids(&d);
                    let scripts = d.join("scripts");
                    if let Some(line) = frames {
                        frame::append_log(&scripts, &line);
                    }
                    let stamp = fingerprint::disk_stamp(&scripts);
                    (!pids.is_empty(), live::SyncStatus::read(&scripts, &pids), crate::guard::read(&scripts), stamp, game::read_exe_id(&d))
                })
                .await;
            let alive = this.update(cx, |this, cx| {
                if this.system_dir != poll_dir { return; }
                let running = running || this.connect_pending(running);
                // A game update or file check can swap the exe.
                if this.exe != exe {
                    this.exe = exe;
                    this.disk_dirty = true;
                }
                // Picks up files changed outside the manager, only when something in scripts\ did
                // (or a read that couldn't be shown yet is due again).
                if this.disk_stamp != Some(stamp) || this.disk_dirty {
                    this.disk_stamp = Some(stamp);
                    this.refresh_disk(cx);
                }
                this.continue_update_all(cx);
                this.coop_tick(cx);
                let st_changed = this.set_sync_status(status);
                let guard_changed = this.set_guard(report, cx);
                let note_changed = this.age_status();
                if this.running != running || st_changed || guard_changed || note_changed {
                    if !this.busy {
                        this.set_running(running);
                    }
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
        });
        // Leaving the window hides the tooltip; coming back picks up edits made elsewhere.
        nav::read_motion_setting();
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            this.tips.clear();
            if window.is_window_active() {
                nav::read_motion_setting();
                this.reload_if_changed();
                this.refresh_disk(cx);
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
            status_at: Instant::now(),
            status_fading: false,
            copying_logs: false,
            running: false,
            loaded: HashSet::new(),
            need_game: !found,
            saves_open: false,
            lang: Default::default(),
            prof: Default::default(),
            page_gen: 0,
            fx: HashMap::new(),
            fx_n: 0,
            hovered: None,
            busy: false,
            rows: Vec::new(),
            show_advanced: false,
            open_choice: None,
            capture: None,
            _capture_task: None,
            tips: Vec::new(),
            tip_since: Instant::now(),
            tip_at: None,
            tip_warm: None,
            mouse: point(px(0.), px(0.)),
            _tip_timer: None,
            list_scroll: Smooth::default(),
            page_scroll: Smooth::default(),
            font,
            focus: cx.focus_handle(),
            _poll: poll,
            _activation: Some(activation),
            fades: None,
            fp_text: String::new(),
            dl: picker::Downloads::new(&system_dir),
            update_queue: false,
            auto_update_tried: false,
            live: Default::default(),
            sel_live: false,
            save_paths: None,
            backups: Vec::new(),
            coop: coop::Coop::load(),
            guard: Default::default(),
            nav: Default::default(),
            search: Default::default(),
            laa_want: backups::laa_wanted(),
            laa: None,
            connect_wait: None,
            exe: None,
            disk_stamp: None,
            disk_dirty: true,
            disk: Some(Default::default()),
            disk_gen: 0,
            disk_queued: false,
            disk_wake: Some((cx.to_async(), cx.weak_entity())),
            disk_ready: false,
            masters: HashMap::new(),
            frame_stats: frame::Stats::new(frame::log_wanted()),
            cull: Default::default(),
            pace: Default::default(),
            system_dir,
            scripts,
        };
        if found {
            me.start(cx);
        }
        me
    }

    /// Serializes game/file operations, including downloads that will install files.
    pub(super) fn operation_busy(&self) -> bool {
        self.busy || self.dl.job.is_some() || self.coop.job.is_some()
    }

    /// Reads the game folder: mods, then fingerprint, MOD MENU, saves, and GitHub in the background
    /// (so the "+" button can show how many updates there are).
    fn start(&mut self, cx: &mut Context<Self>) {
        self.load_game_font(cx);
        self.need_game = false;
        self.selected = None;
        // Another folder's Guard report: its old crashes aren't news.
        self.guard = Default::default();
        self.scripts = self.system_dir.join("scripts");
        self.prof = Default::default();
        self.save_paths = None;
        self.backups.clear();
        self.laa = None;
        self.update_queue = false;
        self.load_profiles();
        self.dl = picker::Downloads::new(&self.system_dir);
        self.mods = mods::scan(&self.scripts);
        self.live.files.clear();
        self.disk_ready = false;
        self.set_running(game::is_running(&self.system_dir));
        self.exe = game::read_exe_id(&self.system_dir);
        self.disk_gen += 1;
        self.refresh_disk(cx);
        self.refresh_downloads(cx);
        self.find_saves(cx);
        self.apply_laa(cx);
        if !self.mods.is_empty() {
            self.select(0);
            self.open_live();
        }
    }

    /// Folder dialog (first run, or CHANGE under SAVES); the game root, `src` or `src\system`
    /// is accepted and kept in SCCModManager.ini ([Game] SystemDir).
    pub(super) fn pick_game(&mut self, cx: &mut Context<Self>) {
        if self.running || self.operation_busy() {
            return;
        }
        let initial = game::browse_dir();
        let owner = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() } as usize;
        let picked = cx.foreground_executor().spawn(async move { crate::folder::pick(&initial, owner) });
        cx.spawn(async move |this, cx| {
            let dir = match picked.await {
                Ok(Some(dir)) => dir,
                Ok(None) => return,
                Err(e) => {
                    this.update(cx, |this, cx| { this.set_error(e.to_string()); cx.notify(); }).ok();
                    return;
                }
            };
            this.update(cx, |this, cx| {
                if this.running || this.operation_busy() {
                    return;
                }
                match game::find_system(&dir) {
                    None => this.set_error(trf("NO {0} IN THAT FOLDER", &[&game::GAME_EXE.to_uppercase()])),
                    Some(sys) => {
                        let comment = "; The game's src\\system folder (where Conviction_game.exe is).";
                        if let Err(e) = picker::save_setting("Game", "SystemDir", &sys.display().to_string(), comment) {
                            this.set_error(trf("CAN'T SAVE THE FOLDER: {0}", &[&e]));
                        }
                        if this.system_dir != sys {
                            this.clear_coop_binding();
                        }
                        this.system_dir = sys;
                        this.start(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Switching to a detected/selected game must not require restarting to get its font.
    fn load_game_font(&mut self, cx: &mut Context<Self>) {
        if self.font.as_ref() == "Zekton" { return; }
        let requested = self.system_dir.clone();
        let system = requested.clone();
        cx.spawn(async move |this, cx| {
            let fonts = cx.background_executor().spawn(async move { crate::gamefont::load(&system) }).await;
            if let Some(fonts) = fonts {
                this.update(cx, |this, cx| {
                    if this.system_dir == requested && cx.text_system().add_fonts(fonts.into_iter().map(Into::into).collect()).is_ok() {
                        this.font = "Zekton".into();
                        cx.notify();
                    }
                }).ok();
            }
        }).detach();
    }

    /// Game started or stopped: remembers which mods it loaded and swaps the header buttons.
    fn set_running(&mut self, running: bool) {
        if running && !self.running {
            self.loaded = self.mods.iter().filter(|m| m.enabled).map(|m| m.name.clone()).collect();
        }
        if running != self.running {
            self.kick("game");
        }
        self.running = running;
    }

    /// Ubisoft Connect is still starting the game: it counts as running for up to CONNECT_WAIT.
    fn connect_pending(&mut self, running: bool) -> bool {
        match self.connect_wait {
            Some(t) if !running && t.elapsed() < CONNECT_WAIT => true,
            _ => {
                self.connect_wait = None;
                false
            }
        }
    }

    /// Was this mod's ASI loaded by the running game?
    fn in_game(&self, m: &Mod) -> bool {
        self.running && self.loaded.contains(&m.name)
    }

    /// Marks `key` as just changed: its animation runs on the next frames.
    pub(super) fn kick(&mut self, key: impl Into<SharedString>) {
        self.fx_n += 1;
        self.fx.insert(key.into(), (self.fx_n, Instant::now()));
    }

    /// Animation id for `key` while its change is recent.
    pub(super) fn fx(&self, key: &str) -> Option<u64> {
        self.fx.get(key).filter(|(_, t)| t.elapsed() < FX * 3).map(|(n, _)| *n)
    }

    /// A list row's hover changed (its background fades).
    pub(super) fn hover_row(&mut self, key: SharedString, on: bool) {
        let cur = self.hovered.clone();
        if on && cur.as_ref() != Some(&key) {
            if let Some(old) = cur {
                self.hover_fade(&old);
            }
            self.hover_fade(&key);
            self.hovered = Some(key);
        } else if !on && cur.as_ref() == Some(&key) {
            self.hover_fade(&key);
            self.hovered = None;
        }
    }

    /// Fades a row's hover background, except while a list glides under the pointer: there the
    /// change is instant, since a fade would draw every refresh and override the frame pacer.
    fn hover_fade(&mut self, key: &str) {
        let k = format!("h:{key}");
        if self.gliding() {
            self.fx.remove(k.as_str());
        } else {
            self.kick(k);
        }
    }

    /// A scroll pane is gliding.
    pub(super) fn gliding(&self) -> bool {
        [&self.list_scroll, &self.page_scroll, &self.dl.list_scroll, &self.dl.page_scroll].iter().any(|s| s.moving())
    }

    /// Closes downloads / SAVES: back to the page under them.
    pub(super) fn close_overlay(&mut self) {
        self.new_page();
        self.dl.open = false;
        self.saves_open = false;
        self.prof.open = false;
    }

    /// Leaving a page: finish typing, close menus, scroll to the top, fade the new page in.
    pub(super) fn new_page(&mut self) {
        self.page_gen += 1;
        self.commit_edit();
        self.commit_rename();
        self.open_choice = None;
        self.capture = None;
        self.menu = None;
        self.page_scroll.reset();
    }

    /// Something in `scripts\` was changed here: the fingerprint, hotkey clashes, mod list and
    /// MOD MENU are read again in the background.
    fn refresh_fingerprint(&mut self) {
        self.disk_changed();
    }

    fn set_status(&mut self, s: impl Into<String>) {
        self.note(s.into(), false);
    }

    fn set_error(&mut self, s: impl Into<String>) {
        self.note(s.into(), true);
    }

    fn note(&mut self, s: String, err: bool) {
        if !s.is_empty() {
            self.kick("status");
        }
        self.status = s;
        self.status_err = err;
        self.status_at = Instant::now();
        self.status_fading = false;
    }

    /// Fades the footer message out once it has been up long enough. True if anything changed.
    fn age_status(&mut self) -> bool {
        let life = if self.status_err { ERROR_LIFE } else { NOTE_LIFE };
        if self.status.is_empty() || self.status_at.elapsed() < life {
            return false;
        }
        if self.status_fading {
            self.status.clear();
            self.status_err = false;
        } else {
            self.status_fading = true;
            self.kick("status-out");
        }
        true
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
        self.sel_live = self.loaded.contains(&m.name) && self.live.reloads(&m.asi_path());
        let Some(path) = m.ini.clone() else { return };
        match IniFile::load(&path) {
            Ok(f) => {
                self.rows = schema::rows(&m.name, &f);
                self.ini = Some(f);
            }
            Err(_) => self.ini_error = Some(tr("CAN'T READ THIS MOD'S SETTINGS").to_string()),
        }
    }

    fn select(&mut self, i: usize) {
        if self.prof.switching || self.selected == Some(i) && !self.dl.open && !self.live.open && !self.saves_open && !self.prof.open {
            return;
        }
        self.new_page();
        self.dl.open = false;
        self.live.open = false;
        self.saves_open = false;
        self.prof.open = false;
        self.live.drag = None;
        self.selected = Some(i);
        self.show_advanced = false;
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
        if self.operation_busy() || self.prof.switching {
            self.set_error(tr("LOCKED RIGHT NOW: HOVER THE LOCK TO SEE WHY"));
            return;
        }
        if !text::valid_value(&value) {
            self.set_error(tr("THAT VALUE CAN'T BE SAVED"));
            return;
        }
        if self.lock_reason(id).is_some() {
            self.set_error(tr("LOCKED RIGHT NOW: HOVER THE LOCK TO SEE WHY"));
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
            Ok(true) if self.running && !self.applies_live(id) => self.set_status(tr("APPLIES NEXT START")),
            Ok(_) => {}
            Err(e) => self.set_error(e),
        }
        self.refresh_fingerprint();
    }

    fn commit_edit(&mut self) {
        self.end_slide();
        self.menu = None;
        if let Some(e) = self.edit.take() {
            self.write_value(e.idx, e.t.text().trim().to_string());
        }
    }

    fn begin_edit(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.operation_busy() || self.prof.switching || self.edit.as_ref().is_some_and(|e| e.idx == idx) {
            return;
        }
        self.commit_edit();
        self.capture = None;
        self.open_choice = None;
        self.search.on = false;
        let Some(v) = self.value_of(idx) else { return };
        self.edit = Some(Edit { idx, t: TextEdit::new(&v) });
        // Keys go to the field's own focus stop (Tab / Enter leave it where it was).
        if !self.focus_key(&format!("v:{idx}"), window, cx) {
            window.focus(&self.focus);
        }
    }

    fn toggle_value(&mut self, idx: usize) {
        self.commit_edit();
        let Some(v) = self.value_of(idx) else { return };
        let v = if v.trim() == "0" { "1" } else { "0" };
        self.write_value(idx, v.to_string());
        if self.value_of(idx).is_some_and(|now| now.trim() == v) {
            self.kick(format!("tog{idx}"));
        }
    }

    fn pick_choice(&mut self, idx: usize, value: &str) {
        self.commit_edit();
        if self.open_choice.take() == Some(idx) {
            self.kick(format!("choice{idx}"));
        }
        self.kick(format!("radio{idx}"));
        self.write_value(idx, value.to_string());
    }

    fn start_capture(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.operation_busy() || self.prof.switching {
            return;
        }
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
                        self.set_status(trf("{0} IS ALSO {1}", &[&keys::label(&name), &other]));
                    }
                }
                None => {
                    self.set_error(tr("THE GAME CAN'T USE THAT KEY"));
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
            if mi == cur {
                let Some(ini) = self.file(id) else { continue };
                for (i, r) in schema::rows(&m.name, ini) {
                    let e = &ini.entries[i];
                    if r.ctl == Ctl::Key && i != idx && e.value.trim().eq_ignore_ascii_case(name) {
                        return Some(format!("{}: {}", m.title, schema::label(&r, e)));
                    }
                }
            } else if m.on() {
                // Other mods: their hotkeys as last read in the background.
                let binds = self.guard.binds.get(&m.name).into_iter().flat_map(|b| b.iter());
                if let Some(b) = binds.into_iter().find(|b| b.value.eq_ignore_ascii_case(name)) {
                    return Some(format!("{}: {}", m.title, b.label));
                }
            }
        }
        None
    }

    /// The mod's `master` switch, freshly read: (file, entry, rule).
    fn master_of(&self, i: usize) -> Option<(IniFile, usize, Rule)> {
        let m = &self.mods[i];
        let f = IniFile::load(m.ini.as_ref()?).ok()?;
        let (e, r) = schema::master(&m.name, &f)?;
        Some((f, e, r))
    }

    /// Why mod `i` can't be switched right now (its master is a locked co-op setting). Drawn with
    /// the list, so from what the last background read found.
    pub(super) fn mod_lock(&self, i: usize) -> Option<&'static str> {
        let m = &self.mods[i];
        if !self.running || m.master.is_none() {
            return None;
        }
        let &(solo, synced) = self.masters.get(&m.name)?;
        self.lock_flags(m, solo, synced)
    }

    /// The checkbox: switches the ASI on / off and sets the mod's `master` key if it has one. While
    /// the game runs, the master reaches it at once (through Conviction.Sync) if the game loaded
    /// the mod and the mod re-reads its INI; the ASI change applies next start.
    fn toggle_mod(&mut self, i: usize) {
        if self.operation_busy() || self.prof.switching {
            return;
        }
        self.commit_edit();
        // Deleted or renamed elsewhere since the last read: the list catches up in a moment.
        if !self.mods[i].asi_path().is_file() && !self.mods[i].disabled_path().is_file() {
            self.set_error(tr("COULDN'T SWITCH THIS MOD"));
            self.refresh_fingerprint();
            return;
        }
        let master = self.master_of(i);
        let lock = master.as_ref().filter(|_| self.mods[i].master.is_some()).and_then(|(f, e, _)| self.lock_reason_for(&self.mods[i], f, &f.entries[*e]));
        if let Some(why) = lock {
            self.set_error(why.trim_end_matches('.').to_uppercase());
            return;
        }
        let on = !self.mods[i].on();
        let mut live = false;
        if let Some((mut f, e, r)) = master {
            if let Err(e) = save_value(&mut f, e, if on { "1" } else { "0" }) {
                self.set_error(e);
                return;
            }
            self.mods[i].master = Some(on);
            let m = &self.mods[i];
            let asi = m.asi_path();
            live = self.in_game(m) && !r.restart && self.live.status.as_ref().is_some_and(|s| s.live);
            live = live && self.live.reloads(&asi);
        }
        let has_master = self.mods[i].master.is_some();
        // A failed rename is fine when the master already switched it off.
        if self.mods[i].enabled != on && self.mods[i].set_enabled(on).is_err() && (on || !has_master) {
            self.set_error(tr("COULDN'T SWITCH THIS MOD"));
        } else if self.running && !live {
            self.set_status(tr("APPLIES NEXT START"));
        }
        self.kick(format!("chk{}", self.mods[i].name));
        if self.selected == Some(i) {
            self.load_selected();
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
            self.set_error(tr("SOME CHARACTERS CAN'T BE USED"));
        }
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let m = &ks.modifiers;
        let ctrl = m.control && !m.alt;
        // Waiting for a key binding: every key is the binding.
        if self.capture.is_some() {
            cx.stop_propagation();
            return;
        }
        // Search from anywhere: Ctrl+F / K / L, or / when not typing.
        if ctrl && !m.shift && matches!(ks.key.as_str(), "f" | "k" | "l") {
            self.open_search(window, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.prof.edit.is_some() && self.rename_key(ev, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.search.on {
            self.search_key(ev, window, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.edit.is_none() {
            let used = if ks.key == "escape" && (self.open_choice.is_some() || self.menu.is_some() || self.lang.open) {
                self.open_choice = None;
                self.menu = None;
                self.lang.open = false;
                true
            } else if ks.key == "escape" && (self.dl.open || self.saves_open || self.prof.open) {
                self.close_overlay();
                if let Some(k) = self.list_key() {
                    self.focus_key(&k, window, cx);
                }
                true
            } else {
                self.nav_key(ev, window, cx)
            };
            if used {
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        self.menu = None;
        let ctrl = m.control;
        let shift = m.shift;
        // AltGr arrives as Ctrl+Alt: still a typed character.
        let typing = !ctrl || m.alt;
        match ks.key.as_str() {
            "enter" => self.commit_edit(),
            "tab" => {
                self.commit_edit();
                self.step(!shift, window, cx);
            }
            "escape" => {
                self.edit = None;
                self.set_status("");
            }
            "a" if ctrl && !m.alt => self.edit.as_mut().unwrap().t.select_all(),
            "c" if ctrl && !m.alt => self.copy(cx),
            "x" if ctrl && !m.alt => self.cut(cx),
            "v" if ctrl && !m.alt => self.paste(cx),
            "left" => self.edit.as_mut().unwrap().t.left(ctrl, shift),
            "right" => self.edit.as_mut().unwrap().t.right(ctrl, shift),
            "home" | "up" => self.edit.as_mut().unwrap().t.home(shift),
            "end" | "down" => self.edit.as_mut().unwrap().t.end(shift),
            "backspace" => self.edit.as_mut().unwrap().t.backspace(ctrl),
            "delete" => self.edit.as_mut().unwrap().t.delete(ctrl),
            _ => {
                let Some(ch) = text::key_char(ks).filter(|_| typing) else { return };
                if !self.edit.as_mut().unwrap().t.insert(&ch) {
                    self.set_error(tr("SOME CHARACTERS CAN'T BE USED"));
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Keys while typing in the search box.
    fn search_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let (ctrl, shift) = (ks.modifiers.control, ks.modifiers.shift);
        let t = &mut self.search.t;
        match ks.key.as_str() {
            "enter" | "down" => self.search_done(window, cx),
            "tab" => {
                self.search.on = false;
                self.step(!shift, window, cx);
            }
            "escape" => {
                if self.search.t.text().is_empty() {
                    self.search.on = false;
                } else {
                    self.clear_search();
                    self.search.on = true;
                }
            }
            "a" if ctrl && !ks.modifiers.alt => t.select_all(),
            "c" if ctrl && !ks.modifiers.alt => {
                if t.selection().is_some() {
                    cx.write_to_clipboard(ClipboardItem::new_string(t.selected_text()));
                }
            }
            "v" if ctrl && !ks.modifiers.alt => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    t.insert(&text.replace(['\r', '\n'], " "));
                }
            }
            "left" => t.left(ctrl, shift),
            "right" => t.right(ctrl, shift),
            "home" | "up" => t.home(shift),
            "end" => t.end(shift),
            "backspace" => t.backspace(ctrl),
            "delete" => t.delete(ctrl),
            _ => {
                let typing = !ctrl || ks.modifiers.alt;
                if let Some(ch) = text::key_char(ks).filter(|_| typing) {
                    t.insert(&ch);
                }
            }
        }
        self.search_changed();
    }

    // ---- tooltips

    fn hover_tip(&mut self, key: SharedString, text: SharedString, mono: bool, on: bool, cx: &mut Context<Self>) {
        let top = self.tips.last().map(|t| t.0.clone());
        let shown = top.is_some() && self.tip_at.is_some();
        self.tips.retain(|t| t.0 != key);
        if on {
            self.tips.push((key, text, mono));
        }
        if self.tips.last().map(|t| t.0.clone()) != top {
            let now = Instant::now();
            if shown {
                self.tip_warm = Some(now);
            }
            self.tip_at = None;
            let warm = self.tip_warm.is_some_and(|t| t.elapsed() < TIP_WARM);
            self.tip_since = if warm { now.checked_sub(TIP_DELAY).unwrap_or(now) } else { now };
            if !self.tips.is_empty() && !warm {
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
        if self.running || self.operation_busy() {
            return;
        }
        if self.coop.active().is_some() && !self.coop_mods_ready(false, cx) { return; }
        self.commit_rename();
        self.commit_edit();
        self.busy = true;
        self.set_status("");
        let dir = self.system_dir.clone();
        let paths = self.save_paths.clone();
        let laa_want = self.laa_want;
        cx.spawn(async move |this, cx| {
            let d = dir.clone();
            let (paths, mut note, laa, launched, list) = cx
                .background_executor()
                .spawn(async move {
                    let paths = backups::current_paths(paths);
                    let note = saves::before_play(&d, &paths);
                    // A game update or file check resets the exe: set the flag again first.
                    let laa = crate::laa::apply(&d, laa_want);
                    let launched = game::launch(&d);
                    (paths, note, laa, launched, saves::list(&d))
                })
                .await;
            this.update(cx, |this, cx| {
                this.busy = false;
                this.save_paths = Some(paths);
                this.backups = list;
                match laa {
                    Ok(s) => this.laa = Some(s),
                    Err(e) => note = (if note.0.is_empty() { e } else { format!("{} · {e}", note.0) }, true),
                }
                match launched {
                    Ok((started, warning)) => {
                        if let Some(e) = warning {
                            note = (if note.0.is_empty() { e } else { format!("{} \u{b7} {e}", note.0) }, true);
                        }
                        this.set_running(true);
                        if matches!(started, game::Started::Connect | game::Started::Steam) {
                            this.connect_wait = Some(Instant::now());
                            if note.0.is_empty() {
                                note.0 = tr(if started == game::Started::Steam { STEAM_NOTE } else { CONNECT_NOTE }).into();
                            }
                        }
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
        if self.coop.active().is_some() && !self.coop_mods_ready(false, cx) { return; }
        self.commit_rename();
        self.commit_edit();
        self.run_game_job(true, cx);
    }

    /// Stops the game (and optionally launches it again) off the UI thread.
    fn run_game_job(&mut self, relaunch: bool, cx: &mut Context<Self>) {
        if self.operation_busy() {
            return;
        }
        self.busy = true;
        self.connect_wait = None;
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
                            return Err(tr("THE GAME DIDN'T CLOSE").to_string());
                        }
                        // Give Windows a moment to release the exe and the plugin files.
                        std::thread::sleep(Duration::from_millis(750));
                    }
                    if relaunch {
                        // Same as PLAY: back up and fix the pad type first.
                        let mut note = saves::before_play(&d, &backups::current_paths(paths));
                        game::launch(&d).map(|(s, warning)| {
                            if let Some(e) = warning {
                                note = (if note.0.is_empty() { e } else { format!("{} \u{b7} {e}", note.0) }, true);
                            }
                            (note, Some(s))
                        })
                    } else {
                        Ok(((String::new(), false), None))
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.busy = false;
                if relaunch && result.is_ok() {
                    this.set_running(false); // a fresh game: which mods it loads is read again
                }
                this.set_running(game::is_running(&dir) || (relaunch && result.is_ok()));
                match result {
                    Ok((mut note, started)) => {
                        if matches!(started, Some(game::Started::Connect | game::Started::Steam)) {
                            this.connect_wait = Some(Instant::now());
                            if note.0.is_empty() {
                                note.0 = tr(if started == Some(game::Started::Steam) { STEAM_NOTE } else { CONNECT_NOTE }).into();
                            }
                        }
                        this.show_note(note)
                    }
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
        let fresh = IniFile::load(&ini.path).map_err(|_| tr("CAN'T READ THIS MOD'S SETTINGS"))?;
        let found = fresh.entries.iter().enumerate().filter(|(_, e)| same(e)).nth(nth).map(|(i, _)| i);
        *ini = fresh;
        idx = found.ok_or(tr("THAT SETTING IS GONE FROM THE FILE"))?;
    }
    if ini.entries[idx].value == value {
        return Ok(false);
    }
    // Keep the displayed value unchanged until the atomic save succeeds. Otherwise
    // retrying the same edit after a failed save looks like an unchanged value.
    let mut staged = ini.clone();
    staged.set(idx, value);
    staged.save().map_err(|_| tr("SAVE FAILED"))?;
    *ini = staged;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::save_value;
    use crate::ini::IniFile;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn failed_setting_save_keeps_the_displayed_value_and_can_be_retried() {
        let dir = std::env::temp_dir().join(format!("sccmm-setting-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Test.ini");
        std::fs::write(&path, "[Main]\r\nValue=old\r\n").unwrap();
        let mut ini = IniFile::load(&path).unwrap();
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        assert!(save_value(&mut ini, 0, "new").is_err());
        assert_eq!(ini.entries[0].value, "old");
        drop(lock);
        assert!(std::fs::read_to_string(&path).unwrap().contains("Value=old"));
        assert_eq!(save_value(&mut ini, 0, "new"), Ok(true));
        assert_eq!(ini.entries[0].value, "new");
        assert!(std::fs::read_to_string(&path).unwrap().contains("Value=new"));
        assert_eq!(save_value(&mut ini, 0, "new"), Ok(false));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// Fit the initial client area inside the work area, leaving room for native window borders.
fn initial_bounds(cx: &App) -> Bounds<Pixels> {
    let Some(display) = cx.primary_display() else {
        return Bounds::centered(None, size(px(1320.), px(860.)), cx);
    };
    let mut work = display.bounds();
    unsafe {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            let scale = f32::from(work.size.width) / (info.rcMonitor.right - info.rcMonitor.left) as f32;
            work = Bounds {
                origin: point(px(info.rcWork.left as f32 * scale), px(info.rcWork.top as f32 * scale)),
                size: size(px((info.rcWork.right - info.rcWork.left) as f32 * scale), px((info.rcWork.bottom - info.rcWork.top) as f32 * scale)),
            };
        }
    }
    let client = size(px(1320.).min((work.size.width - px(32.)).max(px(320.))), px(860.).min((work.size.height - px(80.)).max(px(320.))));
    Bounds::centered_at(work.center(), client)
}

/// Native Windows chrome, matching the black client area without replacing system controls.
fn dark_title_bar(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let hwnd = handle.hwnd.get() as *mut std::ffi::c_void;
    let dark = 1i32;
    let black = 0u32;
    let white = 0x00ff_ffffu32;
    // Caption/text colors are supported on Windows 11. Older systems can ignore them.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&dark as *const i32).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR as u32, (&black as *const u32).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR as u32, (&white as *const u32).cast(), 4);
    }
}

/// Opens the window and runs until it is closed.
pub fn run(system_dir: PathBuf, found: bool) {
    lang::startup();
    Application::new().with_assets(view::Assets).run(move |cx: &mut App| {
        // Use an installed Zekton immediately. Once the game location is known, start() loads
        // its archive font in the background without delaying the first window.
        let ts = cx.text_system();
        let zekton = ts.all_font_names().iter().any(|n| n.eq_ignore_ascii_case("Zekton"));
        let font: SharedString = if zekton { "Zekton".into() } else { "Segoe UI".into() };
        let bounds = initial_bounds(cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some("SCC Mod Manager".into()), ..Default::default() }),
                window_min_size: Some(size(px(960.).min(bounds.size.width), px(600.).min(bounds.size.height))),
                ..Default::default()
            },
            move |window, cx| {
                dark_title_bar(window);
                window.observe_window_appearance(|window, _| {
                    // GPUI updates DWM after notifying observers; reapply after that update.
                    window.on_next_frame(|window, _| dark_title_bar(window));
                    window.refresh();
                }).detach();
                let view = cx.new(|cx| ModManager::new(system_dir, found, font, window, cx));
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
