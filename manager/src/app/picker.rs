//! The download picker: the centered "+" under the mod list opens it in place of the settings
//! panel. It lists only what the catalog's repos offer (this repo's mods and the manager, plus the
//! third-party packages in `catalog.json`), lets the player pick a release and installs it.
//! The same data drives the update count on the "+" button.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, svg, Animation, AnimationExt, AnyElement, Context, MouseButton, ScrollWheelEvent, SharedString, Transformation};

use super::view::*;
use super::ModManager;
use crate::catalog::{self, Catalog, Item, Kind, ModInfo};
use crate::github::{Client, Release};
use crate::i18n::{tr, trf};
use crate::install::{self, State};

/// Re-fetch release lists after this long (the picker re-opening also refreshes when stale).
const STALE: Duration = Duration::from_secs(15 * 60);
const VERSIONS_SHOWN: usize = 12;

#[derive(Clone)]
pub(super) enum Fetch {
    Ready(Vec<Release>),
    Failed(String),
}

/// Everything fetched from GitHub in one refresh.
struct Fetched {
    catalog: Option<Catalog>,
    mods: Option<Vec<ModInfo>>,
    releases: HashMap<String, Fetch>,
    /// BLAKE3 of each installed mod ASI, by stem.
    local_hash: HashMap<String, String>,
    errors: Vec<String>,
}

pub(super) struct Job {
    pub id: String,
    pub done: Arc<AtomicU64>,
    pub total: Arc<AtomicU64>,
    pub cancel: Arc<AtomicBool>,
    pub what: &'static str,
}

pub(super) struct Downloads {
    pub open: bool,
    pub catalog: Catalog,
    pub mods: Vec<ModInfo>,
    pub items: Vec<Item>,
    pub releases: HashMap<String, Fetch>,
    pub local_hash: HashMap<String, String>,
    pub state: State,
    pub client: Client,
    pub selected: usize,
    /// Chosen release tag for the selected item (None = newest).
    pub version: Option<String>,
    pub loading: bool,
    pub fetched_at: Option<Instant>,
    pub errors: Vec<String>,
    pub job: Option<Job>,
    pub list_scroll: Smooth,
    pub page_scroll: Smooth,
}

fn key(item: &Item) -> String {
    format!("{}@{}", item.repo.to_ascii_lowercase(), item.tag.as_deref().unwrap_or(""))
}

/// `SCCModManager.ini` next to the exe (also used for [Game] SystemDir).
pub(crate) fn settings_path() -> Option<PathBuf> {
    std::env::current_exe().ok().map(|e| e.with_file_name("SCCModManager.ini"))
}

fn saved_token() -> Option<String> {
    let f = crate::ini::IniFile::load_utf8(&settings_path()?).ok()?;
    f.get("GitHub", "Token").map(str::to_string)
}

fn save_token(token: &str) -> Result<(), String> {
    save_setting("GitHub", "Token", token, "; Personal access token (read access to releases). Needed while the repo is private.")
}

/// `text` with `key=value` (`comment` above it) added at the end of `section`, or in a new section
/// at the end if there is none.
fn add_setting(text: &str, section: &str, key: &str, value: &str, comment: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let head = format!("[{}]", section.to_ascii_lowercase());
    let new = format!("{comment}\r\n{key}={value}\r\n");
    if let Some(h) = lines.iter().position(|l| l.trim().to_ascii_lowercase() == head) {
        let end = lines[h + 1..].iter().position(|l| l.trim_start().starts_with('[')).map_or(lines.len(), |i| h + 1 + i);
        let last = (h..end).rev().find(|&i| !lines[i].trim().is_empty()).unwrap_or(h);
        let mut out = String::new();
        for (i, l) in lines.iter().enumerate() {
            out.push_str(l);
            out.push_str("\r\n");
            if i == last {
                out.push_str(&new);
            }
        }
        return out;
    }
    let mut t = text.to_string();
    if !t.is_empty() && !t.ends_with('\n') {
        t.push_str("\r\n");
    }
    t.push_str(&format!("[{section}]\r\n{new}"));
    t
}

/// Sets `key` in `section` of SCCModManager.ini. A key that isn't there yet is added with `comment`
/// above it, at the end of that section (a new one at the end of the file if there is none).
pub(super) fn save_setting(section: &str, key: &str, value: &str, comment: &str) -> Result<(), String> {
    let p = settings_path().ok_or(tr("NO EXE FOLDER"))?;
    save_setting_to(&p, section, key, value, comment)
}

