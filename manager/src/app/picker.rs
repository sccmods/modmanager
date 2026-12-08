//! The download picker: the centered "+" under the mod list opens it in place of the settings
//! panel. It lists only what the catalog's repos offer (this repo's mods and the manager, plus the
//! third-party packages in `catalog.json`) and the mods of the sources' `scc-*` repos, lets the
//! player pick a release and installs it. SOURCES at the bottom of the list holds the GitHub users
//! and organizations searched for `scc-*` repos; MOD MANAGER holds automatic updates. The same
//! data drives the update count on the "+" button.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, svg, Animation, AnimationExt, AnyElement, Context, MouseButton, ScrollWheelEvent, SharedString, Transformation};

use super::view::*;
use super::ModManager;
use crate::catalog::{self, Catalog, Found, Item, Kind, ModInfo};
use crate::github::{self, Client, Release};
use crate::i18n::{tr, trf};
use crate::install::{self, State};

/// Re-fetch release lists after this long (the picker re-opening also refreshes when stale).
const STALE: Duration = Duration::from_secs(15 * 60);
const VERSIONS_SHOWN: usize = 12;
/// At most this many `scc-*` repos per source, and mods per repo, are read.
const SOURCE_REPOS: usize = 60;
const REPO_MODS: usize = 20;
/// A source repo's `mods.json` bigger than this is refused.
const MODS_LIST_MAX: u64 = 1 << 20;

#[derive(Clone)]
pub(super) enum Fetch {
    Ready(Vec<Release>),
    Failed(String),
}

/// Everything fetched from GitHub in one refresh.
struct Fetched {
    catalog: Option<Catalog>,
    mods: Option<Vec<ModInfo>>,
    found: Vec<Found>,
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
    /// Mods of the sources' `scc-*` repos.
    pub found: Vec<Found>,
    /// Sources the player added ([Sources] Owners), after the catalog's.
    pub sources: Vec<String>,
    /// SOURCES is selected in the list (instead of an item).
    pub sources_open: bool,
    /// The sources changed during a check: check again when it ends.
    pub again: bool,
    /// [Manager] AutoUpdate: a newer manager is installed when it starts (on unless switched off).
    pub auto_update: bool,
    /// [Manager] TestVersions: the manager's pre-releases count as updates.
    pub test_versions: bool,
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

/// Downloads and installs the loader `Downloads::loader_for` picked, after a mod install: the
/// status line's note, which is the loader's summary or why it didn't install.
fn bring_loader(
    client: &Client,
    system: &Path,
    with_loader: Option<Result<(Item, Release, crate::github::Asset), String>>,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Option<String> {
    let r = with_loader?.and_then(|(li, lr, la)| {
        if !progress(0, Some(la.size)) {
            return Err(tr("cancelled").to_string());
        }
        let mut go = true;
        let bytes = client.download(&la, &mut |d, t| {
            go = go && progress(d, t);
            go
        })?;
        if !go {
            return Err(tr("cancelled").to_string());
        }
        install::install(system, &li, &lr, &la, &bytes).map(|o| o.summary)
    });
    Some(r.unwrap_or_else(|e| trf("ASI LOADER NOT INSTALLED: {0}", &[&e])))
}

/// `SCCModManager.ini` next to the exe (also used for [Game] SystemDir).
pub(crate) fn settings_path() -> Option<PathBuf> {
    std::env::current_exe().ok().map(|e| e.with_file_name("SCCModManager.ini"))
}

fn saved_token() -> Option<String> {
    let f = crate::ini::IniFile::load_utf8(&settings_path()?).ok()?;
    f.get("GitHub", "Token").map(str::to_string)
}

/// A 0 / 1 value of SCCModManager.ini; `default` when it isn't set.
fn saved_flag(f: Option<&crate::ini::IniFile>, section: &str, key: &str, default: bool) -> bool {
    match f.and_then(|f| f.get(section, key)).map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => default,
    }
}

/// The sources in [Sources] Owners (comma separated), each once.
fn saved_sources(f: Option<&crate::ini::IniFile>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for owner in f.and_then(|f| f.get("Sources", "Owners")).unwrap_or("").split(',').filter_map(github::parse_owner) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&owner)) {
            out.push(owner);
        }
    }
    out
}