fn save_setting_to(p: &Path, section: &str, key: &str, value: &str, comment: &str) -> Result<(), String> {
    let mut f = match crate::ini::IniFile::load_utf8(p) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => crate::ini::IniFile::parse(p.to_path_buf(), "", None),
        Err(e) => return Err(e.to_string()),
    };
    let text = if let Some(i) = f.entries.iter().position(|e| e.section.eq_ignore_ascii_case(section) && e.key.eq_ignore_ascii_case(key)) {
        f.set(i, value);
        f.to_text()
    } else {
        add_setting(&f.to_text(), section, key, value, comment)
    };
    install::write_atomic(p, text.as_bytes())
}

impl Downloads {
    /// Rebuilds the rows in the chosen language.
    pub fn relocalize(&mut self) {
        let sel = self.items.get(self.selected).map(|i| i.id.clone());
        self.items = self.catalog.items(&self.mods);
        self.selected = sel.and_then(|s| self.items.iter().position(|i| i.id == s)).unwrap_or(0);
    }

    pub fn new(system: &Path) -> Self {
        let catalog = Catalog::builtin();
        let items = catalog.items(&[]);
        Downloads {
            open: false,
            catalog,
            mods: Vec::new(),
            items,
            releases: HashMap::new(),
            local_hash: HashMap::new(),
            state: State::load(system),
            client: Client::from_env(saved_token().as_deref()),
            selected: 0,
            version: None,
            loading: false,
            fetched_at: None,
            errors: Vec::new(),
            job: None,
            list_scroll: Smooth::default(),
            page_scroll: Smooth::default(),
        }
    }

    pub fn releases_of(&self, item: &Item) -> Option<&Fetch> {
        self.releases.get(&key(item))
    }

    /// Releases of `item` that contain its asset, newest first.
    pub fn versions<'a>(&'a self, item: &'a Item) -> Vec<(&'a Release, &'a crate::github::Asset)> {
        match self.releases_of(item) {
            Some(Fetch::Ready(r)) => r.iter().filter_map(|rel| item.pick_asset(rel).map(|a| (rel, a))).collect(),
            _ => Vec::new(),
        }
    }

    fn latest<'a>(&'a self, item: &'a Item) -> Option<(&'a Release, &'a crate::github::Asset)> {
        let v = self.versions(item);
        v.iter().find(|(r, _)| !r.prerelease).or(v.first()).copied()
    }

    /// (what's installed, newer version to offer). Only installs tracked by the manager (or the
    /// manager itself) count as updatable; a mod built locally is left alone.
    pub fn status(&self, system: &Path, item: &Item) -> (Option<String>, Option<String>) {
        let latest = self.latest(item);
        match &item.kind {
            Kind::Menu => {
                let me = format!("v{}", env!("CARGO_PKG_VERSION"));
                let upd = latest.filter(|(r, _)| catalog::newer(&r.tag, &me)).map(|(r, _)| r.tag.clone());
                (Some(me), upd)
            }
            Kind::Mod { stem, hash, .. } => {
                let tracked = self.state.packages.get(&item.id);
                let present = install::detect(system, item).is_some();
                let same_build = !hash.is_empty() && self.local_hash.get(stem).is_some_and(|h| h == hash);
                match tracked {
                    Some(t) if present => {
                        let upd = latest.filter(|(_, a)| a.id != t.asset_id && !same_build).map(|(r, _)| r.tag.clone());
                        (Some(t.version.clone()), upd)
                    }
                    _ if present => (Some(if same_build { tr("SAME AS LATEST").into() } else { tr("LOCAL BUILD").into() }), None),
                    _ => (None, None),
                }
            }
            Kind::Package => {
                let tracked = self.state.packages.get(&item.id);
                match tracked {
                    Some(t) => {
                        let upd = latest
                            .filter(|(_, a)| a.id != t.asset_id || (!a.updated.is_empty() && a.updated != t.asset_updated))
                            .map(|(r, _)| r.tag.clone());
                        (Some(t.version.clone()), upd)
                    }
                    None => (install::detect(system, item).map(|_| tr("INSTALLED").into()), None),
                }
            }
        }
    }

    pub fn update_count(&self, system: &Path) -> usize {
        self.items.iter().filter(|i| self.status(system, i).1.is_some()).count()
    }
}