const SOURCES_COMMENT: &str = "; GitHub users / organizations added under + > SOURCES, comma separated: their scc-* repos are offered as mods.";
const AUTO_UPDATE_COMMENT: &str = "; Install a newer SCC Mod Manager when it starts (1 on, 0 off). Going back to an older version switches it off.";
const TEST_VERSIONS_COMMENT: &str = "; Also update the manager to test versions (pre-releases) (1 on, 0 off).";
const AUTO_UPDATED_COMMENT: &str = "; The last version the manager updated itself to when it started: each version is tried once.";

/// The catalog's sources, then the player's, each once.
fn all_sources(catalog: &Catalog, added: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for owner in catalog.sources.iter().chain(added) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(owner)) {
            out.push(owner.clone());
        }
    }
    out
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

/// Saves [Manager] AutoUpdate. Switching it on also forgets the version the last automatic update
/// tried (AutoUpdated), so a manager that went back to an older version updates on the next start.
fn save_auto_update_to(p: &Path, on: bool) -> Result<(), String> {
    if on {
        let tried = crate::ini::IniFile::load_utf8(p).ok().is_some_and(|f| f.get("Manager", "AutoUpdated").is_some_and(|t| !t.trim().is_empty()));
        if tried {
            save_setting_to(p, "Manager", "AutoUpdated", "", AUTO_UPDATED_COMMENT)?;
        }
    }
    save_setting_to(p, "Manager", "AutoUpdate", if on { "1" } else { "0" }, AUTO_UPDATE_COMMENT)
}

impl Downloads {
    /// Rebuilds the rows in the chosen language.
    pub fn relocalize(&mut self) {
        let sel = self.items.get(self.selected).map(|i| i.id.clone());
        self.items = self.catalog.items(&self.mods, &self.found);
        self.selected = sel.and_then(|s| self.items.iter().position(|i| i.id == s)).unwrap_or(0);
    }