/// One refresh: the live catalog, the newest mods.json, every repo's releases, local mod hashes.
fn fetch_all(client: &Client, catalog: &Catalog, system: &Path) -> Fetched {
    let mut out = Fetched { catalog: None, mods: None, releases: HashMap::new(), local_hash: HashMap::new(), errors: Vec::new() };
    match client.file(&catalog.repo, "catalog.json").and_then(|b| Catalog::parse(&b)) {
        Ok(c) => out.catalog = Some(c),
        Err(e) => out.errors.push(e),
    }
    let cat = out.catalog.as_ref().unwrap_or(catalog);
    let mut repos: Vec<(String, Option<String>)> = vec![(cat.repo.clone(), None)];
    for p in &cat.packages {
        if !repos.iter().any(|(r, t)| r.eq_ignore_ascii_case(&p.repo) && *t == p.tag) {
            repos.push((p.repo.clone(), p.tag.clone()));
        }
    }
    for (repo, tag) in repos {
        let k = format!("{}@{}", repo.to_ascii_lowercase(), tag.as_deref().unwrap_or(""));
        let r = client.releases(&repo, tag.as_deref());
        if let Err(e) = &r {
            out.errors.push(e.clone());
        }
        out.releases.insert(k, r.map_or_else(Fetch::Failed, Fetch::Ready));
    }
    // The newest release that has a mods.json says which mods exist and their builds' hashes.
    let own = format!("{}@", cat.repo.to_ascii_lowercase());
    if let Some(Fetch::Ready(rels)) = out.releases.get(&own) {
        if let Some(a) = rels.iter().filter(|r| !r.prerelease).chain(rels.iter()).find_map(|r| r.assets.iter().find(|a| a.name == cat.mods.manifest)) {
            match client.download(a, &mut |_, _| true).and_then(|b| serde_json::from_slice::<Vec<ModInfo>>(&b).map_err(|e| e.to_string())) {
                Ok(m) => out.mods = Some(m),
                Err(e) => out.errors.push(trf("MODS LIST: {0}", &[&e])),
            }
        }
    }
    if let Some(mods) = &out.mods {
        let scripts = system.join("scripts");
        for m in mods {
            for f in [format!("{}.asi", m.stem), format!("{}.asi.disabled", m.stem)] {
                if let Ok(b) = std::fs::read(scripts.join(&f)) {
                    out.local_hash.insert(m.stem.clone(), blake3::hash(&b).to_hex().to_string());
                    break;
                }
            }
        }
    }
    out
}