    pub fn new(system: &Path) -> Self {
        let catalog = Catalog::builtin();
        let items = catalog.items(&[], &[]);
        let ini = settings_path().and_then(|p| crate::ini::IniFile::load_utf8(&p).ok());
        Downloads {
            open: false,
            catalog,
            mods: Vec::new(),
            found: Vec::new(),
            sources: saved_sources(ini.as_ref()),
            sources_open: false,
            again: false,
            auto_update: saved_flag(ini.as_ref(), "Manager", "AutoUpdate", true),
            test_versions: saved_flag(ini.as_ref(), "Manager", "TestVersions", false),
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

    /// The ASI loader to install along with `item`: without one the game loads no mods, so a mod
    /// brings the loader's newest release when the game has none. Err says why it can't.
    pub fn loader_for(&self, system: &Path, item: &Item) -> Option<Result<(Item, Release, crate::github::Asset), String>> {
        if !matches!(item.kind, Kind::Mod { .. }) || install::loader(system).is_some() {
            return None;
        }
        let l = self.items.iter().find(|i| i.id == install::LOADER_ID)?;
        Some(match self.latest(l) {
            Some((r, a)) => Ok((l.clone(), r.clone(), a.clone())),
            None => Err(match self.releases_of(l) {
                Some(Fetch::Failed(e)) => e.clone(),
                _ => tr("NO DOWNLOAD FOR THAT VERSION").to_string(),
            }),
        })
    }

    /// The manager release to update to: the highest version above this one, a pre-release only
    /// with TEST VERSIONS on. Never a fallback to a pre-release when there is no release.
    pub fn menu_update(&self, item: &Item) -> Option<String> {
        let me = env!("CARGO_PKG_VERSION");
        self.versions(item)
            .into_iter()
            .map(|(r, _)| r)
            .filter(|r| (self.test_versions || !r.prerelease) && catalog::newer(&r.tag, me))
            .max_by(|a, b| catalog::cmp_version(&a.tag, &b.tag))
            .map(|r| r.tag.clone())
    }

    /// Every source: the catalog's, then the player's.
    pub fn all_sources(&self) -> Vec<String> {
        all_sources(&self.catalog, &self.sources)
    }

    /// (what's installed, newer version to offer). Only installs tracked by the manager (or the
    /// manager itself) count as updatable; a mod built locally is left alone.
    pub fn status(&self, system: &Path, item: &Item) -> (Option<String>, Option<String>) {
        let latest = self.latest(item);
        match &item.kind {
            Kind::Menu => (Some(format!("v{}", env!("CARGO_PKG_VERSION"))), self.menu_update(item)),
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

/// One refresh: the live catalog, the newest mods.json, every repo's releases, the sources' mods,
/// local mod hashes.
fn fetch_all(client: &Client, catalog: &Catalog, system: &Path, added: &[String]) -> Fetched {
    let mut out = Fetched { catalog: None, mods: None, found: Vec::new(), releases: HashMap::new(), local_hash: HashMap::new(), errors: Vec::new() };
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
    let cat = cat.clone();
    find_source_mods(client, &cat, added, &mut out);
    let scripts = system.join("scripts");
    let stems: Vec<String> = out.mods.iter().flatten().chain(out.found.iter().map(|f| &f.info)).map(|m| m.stem.clone()).collect();
    for stem in stems {
        for f in [format!("{stem}.asi"), format!("{stem}.asi.disabled")] {
            if let Ok(b) = std::fs::read(scripts.join(&f)) {
                out.local_hash.insert(stem.clone(), blake3::hash(&b).to_hex().to_string());
                break;
            }
        }
    }
    out
}

/// The sources' `scc-*` repos: the newest release of each that has a `mods.json` says which mods
/// it offers. The repos of the mods this repo's release already carries are skipped, so they cost
/// no requests. A mod whose stem is taken (by one of ours or an earlier repo) is left out.
fn find_source_mods(client: &Client, cat: &Catalog, added: &[String], out: &mut Fetched) {
    let bundled = out.mods.clone().unwrap_or_default();
    let covered: HashSet<String> = bundled
        .iter()
        .filter(|m| !m.repo.is_empty())
        .map(|m| catalog::repo_key(&m.repo))
        .chain([catalog::repo_key(&cat.repo)])
        .collect();
    let mut stems: HashSet<String> = bundled.iter().map(|m| m.stem.to_ascii_lowercase()).collect();
    for owner in all_sources(cat, added) {
        let repos = match client.scc_repos(&owner) {
            Ok(r) => r,
            Err(e) => {
                out.errors.push(e);
                continue;
            }
        };
        for repo in repos.into_iter().filter(|r| !covered.contains(&catalog::repo_key(r))).take(SOURCE_REPOS) {
            let rels = match client.releases(&repo, None) {
                Ok(r) => r,
                Err(e) => {
                    out.errors.push(e);
                    continue;
                }
            };
            let manifest = rels.iter().filter(|r| !r.prerelease).chain(rels.iter()).find_map(|r| r.assets.iter().find(|a| a.name == cat.mods.manifest)).cloned();
            out.releases.insert(format!("{}@", repo.to_ascii_lowercase()), Fetch::Ready(rels));
            // No mod released yet.
            let Some(a) = manifest else { continue };
            if a.size > MODS_LIST_MAX {
                out.errors.push(trf("{0}: MODS LIST: {1}", &[&repo, &tr("TOO BIG")]));
                continue;
            }
            let list = client.download(&a, &mut |d, _| d <= MODS_LIST_MAX).and_then(|b| serde_json::from_slice::<Vec<ModInfo>>(&b).map_err(|e| e.to_string()));
            let list = match list {
                Ok(l) => l,
                Err(e) => {
                    out.errors.push(trf("{0}: MODS LIST: {1}", &[&repo, &e]));
                    continue;
                }
            };
            for m in list.into_iter().take(REPO_MODS) {
                if !catalog::valid_stem(&m.stem) || m.title.trim().is_empty() {
                    out.errors.push(trf("{0}: BAD MOD NAME {1}", &[&repo, &m.stem]));
                } else if !stems.insert(m.stem.to_ascii_lowercase()) {
                    out.errors.push(trf("{0}: {1} IS ALREADY ANOTHER MOD'S NAME", &[&repo, &m.stem]));
                } else {
                    out.found.push(Found { repo: repo.clone(), info: m });
                }
            }
        }
    }
}

impl ModManager {
    /// Starts a background refresh (no-op if one is running).
    pub(super) fn refresh_downloads(&mut self, cx: &mut Context<Self>) {
        if self.dl.loading {
            return;
        }
        self.dl.loading = true;
        self.dl.again = false;
        let client = self.dl.client.clone();
        let catalog = self.dl.catalog.clone();
        let added = self.dl.sources.clone();
        let system = self.system_dir.clone();
        let requested = system.clone();
        cx.spawn(async move |this, cx| {
            let f = cx.background_executor().spawn(async move { fetch_all(&client, &catalog, &system, &added) }).await;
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
                d.found = f.found;
                d.releases = f.releases;
                d.local_hash = f.local_hash;
                d.errors = f.errors;
                let sel = d.items.get(d.selected).map(|i| i.id.clone());
                d.items = d.catalog.items(&d.mods, &d.found);
                d.selected = sel.and_then(|s| d.items.iter().position(|i| i.id == s)).unwrap_or(0);
                d.state = State::load(&this.system_dir);
                if d.again {
                    this.refresh_downloads(cx);
                } else {
                    this.auto_update(cx);
                }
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
        self.dl.sources_open = false;
        self.dl.version = None;
        self.dl.page_scroll.reset();
    }

    fn pick_sources(&mut self) {
        self.dl.sources_open = true;
        self.dl.page_scroll.reset();
    }

    /// Once per run, after the first check of GitHub that finishes: installs a newer manager and
    /// restarts it, unless automatic updates are off, the game is running or something else is
    /// going on (then the "+" button just counts the update).
    pub(super) fn auto_update(&mut self, cx: &mut Context<Self>) {
        if self.auto_update_tried {
            return;
        }
        self.auto_update_tried = true;
        if !self.dl.auto_update || self.running || self.operation_busy() || self.edit.is_some() || self.capture.is_some() {
            return;
        }
        let Some(i) = self.dl.items.iter().position(|it| it.kind == Kind::Menu) else { return };
        let Some(tag) = self.dl.menu_update(&self.dl.items[i]) else { return };
        // Each version once: a release whose exe isn't the version it says would restart forever.
        let tried = settings_path().and_then(|p| crate::ini::IniFile::load_utf8(&p).ok()).and_then(|f| f.get("Manager", "AutoUpdated").map(|t| t.trim().to_string()));
        if tried.is_some_and(|t| t.eq_ignore_ascii_case(&tag)) || save_setting("Manager", "AutoUpdated", &tag, AUTO_UPDATED_COMMENT).is_err() {
            return;
        }
        self.install_item(i, Some(tag.clone()), cx);
        if self.dl.job.is_some() {
            self.set_status(trf("UPDATING THE MOD MANAGER TO {0}", &[&tag.to_uppercase()]));
        }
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
        // Going back to an older manager switches automatic updates off first, or the next
        // start would update it again.
        if menu && catalog::newer(env!("CARGO_PKG_VERSION"), &release.tag) && self.dl.auto_update {
            if let Err(e) = save_setting("Manager", "AutoUpdate", "0", AUTO_UPDATE_COMMENT) {
                self.set_error(trf("CAN'T SAVE THE SETTING: {0}", &[&e]));
                return;
            }
            self.dl.auto_update = false;
        }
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
        let with_loader = self.dl.loader_for(&self.system_dir, &item);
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
                    let mut progress = |d: u64, t: Option<u64>| {
                        done.store(d, Ordering::Relaxed);
                        if let Some(t) = t {
                            total.store(t, Ordering::Relaxed);
                        }
                        !cancel.load(Ordering::Relaxed)
                    };
                    let bytes = client.download(&asset, &mut progress)?;
                    if cancel.load(Ordering::Relaxed) {
                        return Err(tr("cancelled").to_string());
                    }
                    if menu {
                        return install::self_update(&bytes).map(|_| None);
                    }
                    if crate::game::is_running(&system) {
                        return Err(tr("STOP THE GAME FIRST").to_string());
                    }
                    let saved = crate::saves::backup(&system, &super::backups::current_paths(paths));
                    let mut summary = install::install(&system, &item, &release, &asset, &bytes).map(|o| super::backups::with_backup_note(o.summary, saved))?;
                    // The mod is in; the loader it needs follows. If that fails, the mod stays.
                    if let Some(s) = bring_loader(&client, &system, with_loader, &mut progress) {
                        summary = format!("{summary} · {s}");
                    }
                    Ok(Some(summary))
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
        for m in self.dl.mods.iter().chain(self.dl.found.iter().map(|f| &f.info)) {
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

    /// Adds the GitHub user or organization on the clipboard as a source.
    fn paste_source(&mut self, cx: &mut Context<Self>) {
        let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) else {
            self.set_error(tr("THE CLIPBOARD IS EMPTY"));
            return;
        };
        let Some(owner) = github::parse_owner(&t) else {
            self.set_error(tr("THAT DOESN'T LOOK LIKE A GITHUB USER OR ORGANIZATION"));
            return;
        };
        if self.dl.all_sources().iter().any(|o| o.eq_ignore_ascii_case(&owner)) {
            self.set_error(trf("{0} IS ALREADY A SOURCE", &[&owner]));
            return;
        }
        let mut list = self.dl.sources.clone();
        list.push(owner.clone());
        match save_setting("Sources", "Owners", &list.join(","), SOURCES_COMMENT) {
            Ok(()) => {
                self.dl.sources = list;
                self.set_status(trf("SOURCE ADDED: {0}", &[&owner]));
                self.dl.again = true;
                self.refresh_downloads(cx);
            }
            Err(e) => self.set_error(trf("CAN'T SAVE THE SOURCES: {0}", &[&e])),
        }
    }

    /// Removes a source the player added, once none of its mods is installed by the manager.
    fn remove_source(&mut self, owner: String, cx: &mut Context<Self>) {
        let prefix = format!("ext:{}/", owner.to_ascii_lowercase());
        if self.dl.state.packages.keys().any(|id| id.to_ascii_lowercase().starts_with(&prefix)) {
            self.set_error(trf("REMOVE THE MODS FROM {0} FIRST", &[&owner]));
            return;
        }
        let list: Vec<String> = self.dl.sources.iter().filter(|o| !o.eq_ignore_ascii_case(&owner)).cloned().collect();
        match save_setting("Sources", "Owners", &list.join(","), SOURCES_COMMENT) {
            Ok(()) => {
                self.dl.sources = list;
                self.set_status(trf("SOURCE REMOVED: {0}", &[&owner]));
                self.dl.again = true;
                self.refresh_downloads(cx);
            }
            Err(e) => self.set_error(trf("CAN'T SAVE THE SOURCES: {0}", &[&e])),
        }
    }

    fn toggle_auto_update(&mut self) {
        let on = !self.dl.auto_update;
        match settings_path().ok_or_else(|| tr("NO EXE FOLDER").to_string()).and_then(|p| save_auto_update_to(&p, on)) {
            Ok(()) => {
                self.dl.auto_update = on;
                self.kick("tog-auto-update");
            }
            Err(e) => self.set_error(trf("CAN'T SAVE THE SETTING: {0}", &[&e])),
        }
    }

    fn toggle_test_versions(&mut self) {
        let on = !self.dl.test_versions;
        match save_setting("Manager", "TestVersions", if on { "1" } else { "0" }, TEST_VERSIONS_COMMENT) {
            Ok(()) => {
                self.dl.test_versions = on;
                self.kick("tog-test-versions");
            }
            Err(e) => self.set_error(trf("CAN'T SAVE THE SETTING: {0}", &[&e])),
        }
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
        let selected = self.dl.selected == i && !self.dl.sources_open;
        let (have, upd) = self.dl.status(&self.system_dir, item);
        let experimental = matches!(item.kind, Kind::Mod { experimental: true, .. });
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
            .child(
                div()
                    .relative()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().min_w_0().truncate().child(item.title.clone()))
                    .when(experimental, |d| d.child(Self::experimental_tag(("dl-exp", i), cx))),
            )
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

    /// SOURCES, under the items: where mods of other people's `scc-*` repos come from.
    fn sources_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.dl.sources_open;
        let n = self.dl.all_sources().len();
        let key = SharedString::from("dl-sources");
        let el = div()
            .id("dl-sources")
            .relative()
            .mt(px(10.))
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
            .when(!selected, |d| d.text_color(c(MUTED)))
            .on_mouse_down(MouseButton::Left, Self::press(cx, |this, _, _| this.pick_sources()))
            .child(div().relative().min_w_0().truncate().child(tr("SOURCES")))
            .child(div().relative().child(Self::badge(n.to_string(), if selected { TEXT } else { MUTED })));
        let acts = super::nav::Acts {
            press: Some(Rc::new(|this: &mut Self, window: &mut gpui::Window, cx: &mut Context<Self>| {
                this.pick_sources();
                this.side(1, window, cx);
            })),
            ..Default::default()
        };
        let el = self.nav_keys(key.clone(), el, cx, acts);
        self.hov(key, tr("GitHub users and organizations whose scc- repos are offered here as mods."), el, cx)
    }

    /// The sources: the built-in ones, the player's (with REMOVE), and PASTE SOURCE.
    fn render_sources(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut panel = div().flex().flex_col().gap(px(6.));
        panel = panel.child(div().text_size(px(15.)).text_color(c(MUTED)).child(tr("Every GitHub repo named scc-... of these users and organizations is offered here as a mod.")));
        let line = |owner: &str| {
            div()
                .relative()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(14.))
                .pl(px(10.))
                .min_h(px(36.))
                .child(self.wide_bg())
                .child(div().relative().flex_1().min_w_0().truncate().text_size(px(17.)).font_family("Consolas").child(format!("github.com/{owner}")))
        };
        let mut list = div().flex().flex_col().gap(px(3.)).mt(px(8.));
        for owner in &self.dl.catalog.sources {
            list = list.child(line(owner).child(div().relative().pr(px(12.)).text_size(px(14.)).text_color(c(MUTED)).child(tr("BUILT IN"))));
        }
        let busy = self.operation_busy();
        for (k, owner) in self.dl.sources.iter().enumerate().filter(|(_, o)| !self.dl.catalog.sources.iter().any(|b| b.eq_ignore_ascii_case(o))) {
            let o = owner.clone();
            let remove = self.action_button(format!("src-rm-{k}"), tr("REMOVE").into(), !busy, false, cx, move |this, _, cx| this.remove_source(o.clone(), cx));
            list = list.child(line(owner).child(div().relative().child(remove)));
        }
        panel = panel.child(list);
        let paste = self.action_button("src-paste", tr("PASTE SOURCE").into(), !busy, true, cx, |this, _, cx| this.paste_source(cx));
        let paste = Self::tipped("src-paste", tr("Copy a GitHub user or organization name, or a link to it, then press this."), paste, cx);
        panel = panel
            .child(div().flex().mt(px(12.)).child(paste))
            .child(div().mt(px(6.)).text_size(px(15.)).text_color(c(YELLOW)).child(tr("Only add people you trust: mods run inside the game.")));
        panel.into_any_element()
    }

    /// One switch of the manager's own settings (under its versions).
    fn menu_toggle(&self, id: &'static str, label: &'static str, tip: &'static str, on: bool, cx: &mut Context<Self>, f: fn(&mut Self)) -> impl IntoElement {
        let group = SharedString::from(format!("{id}-g"));
        let lit = self.kb_is(id);
        let el = div()
            .id(id)
            .group(group.clone())
            .h(px(32.))
            .flex()
            .items_center()
            .gap(px(10.))
            .text_size(px(16.))
            .cursor_pointer()
            .when(!lit, |d| d.text_color(c(MUTED)).hover(|s| s.text_color(c(TEXT))))
            .child(self.mark(&group, &format!("tog-{id}"), on, false, lit))
            .child(label);
        let el = self.nav(id, el, cx, move |this, _, cx| {
            f(this);
            cx.notify();
        });
        Self::tipped(id, tip, el, cx)
    }

    /// UPDATE AUTOMATICALLY and TEST VERSIONS.
    fn menu_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .mt(px(18.))
            .child(self.menu_toggle("auto-update", tr("UPDATE AUTOMATICALLY"), tr("Install a newer version of the manager when it starts."), self.dl.auto_update, cx, Self::toggle_auto_update))
            .child(self.menu_toggle("test-versions", tr("TEST VERSIONS"), tr("Also offer test versions of the manager as updates."), self.dl.test_versions, cx, Self::toggle_test_versions))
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
        // The manager's own page starts at the update it would install (a test version only when asked).
        let menu_pick = if item.kind == Kind::Menu { d.menu_update(item) } else { None };
        let chosen = d.version.clone().or(menu_pick).or_else(|| versions.iter().find(|(r, _)| !r.prerelease).or(versions.first()).map(|(r, _)| r.tag.clone()));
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
        let older = item.kind == Kind::Menu && chosen.as_deref().is_some_and(|t| catalog::newer(env!("CARGO_PKG_VERSION"), t));
        let label = match (&item.kind, &chosen) {
            (_, None) => tr("INSTALL").to_string(),
            (Kind::Menu, Some(t)) if older => trf("GO BACK TO {0} AND RESTART", &[&t.to_uppercase()]),
            (Kind::Menu, Some(t)) => trf("UPDATE TO {0} AND RESTART", &[&t.to_uppercase()]),
            (_, Some(t)) if installed_tag.as_deref() == Some(t) => trf("REINSTALL {0}", &[&t.to_uppercase()]),
            (_, Some(t)) if have.is_some() => trf("INSTALL {0} OVER IT", &[&t.to_uppercase()]),
            (_, Some(t)) => trf("INSTALL {0}", &[&t.to_uppercase()]),
        };
        let menu_same = item.kind == Kind::Menu && chosen.as_deref().is_some_and(|t| !catalog::newer(t, env!("CARGO_PKG_VERSION")) && !catalog::newer(env!("CARGO_PKG_VERSION"), t));
        let can_install = chosen.is_some() && !busy && !menu_same && (item.kind == Kind::Menu || !self.running);
        let tag = chosen.clone();
        let install = self.action_button("dl-install", label, can_install, true, cx, move |this, _, cx| this.install_item(i, tag.clone(), cx));
        let install = if older && self.dl.auto_update {
            Self::tipped("dl-install", tr("An older version: automatic updates get switched off."), install, cx).into_any_element()
        } else {
            install.into_any_element()
        };
        let mut actions = div().flex().gap(px(8.)).mt(px(8.)).child(install);
        if tracked && item.kind != Kind::Menu {
            actions = actions.child(self.action_button("dl-remove", tr("REMOVE").into(), !busy && !self.running, false, cx, move |this, _, cx| this.remove_item(i, cx)));
        }
        panel = panel.child(actions);
        if self.running && item.kind != Kind::Menu {
            panel = panel.child(div().text_size(px(15.)).text_color(c(MUTED)).child(tr("CLOSE THE GAME TO INSTALL OR REMOVE")));
        }
        if item.kind == Kind::Menu {
            panel = panel.child(self.menu_settings(cx));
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
        list = list.child(self.sources_row(cx));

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
        let (item, shown_error) = if d.sources_open { (self.render_sources(cx), None) } else { self.render_detail(cx) };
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
    use crate::catalog::Kind;
    use crate::github::{Asset, Release};

    #[test]
    fn manager_updates_take_test_versions_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("sccmm-upd-{}", std::process::id()));
        let mut d = super::Downloads::new(&dir);
        let menu = d.items.iter().find(|i| i.kind == Kind::Menu).unwrap().clone();
        let rel = |tag: &str, pre: bool| Release {
            tag: tag.into(),
            date: String::new(),
            prerelease: pre,
            assets: vec![Asset { id: 1, name: menu.asset.clone(), size: 1, url: String::new(), browser: String::new(), updated: String::new() }],
        };
        let set = |d: &mut super::Downloads, rels: Vec<Release>, test: bool| {
            d.releases.insert(super::key(&menu), super::Fetch::Ready(rels));
            d.test_versions = test;
            d.menu_update(&menu)
        };
        let all = vec![rel("v99.0.0-rc.1", true), rel("v98.0.0", false), rel("v98.0.0-rc.3", true), rel("v0.0.1", false)];
        assert_eq!(set(&mut d, all.clone(), false).as_deref(), Some("v98.0.0"));
        assert_eq!(set(&mut d, all, true).as_deref(), Some("v99.0.0-rc.1"));
        // No falling back to a test version when there is no newer release.
        assert_eq!(set(&mut d, vec![rel("v99.0.0-rc.1", true), rel("v0.0.1", false)], false), None);
        // Older releases are never an update; a release without the exe doesn't count.
        assert_eq!(set(&mut d, vec![rel("v0.0.1", false)], true), None);
        let mut bare = rel("v97.0.0", false);
        bare.assets[0].name = "other.zip".into();
        assert_eq!(set(&mut d, vec![bare], false), None);
    }

    #[test]
    fn a_mod_brings_the_asi_loader_when_the_game_has_none() {
        let dir = std::env::temp_dir().join(format!("sccmm-loader-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut d = super::Downloads::new(&dir);
        let loader = d.items.iter().find(|i| i.id == crate::install::LOADER_ID).unwrap().clone();
        let mut m = loader.clone();
        m.id = "bloom".into();
        m.kind = Kind::Mod { stem: "Bloom".into(), hash: String::new(), server: false, experimental: false };
        // Its releases aren't known (yet): the mod still installs and says why the loader didn't.
        assert!(matches!(d.loader_for(&dir, &m), Some(Err(_))));
        d.releases.insert(super::key(&loader), super::Fetch::Failed("GITHUB SAID NO".into()));
        assert_eq!(d.loader_for(&dir, &m).unwrap().err().as_deref(), Some("GITHUB SAID NO"));
        let rel = |tag: &str, pre: bool| Release {
            tag: tag.into(),
            date: String::new(),
            prerelease: pre,
            assets: vec![Asset { id: 7, name: loader.asset.clone(), size: 9, url: String::new(), browser: String::new(), updated: String::new() }],
        };
        d.releases.insert(super::key(&loader), super::Fetch::Ready(vec![rel("v9.1.0-beta", true), rel("v9.0.0", false)]));
        let (li, lr, la) = d.loader_for(&dir, &m).unwrap().unwrap();
        assert_eq!((li.id.as_str(), lr.tag.as_str(), la.id), (crate::install::LOADER_ID, "v9.0.0", 7));
        // Packages (the loader itself included) don't bring it, and a game that has a loader, under
        // any of its names, doesn't get a second one.
        assert!(d.loader_for(&dir, &loader).is_none());
        std::fs::write(dir.join("dinput8.dll"), b"MZ ... Ultimate-ASI-Loader ...").unwrap();
        assert!(d.loader_for(&dir, &m).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Live: the loader a first mod brings, downloaded from GitHub without a token, lands in an
    /// empty game folder and comes out again (run with `cargo test -- --ignored`).
    #[test]
    #[ignore]
    fn live_a_first_mod_brings_the_asi_loader() {
        let dir = std::env::temp_dir().join(format!("sccmm-live-loader-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut d = super::Downloads::new(&dir);
        let loader = d.items.iter().find(|i| i.id == crate::install::LOADER_ID).unwrap().clone();
        let anonymous = crate::github::Client::default();
        let rels = anonymous.releases(&loader.repo, loader.tag.as_deref()).unwrap();
        d.releases.insert(super::key(&loader), super::Fetch::Ready(rels));
        let mut m = loader.clone();
        m.id = "bloom".into();
        m.kind = Kind::Mod { stem: "Bloom".into(), hash: String::new(), server: false, experimental: false };
        let (mut first, mut last) = (None, 0);
        let note = super::bring_loader(&anonymous, &dir, d.loader_for(&dir, &m), &mut |done, total| {
            first.get_or_insert((done, total));
            last = done;
            true
        })
        .unwrap();
        assert!(note.starts_with("ASI LOADER V") && note.contains("INSTALLED") && !note.contains("NOT"), "{note}");
        assert!(matches!(first, Some((0, Some(n))) if n > 0) && last > 0, "{first:?} {last}");
        assert_eq!(crate::install::loader(&dir), Some("version.dll"));
        assert!(d.loader_for(&dir, &m).is_none());
        // A cancelled download installs nothing and says so.
        let _ = std::fs::remove_file(dir.join("version.dll"));
        let note = super::bring_loader(&anonymous, &dir, d.loader_for(&dir, &m), &mut |_, _| false).unwrap();
        assert!(note.starts_with("ASI LOADER NOT INSTALLED"), "{note}");
        assert_eq!(crate::install::loader(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manager_settings_and_sources_are_read() {
        let f = crate::ini::IniFile::parse(
            std::path::PathBuf::from("x.ini"),
            "[Manager]\r\nAutoUpdate=0\r\nTestVersions=\r\n[Sources]\r\nOwners=Some-One, https://github.com/other/scc-x ,some-one,,bad name\r\n",
            None,
        );
        assert!(!super::saved_flag(Some(&f), "Manager", "AutoUpdate", true));
        assert!(!super::saved_flag(Some(&f), "Manager", "TestVersions", false));
        assert!(super::saved_flag(Some(&f), "Manager", "Missing", true));
        assert!(super::saved_flag(None, "Manager", "AutoUpdate", true));
        assert_eq!(super::saved_sources(Some(&f)), ["Some-One", "other"]);
        let mut c = crate::catalog::Catalog::builtin();
        c.sources = vec!["sccmods".into()];
        assert_eq!(super::all_sources(&c, &["SCCMODS".into(), "x".into()]), ["sccmods", "x"]);
    }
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
    fn switching_automatic_updates_on_tries_the_newest_version_again() {
        let dir = std::env::temp_dir().join(format!("sccmm-autoupdate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.ini");
        let get = |key: &str| crate::ini::IniFile::load_utf8(&path).unwrap().get("Manager", key).map(str::to_string);
        std::fs::write(&path, "[Manager]\r\n; tried\r\nAutoUpdated=v1.1.2-rc.1\r\nAutoUpdate=0\r\n").unwrap();
        super::save_auto_update_to(&path, true).unwrap();
        assert_eq!((get("AutoUpdate").as_deref(), get("AutoUpdated").as_deref()), (Some("1"), Some("")));
        // Switching it off keeps the version tried.
        std::fs::write(&path, "[Manager]\r\nAutoUpdated=v1.1.3\r\nAutoUpdate=1\r\n").unwrap();
        super::save_auto_update_to(&path, false).unwrap();
        assert_eq!((get("AutoUpdate").as_deref(), get("AutoUpdated").as_deref()), (Some("0"), Some("v1.1.3")));
        // No AutoUpdated key is added when there is none.
        std::fs::write(&path, "[Manager]\r\nAutoUpdate=0\r\n").unwrap();
        super::save_auto_update_to(&path, true).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[Manager]\r\nAutoUpdate=1\r\n");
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