impl ModManager {
    /// Starts a background refresh (no-op if one is running).
    pub(super) fn refresh_downloads(&mut self, cx: &mut Context<Self>) {
        if self.dl.loading {
            return;
        }
        self.dl.loading = true;
        let client = self.dl.client.clone();
        let catalog = self.dl.catalog.clone();
        let system = self.system_dir.clone();
        let requested = system.clone();
        cx.spawn(async move |this, cx| {
            let f = cx.background_executor().spawn(async move { fetch_all(&client, &catalog, &system) }).await;
            this.update(cx, |this, cx| {
                if this.system_dir != requested { return; }
                let d = &mut this.dl;
                d.loading = false;
                d.fetched_at = Some(Instant::now());
                if let Some(c) = f.catalog {
                    d.catalog = c;
                }
                if let Some(m) = f.mods {
                    d.mods = m;
                }
                d.releases = f.releases;
                d.local_hash = f.local_hash;
                d.errors = f.errors;
                let sel = d.items.get(d.selected).map(|i| i.id.clone());
                d.items = d.catalog.items(&d.mods);
                d.selected = sel.and_then(|s| d.items.iter().position(|i| i.id == s)).unwrap_or(0);
                d.state = State::load(&this.system_dir);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn open_downloads(&mut self, cx: &mut Context<Self>) {
        self.new_page();
        self.saves_open = false;
        self.prof.open = false;
        self.dl.open = true;
        if self.dl.fetched_at.is_none_or(|t| t.elapsed() > STALE) || !self.dl.errors.is_empty() {
            self.refresh_downloads(cx);
        }
    }

    pub(super) fn pick_item(&mut self, i: usize) {
        self.dl.selected = i;
        self.dl.version = None;
        self.dl.page_scroll.reset();
    }

    /// Downloads and installs `item` at `tag` (None = newest) off the UI thread.
    pub(super) fn install_item(&mut self, item_idx: usize, tag: Option<String>, cx: &mut Context<Self>) {
        if self.operation_busy() {
            return;
        }
        let Some(item) = self.dl.items.get(item_idx).cloned() else { return };
        let menu = item.kind == Kind::Menu;
        if self.running && !menu {
            self.set_error(tr("STOP THE GAME FIRST"));
            return;
        }
        let versions = self.dl.versions(&item);
        let pick = match &tag {
            Some(t) => versions.iter().find(|(r, _)| &r.tag == t).copied(),
            None => versions.iter().find(|(r, _)| !r.prerelease).or(versions.first()).copied(),
        };
        let Some((release, asset)) = pick.map(|(r, a)| (r.clone(), a.clone())) else {
            self.set_error(tr("NO DOWNLOAD FOR THAT VERSION"));
            return;
        };
        self.commit_edit();
        self.commit_rename();
        self.capture = None;
        self.open_choice = None;
        let job = Job {
            id: item.id.clone(),
            done: Arc::new(AtomicU64::new(0)),
            total: Arc::new(AtomicU64::new(asset.size)),
            cancel: Arc::new(AtomicBool::new(false)),
            what: tr("DOWNLOADING"),
        };
        let (done, total, cancel) = (job.done.clone(), job.total.clone(), job.cancel.clone());
        self.dl.job = Some(job);
        self.set_status(trf("DOWNLOADING {0} {1}", &[&item.title, &release.tag.to_uppercase()]));
        let client = self.dl.client.clone();
        let system = self.system_dir.clone();
        let paths = self.save_paths.clone();
        cx.spawn(async move |this, cx| {
            // Repaint the progress bar while the download runs.
            let ticker = {
                let this = this.clone();
                cx.spawn(async move |cx| loop {
                    cx.background_executor().timer(Duration::from_millis(100)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                })
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    let bytes = client.download(&asset, &mut |d, t| {
                        done.store(d, Ordering::Relaxed);
                        if let Some(t) = t {
                            total.store(t, Ordering::Relaxed);
                        }
                        !cancel.load(Ordering::Relaxed)
                    })?;
                    if cancel.load(Ordering::Relaxed) {
                        return Err(tr("cancelled").to_string());
                    }
                    if menu {
                        install::self_update(&bytes).map(|_| None)
                    } else {
                        if crate::game::is_running(&system) {
                            return Err(tr("STOP THE GAME FIRST").to_string());
                        }
                        let saved = crate::saves::backup(&system, &super::backups::current_paths(paths));
                        install::install(&system, &item, &release, &asset, &bytes).map(|o| Some(super::backups::with_backup_note(o.summary, saved)))
                    }
                })
                .await;
            drop(ticker);
            this.update(cx, |this, cx| {
                this.dl.job = None;
                match result {
                    Ok(None) => cx.quit(), // the updated manager is starting
                    Ok(Some(s)) => {
                        this.set_status(s);
                        this.after_install();
                    }
                    Err(e) => this.set_error(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn remove_item(&mut self, item_idx: usize, cx: &mut Context<Self>) {
        if self.operation_busy() { return; }
        if self.running {
            self.set_error(tr("STOP THE GAME FIRST"));
            return;
        }
        let Some(item) = self.dl.items.get(item_idx).cloned() else { return };
        self.commit_edit();
        self.commit_rename();
        self.capture = None;
        self.open_choice = None;
        self.busy = true;
        let system = self.system_dir.clone();
        let paths = self.save_paths.clone();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move {
                if crate::game::is_running(&system) {
                    return Err(tr("STOP THE GAME FIRST").to_string());
                }
                let saved = crate::saves::backup(&system, &super::backups::current_paths(paths));
                install::remove(&system, &item).map(|s| super::backups::with_backup_note(s, saved))
            }).await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(s) => { this.set_status(s); this.after_install(); }
                    Err(e) => this.set_error(e),
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    /// Installs every tracked item that has an update, one after another.
    fn update_all(&mut self, cx: &mut Context<Self>) {
        if self.operation_busy() { return; }
        if self.running {
            self.update_queue = false;
            self.set_error(tr("STOP THE GAME FIRST"));
            return;
        }
        let next = (0..self.dl.items.len())
            .find(|&i| self.dl.items[i].kind != Kind::Menu && self.dl.status(&self.system_dir, &self.dl.items[i]).1.is_some());
        if let Some(i) = next {
            self.update_queue = true;
            self.install_item(i, None, cx);
        } else {
            self.update_queue = false;
        }
    }

    /// Picks up new / removed mods and refreshes hashes after an install.
    fn after_install(&mut self) {
        let keep = self.selected.and_then(|i| self.mods.get(i)).map(|m| m.name.clone());
        self.mods = crate::mods::scan(&self.scripts);
        self.selected = keep.and_then(|n| self.mods.iter().position(|m| m.name == n)).or((!self.mods.is_empty()).then_some(0));
        self.load_selected();
        self.dl.state = State::load(&self.system_dir);
        self.backups = crate::saves::list(&self.system_dir);
        let scripts = self.scripts.clone();
        for m in &self.dl.mods {
            let h = [format!("{}.asi", m.stem), format!("{}.asi.disabled", m.stem)]
                .iter()
                .find_map(|f| std::fs::read(scripts.join(f)).ok())
                .map(|b| blake3::hash(&b).to_hex().to_string());
            match h {
                Some(h) => self.dl.local_hash.insert(m.stem.clone(), h),
                None => self.dl.local_hash.remove(&m.stem),
            };
        }
        self.refresh_fingerprint();
    }

    /// Called every poll tick: continues an UPDATE ALL run once the previous install finished.
    pub(super) fn continue_update_all(&mut self, cx: &mut Context<Self>) {
        if self.update_queue && self.dl.job.is_none() && !self.status_err {
            self.update_all(cx);
        } else if self.status_err {
            self.update_queue = false;
        }
    }

    fn paste_token(&mut self, cx: &mut Context<Self>) {
        let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()).map(|t| t.trim().to_string()) else {
            self.set_error(tr("THE CLIPBOARD IS EMPTY"));
            return;
        };
        if t.len() < 20 || t.contains(char::is_whitespace) {
            self.set_error(tr("THAT DOESN'T LOOK LIKE A GITHUB TOKEN"));
            return;
        }
        match save_token(&t) {
            Ok(()) => {
                self.dl.client.token = Some(t);
                self.set_status(tr("TOKEN SAVED"));
                self.refresh_downloads(cx);
            }
            Err(e) => self.set_error(trf("CAN'T SAVE THE TOKEN: {0}", &[&e])),
        }
    }

    fn forget_token(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = save_token("") {
            self.set_error(trf("CAN'T SAVE THE TOKEN: {0}", &[&e]));
            return;
        }
        self.dl.client.token = None;
        self.set_status(tr("TOKEN REMOVED"));
        self.refresh_downloads(cx);
    }

    // ---- rendering

    /// The "+" button under the mod list (with the number of updates).
    pub(super) fn plus_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.dl.open && !self.saves_open && !self.prof.open;
        let n = self.dl.update_count(&self.system_dir);
        let el = div()
            .id("downloads-open")
            .flex_1()
            .h(px(TAB_H))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .cursor_pointer()
            .border_1()
            .border_color(c(if open { RED } else if self.kb_is("downloads-open") { LINE } else { FIELD_BORDER }))
            .text_color(c(if open || self.kb_is("downloads-open") { TEXT } else { MUTED }))
            .hover(|s| s.border_color(c(LINE)).text_color(c(TEXT)))
            .child(div().text_size(px(28.)).line_height(px(28.)).child("+"))
            .when(n > 0, |d| d.child(div().px(px(6.)).bg(c(RED)).text_color(c(TEXT)).text_size(px(14.)).child(if n == 1 { trf("{0} UPDATE", &[&n]) } else { trf("{0} UPDATES", &[&n]) })));
        let el = self.nav("downloads-open", el, cx, move |this, window, cx| {
            if this.dl.open && !this.saves_open && !this.prof.open {
                this.close_overlay();
            } else {
                this.open_downloads(cx);
                this.focus_key(&format!("dl-{}", this.dl.selected), window, cx);
            }
        });
        Self::tipped("downloads-open", tr("Download mods, tools and updates from their GitHub releases."), el, cx)
    }

    fn badge(text: impl Into<SharedString>, color: u32) -> impl IntoElement {
        div().flex_shrink_0().text_size(px(13.)).text_color(c(color)).child(text.into())
    }

    fn picker_row(&self, i: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let item = &self.dl.items[i];
        let selected = self.dl.selected == i;
        let (have, upd) = self.dl.status(&self.system_dir, item);
        let right: AnyElement = match (&upd, &have) {
            (Some(_), _) => Self::badge(tr("UPDATE"), TEXT).into_any_element(),
            (None, Some(v)) => Self::badge(v.to_uppercase(), if selected { TEXT } else { MUTED }).into_any_element(),
            (None, None) => div().into_any_element(),
        };
        let key = SharedString::from(format!("dl-{i}"));
        let el = div()
            .id(("dl", i))
            .relative()
            .h(px(32.))
            .px(px(8.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .text_size(px(18.))
            .cursor_pointer()
            .child(self.row_bg(&key, selected))
            .when(have.is_none() && !selected, |d| d.text_color(c(MUTED)))
            .on_mouse_down(MouseButton::Left, Self::press(cx, move |this, _, _| this.pick_item(i)))
            .child(div().relative().min_w_0().truncate().child(item.title.clone()))
            .child(div().relative().child(right))
            .when(upd.is_some() && !selected, |d| d.border_l_2().border_color(c(RED)));
        let acts = super::nav::Acts {
            press: Some(Rc::new(move |this: &mut Self, window: &mut gpui::Window, cx: &mut Context<Self>| {
                this.pick_item(i);
                this.side(1, window, cx);
            })),
            ..Default::default()
        };
        let el = self.nav_keys(key.clone(), el, cx, acts);
        let tip = crate::schema::intern(&item.tip);
        self.hov(key, tip, el, cx)
    }

    pub(super) fn action_button(
        &self,
        id: impl Into<SharedString>,
        label: String,
        enabled: bool,
        primary: bool,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut gpui::Window, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let id = id.into();
        let lit = enabled && self.kb_is(&id);
        let el = div()
            .id(id.clone())
            .px(px(16.))
            .h(px(36.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .text_size(px(18.))
            .map(|d| match (enabled, primary) {
                (false, _) => d.bg(c(ROW)).text_color(c(DIM)),
                (true, true) => d.bg(c(if lit { RED_HOVER } else { RED })).cursor_pointer().hover(|s| s.bg(c(RED_HOVER))),
                (true, false) => d.bg(c(if lit { RED } else { ROW_HOVER })).cursor_pointer().hover(|s| s.bg(c(RED))),
            })
            .child(label);
        if enabled { self.nav(id, el, cx, on) } else { el }
    }

    /// The selected item: its versions, install / remove, progress. Its name and what it is are in
    /// the list (and its tooltip), so they aren't repeated here.
    fn render_detail(&self, cx: &mut Context<Self>) -> (AnyElement, Option<String>) {
        let d = &self.dl;
        let Some(item) = d.items.get(d.selected) else { return (div().into_any_element(), None) };
        let i = d.selected;
        let have = d.status(&self.system_dir, item).0;
        let versions = d.versions(item);
        let tracked = d.state.packages.contains_key(&item.id);
        let busy = self.operation_busy();
        let chosen = d.version.clone().or_else(|| versions.iter().find(|(r, _)| !r.prerelease).or(versions.first()).map(|(r, _)| r.tag.clone()));
        let installed_tag = match &item.kind {
            Kind::Menu => Some(format!("v{}", env!("CARGO_PKG_VERSION"))),
            _ => d.state.packages.get(&item.id).map(|p| p.version.clone()),
        };

        let mut panel = div().flex().flex_col().gap(px(6.));
        let mut shown_error = None;
        match d.releases_of(item) {
            None => {} // still loading: the spinner under the list says so
            Some(Fetch::Failed(e)) => {
                panel = panel.child(div().text_color(c(ERROR)).child(e.clone()));
                shown_error = Some(e.clone());
            }
            Some(Fetch::Ready(_)) if versions.is_empty() => panel = panel.child(div().text_color(c(MUTED)).child(tr("NO DOWNLOAD FOR THIS YET"))),
            Some(Fetch::Ready(_)) => {
                let mut chips = div().flex().flex_col();
                for (vi, (r, a)) in versions.iter().take(VERSIONS_SHOWN).enumerate() {
                    let on = chosen.as_deref() == Some(r.tag.as_str());
                    let here = installed_tag.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(&r.tag));
                    let tag = r.tag.clone();
                    let label = if r.prerelease { trf("{0} (TEST)", &[&r.tag.to_uppercase()]) } else { r.tag.to_uppercase() };
                    let size = format!("{:.1}", a.size as f64 / 1_048_576.);
                    let tip = crate::schema::intern(&if here {
                        trf("Installed. Released {0} · {1} · {2} MB", &[&r.date, &a.name, &size])
                    } else {
                        trf("Released {0} · {1} · {2} MB", &[&r.date, &a.name, &size])
                    });
                    let group = SharedString::from(format!("ver-g{vi}"));
                    let vkey = format!("ver:{vi}");
                    let lit = self.kb_is(&vkey);
                    let chip = div()
                        .id(("ver", vi))
                        .group(group.clone())
                        .h(px(32.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .text_size(px(16.))
                        .cursor_pointer()
                        .when(!on && !lit, |d| d.text_color(c(MUTED)).hover(|s| s.text_color(c(TEXT))))
                        .child(self.mark(&group, "ver", on, true, lit))
                        .child(label)
                        .when(here, |d| d.child(div().text_size(px(13.)).text_color(c(GREEN)).child(tr("INSTALLED"))));
                    let chip = self.nav(vkey, chip, cx, move |this, _, _| {
                        this.dl.version = Some(tag.clone());
                        this.kick("ver");
                    });
                    chips = chips.child(Self::tipped(SharedString::from(format!("ver-{i}-{vi}")), tip, chip, cx));
                }
                panel = panel.child(chips);
            }
        }

        // Actions.
        let label = match (&item.kind, &chosen) {
            (_, None) => tr("INSTALL").to_string(),
            (Kind::Menu, Some(t)) => trf("UPDATE TO {0} AND RESTART", &[&t.to_uppercase()]),
            (_, Some(t)) if installed_tag.as_deref() == Some(t) => trf("REINSTALL {0}", &[&t.to_uppercase()]),
            (_, Some(t)) if have.is_some() => trf("INSTALL {0} OVER IT", &[&t.to_uppercase()]),
            (_, Some(t)) => trf("INSTALL {0}", &[&t.to_uppercase()]),
        };
        let menu_same = item.kind == Kind::Menu && chosen.as_deref().is_some_and(|t| !catalog::newer(t, env!("CARGO_PKG_VERSION")) && !catalog::newer(env!("CARGO_PKG_VERSION"), t));
        let can_install = chosen.is_some() && !busy && !menu_same && (item.kind == Kind::Menu || !self.running);
        let tag = chosen.clone();
        let mut actions = div().flex().gap(px(8.)).mt(px(8.)).child(self.action_button("dl-install", label, can_install, true, cx, move |this, _, cx| {
            this.install_item(i, tag.clone(), cx)
        }));
        if tracked && item.kind != Kind::Menu {
            actions = actions.child(self.action_button("dl-remove", tr("REMOVE").into(), !busy && !self.running, false, cx, move |this, _, cx| this.remove_item(i, cx)));
        }
        panel = panel.child(actions);
        if self.running && item.kind != Kind::Menu {
            panel = panel.child(div().text_size(px(15.)).text_color(c(MUTED)).child(tr("CLOSE THE GAME TO INSTALL OR REMOVE")));
        }

        // Progress.
        if let Some(j) = d.job.as_ref().filter(|j| j.id == item.id) {
            let (done, total) = (j.done.load(Ordering::Relaxed), j.total.load(Ordering::Relaxed));
            let frac = if total > 0 { (done as f32 / total as f32).clamp(0., 1.) } else { 0. };
            panel = panel
                .child(
                    div()
                        .mt(px(10.))
                        .h(px(6.))
                        .w_full()
                        .bg(c(ROW))
                        .child(div().h_full().w(gpui::relative(frac)).bg(c(RED))),
                )
                .child(div().flex().justify_between().text_size(px(15.)).text_color(c(MUTED)).child(trf(
                    "{0} {1} / {2} MB",
                    &[&j.what,
                    &format!("{:.1}", done as f64 / 1_048_576.),
                    &format!("{:.1}", total as f64 / 1_048_576.)]
                )).child(
                    self.nav(
                        "dl-cancel",
                        div()
                            .id("dl-cancel")
                            .cursor_pointer()
                            .when(self.kb_is("dl-cancel"), |d| d.text_color(c(TEXT)))
                            .hover(|s| s.text_color(c(TEXT)))
                            .child(tr("CANCEL")),
                        cx,
                        |this, _, _| {
                            if let Some(j) = &this.dl.job {
                                j.cancel.store(true, Ordering::Relaxed);
                            }
                            this.update_queue = false;
                        },
                    ),
                ));
        }
        (panel.into_any_element(), shown_error)
    }

    /// UPDATE ALL (when there are updates) and refresh, whose icon spins while GitHub is checked.
    fn picker_tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let d = &self.dl;
        let n = d.update_count(&self.system_dir);
        let icon = svg().path("restart.svg").size(px(18.)).text_color(c(if d.loading { TEXT } else { MUTED }));
        let icon = if d.loading {
            icon.with_animation(
                "spin",
                Animation::new(Duration::from_millis(900)).repeat(),
                |s, t| s.with_transformation(Transformation::rotate(gpui::radians(t * std::f32::consts::TAU))),
            )
            .into_any_element()
        } else {
            icon.into_any_element()
        };
        let refresh = div()
            .id("dl-refresh")
            .w(px(36.))
            .h(px(36.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .bg(c(if !d.loading && self.kb_is("dl-refresh") { ROW_HOVER } else { ROW }))
            .when(!d.loading, |el| el.cursor_pointer().hover(|s| s.bg(c(ROW_HOVER))))
            .child(icon);
        let refresh = if d.loading { refresh } else { self.nav("dl-refresh", refresh, cx, |this, _, cx| this.refresh_downloads(cx)) };
        let refresh = Self::tipped("dl-refresh", if d.loading { tr("Checking GitHub...") } else { tr("Check GitHub again.") }, refresh, cx);
        let mut row = div().flex().gap(px(6.)).mt(px(8.)).pr(px(6.)).justify_end();
        if n > 0 {
            let all = self.action_button("dl-update-all", trf("UPDATE ALL ({0})", &[&n]), !self.operation_busy() && !self.running, true, cx, |this, _, cx| this.update_all(cx));
            row = row.child(all.flex_1().justify_center());
        }
        row.child(refresh)
    }

    /// The picker, drawn where the settings panel normally is.
    pub(super) fn render_downloads(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let d = &self.dl;
        let mut list = div().w_full().flex().flex_col().gap(px(3.)).pr(px(6.)).on_scroll_wheel(cx.listener(
            |this, ev: &ScrollWheelEvent, window, cx| {
                this.mouse_back();
                // Only a new glide or a tip going away needs a frame: a running glide draws itself.
                let draw = this.dl.list_scroll.wheel(ev, window) | !this.tips.is_empty();
                this.tips.clear();
                cx.stop_propagation();
                if draw {
                    cx.notify();
                }
            },
        ));
        for i in 0..d.items.len() {
            list = list.child(self.picker_row(i, cx));
        }

        let mut detail = div().w_full().min_h_full().flex().flex_col().on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, window, cx| {
            this.mouse_back();
            // Only a new glide or a tip going away needs a frame: a running glide draws itself.
            let draw = this.dl.page_scroll.wheel(ev, window) | !this.tips.is_empty();
            this.tips.clear();
            cx.stop_propagation();
            if draw {
                cx.notify();
            }
        }));
        let (item, shown_error) = self.render_detail(cx);
        detail = detail.child(item);
        let own_failed = d.errors.iter().any(|e| e.contains(&self.dl.catalog.repo) || e.contains("TOKEN") || [tr("GITHUB TOKEN REJECTED"), tr("GITHUB RATE LIMIT: TRY AGAIN LATER OR ADD A TOKEN")].iter().any(|t| e.contains(t)));
        if own_failed || d.client.token.is_some() {
            let paste_tip = tr("For private mod repos: copy a GitHub token, then press this.");
            let mut row = div().flex().gap(px(8.)).mt(px(24.));
            let paste = self.action_button("dl-token", tr("PASTE GITHUB TOKEN").into(), true, false, cx, |this, _, cx| this.paste_token(cx));
            row = row.child(Self::tipped("dl-token", paste_tip, paste, cx));
            if d.client.token.is_some() {
                row = row.child(self.action_button("dl-token-forget", tr("FORGET TOKEN").into(), true, false, cx, |this, _, cx| this.forget_token(cx)));
            }
            detail = detail.child(row);
        }
        if !d.loading {
            // Each problem once, and not the one already shown above.
            let mut seen: Vec<&String> = shown_error.iter().collect();
            let mut e = div().mt(px(18.)).flex().flex_col().gap(px(2.)).text_size(px(14.)).text_color(c(ERROR));
            for msg in &d.errors {
                if !seen.contains(&msg) && seen.len() < 5 {
                    seen.push(msg);
                    e = e.child(msg.clone());
                }
            }
            detail = detail.child(e);
        }

        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .pl(px(18.))
            .flex()
            .gap(px(18.))
            .child(
                div()
                    .w(px(300.))
                    .flex_shrink_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(div().id("dl-list").flex_1().min_h(px(0.)).overflow_y_scroll().track_scroll(&d.list_scroll.handle).child(list))
                    .child(self.picker_tools(cx)),
            )
            .child(self.nav_area("#detail", div().id("dl-detail").flex_1().min_w(px(0.)).h_full().overflow_y_scroll().track_scroll(&d.page_scroll.handle).child(detail), cx))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn saving_settings_preserves_unicode_and_refuses_unreadable_files() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("sccmm-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.ini");
        let folder = "C:\\Games\\\u{6e38}\u{620f}\\Sam";
        super::save_setting_to(&path, "Game", "SystemDir", folder, "; folder").unwrap();
        super::save_setting_to(&path, "Manager", "Language", "de", "; language").unwrap();
        super::save_setting_to(&path, "manager", "language", "fr", "; language").unwrap();
        assert_eq!(crate::ini::IniFile::load_utf8(&path).unwrap().get("Game", "SystemDir"), Some(folder));
        let before = std::fs::read(&path).unwrap();
        assert!(std::str::from_utf8(&before).is_ok());
        let handle = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        assert!(super::save_setting_to(&path, "GitHub", "Token", "", "; token").is_err());
        drop(handle);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // Legacy one-byte accents migrate without losing the existing path.
        std::fs::write(&path, b"[Game]\r\nSystemDir=C:\\Andr\xe9\r\n").unwrap();
        super::save_setting_to(&path, "Manager", "Language", "fr", "; language").unwrap();
        assert_eq!(crate::ini::IniFile::load_utf8(&path).unwrap().get("Game", "SystemDir"), Some("C:\\Andr\u{e9}"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn settings_go_into_their_section() {
        let t = "[Game]\r\nSystemDir=C:\\x\r\n\r\n[Coop]\r\n; a\r\nOpen=1\r\n\r\n[GitHub]\r\nToken=\r\n";
        let out = super::add_setting(t, "coop", "Hosted", "ab", "; b");
        assert_eq!(out, "[Game]\r\nSystemDir=C:\\x\r\n\r\n[Coop]\r\n; a\r\nOpen=1\r\n; b\r\nHosted=ab\r\n\r\n[GitHub]\r\nToken=\r\n");
        assert_eq!(super::add_setting("[Game]\r\nX=1", "Coop", "Open", "0", "; c"), "[Game]\r\nX=1\r\n[Coop]\r\n; c\r\nOpen=0\r\n");
    }
}
