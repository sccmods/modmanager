//! Reading `scripts\` off the UI thread: the mod list, the fingerprint, hotkeys and the MOD MENU's
//! files. An INI is read again only when its size or modified time in the directory listing
//! changed. The UI thread only swaps the results in.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use gpui::Context;

use super::guard::{self, KeyMaps};
use super::live::{self, LiveFile, Reloads};
use super::ModManager;
use crate::fingerprint::Fingerprint;
use crate::ini::IniFile;
use crate::mods::{self, Mod};
use crate::schema::{self, Ctl};

/// Modified time and size.
pub(super) type Stamp = Option<(SystemTime, u64)>;

/// A hotkey setting of a mod.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Bind {
    /// The value as stored (trimmed) and in one spelling (None when unbound).
    pub value: String,
    pub canon: Option<String>,
    /// Lower-case section and key.
    pub section: String,
    pub key: String,
    pub label: String,
}

/// What one INI says, kept until its stamp changes.
struct Info {
    stamp: Stamp,
    stem: String,
    m: Option<Mod>,
    binds: Arc<Vec<Bind>>,
    /// The `master` switch's (solo, synced).
    master: Option<(bool, bool)>,
    /// Has rows on the MOD MENU.
    live: bool,
}

impl Info {
    fn new(dir: &Path, stem: &str, f: &IniFile, stamp: Stamp) -> Info {
        let binds = schema::rows(stem, f)
            .into_iter()
            .filter(|(_, r)| r.ctl == Ctl::Key)
            .map(|(i, r)| {
                let e = &f.entries[i];
                Bind {
                    value: e.value.trim().to_string(),
                    canon: crate::keys::canon(&e.value),
                    section: e.section.to_ascii_lowercase(),
                    key: e.key.to_ascii_lowercase(),
                    label: schema::label(&r, e),
                }
            })
            .collect();
        let master = schema::master(stem, f).map(|(i, _)| (schema::solo(f, &f.entries[i]), schema::synced(f, &f.entries[i])));
        Info {
            stamp,
            stem: stem.to_string(),
            m: mods::from_ini(dir, stem, false, f),
            binds: Arc::new(binds),
            master,
            live: !live::live_rows(stem, f).is_empty(),
        }
    }
}

/// A MOD MENU file: the one the page has (same path and stamp), or a fresh read.
pub(super) enum Slot {
    Keep(PathBuf, usize),
    New(LiveFile),
}

/// One look at `scripts\`.
pub(super) struct Scan {
    pub mods: Vec<Mod>,
    pub fp: String,
    pub keys: KeyMaps,
    /// Mod name -> its hotkeys.
    pub binds: HashMap<String, Arc<Vec<Bind>>>,
    /// Mod name -> its master switch's (solo, synced).
    pub masters: HashMap<String, (bool, bool)>,
    pub live: Vec<Slot>,
    /// systemdetection.dll is a LAN fix's.
    pub lan_dll: bool,
}

/// What the last looks found, by INI (lower-case file name).
#[derive(Default)]
pub(super) struct Disk {
    scripts: PathBuf,
    /// Language the INIs' text was read in.
    lang: usize,
    fp: Fingerprint,
    inis: HashMap<String, Info>,
    /// systemdetection.dll's stamp when last checked, and whether it's a LAN fix's.
    lan_dll: (Stamp, bool),
}

impl Disk {
    /// The mod list as `mods::scan` gives it, and the rest. `have`: the MOD MENU's files now and
    /// the stamp each was read at.
    pub fn scan(&mut self, scripts: &Path, exe: Option<crate::game::ExeId>, have: &HashMap<PathBuf, Stamp>, reloads: &Reloads) -> Scan {
        let lang = crate::i18n::current();
        if self.scripts != scripts || self.lang != lang {
            *self = Disk { scripts: scripts.to_path_buf(), lang, ..Default::default() };
        }
        let names: HashMap<String, Stamp> = fs::read_dir(scripts)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok().filter(|m| m.is_file())?;
                Some((e.file_name().into_string().ok()?.to_ascii_lowercase(), Some((m.modified().ok()?, m.len()))))
            })
            .collect();
        let mut seen = HashSet::new();
        let mut list: Vec<(Mod, String, Option<IniFile>)> = Vec::new();
        for (stem, on) in mods::files(scripts) {
            let key = format!("{stem}.ini").to_ascii_lowercase();
            let Some(&stamp) = names.get(&key) else { continue };
            seen.insert(key.clone());
            let fresh = self.inis.get(&key).is_some_and(|i| stamp.is_some() && i.stamp == stamp && i.stem == stem);
            let mut loaded = None;
            if !fresh {
                // Unreadable (e.g. mid-write): what it said last time, read again next time.
                if let Ok(f) = IniFile::load(&scripts.join(format!("{stem}.ini"))) {
                    self.inis.insert(key.clone(), Info::new(scripts, &stem, &f, stamp));
                    loaded = Some(f);
                }
            }
            let mut m = match self.inis.get(&key) {
                Some(i) => match i.m.clone() {
                    Some(m) => m,
                    None => continue,
                },
                // Never read (locked, too big, not text): listed so it can still be switched.
                None => mods::unreadable(scripts, &stem, on),
            };
            m.enabled = on;
            list.push((m, key, loaded));
        }
        self.inis.retain(|k, _| seen.contains(k));
        list.sort_by_cached_key(|(m, ..)| (mods::sort_key(&m.title), m.title.clone(), m.name.clone()));

        let mut slots = Vec::new();
        for (mi, (m, key, loaded)) in list.iter_mut().enumerate() {
            let Some(info) = self.inis.get(key.as_str()) else { continue };
            if !m.on() || !info.live {
                continue;
            }
            let asi = names.get(&format!("{}.asi", m.name).to_ascii_lowercase()).copied().flatten();
            if !live::reload_check(reloads, &m.asi_path(), asi) {
                continue;
            }
            let Some(path) = m.ini.clone() else { continue };
            if loaded.is_none() && info.stamp.is_some() && have.get(&path) == Some(&info.stamp) {
                slots.push(Slot::Keep(path, mi));
                continue;
            }
            let Some(ini) = loaded.take().or_else(|| IniFile::load(&path).ok()) else { continue };
            let rows = live::live_rows(&m.name, &ini);
            if !rows.is_empty() {
                slots.push(Slot::New(LiveFile { m: mi, ini, rows, stamp: info.stamp }));
            }
        }

        let mods: Vec<Mod> = list.into_iter().map(|(m, ..)| m).collect();
        let mut binds = HashMap::new();
        let mut masters = HashMap::new();
        for m in &mods {
            let Some(info) = m.ini.as_ref().and_then(|p| p.file_name()).and_then(|n| self.inis.get(&n.to_string_lossy().to_ascii_lowercase())) else {
                continue;
            };
            binds.insert(m.name.clone(), info.binds.clone());
            if let Some(x) = info.master {
                masters.insert(m.name.clone(), x);
            }
        }
        let system = scripts.parent().unwrap_or(scripts);
        let dll = fs::metadata(system.join("systemdetection.dll")).ok().filter(|m| m.is_file()).and_then(|m| Some((m.modified().ok()?, m.len())));
        if dll != self.lan_dll.0 {
            self.lan_dll = (dll, dll.is_some() && crate::game::lan_dll(system));
        }
        let lan_dll = self.lan_dll.1;
        Scan { keys: guard::key_clashes(&mods, &binds), fp: self.fp.compute(scripts, exe), mods, binds, masters, live: slots, lan_dll }
    }
}

/// Same list entry (nothing shown differs).
fn same_mod(a: &Mod, b: &Mod) -> bool {
    a.name == b.name
        && a.title == b.title
        && a.tip == b.tip
        && a.server == b.server
        && a.experimental == b.experimental
        && a.enabled == b.enabled
        && a.master == b.master
        && a.ini == b.ini
        && a.dir == b.dir
}

impl ModManager {
    /// Something in `scripts\` was just changed here: read it again (results of a look that was
    /// already running are dropped, they may predate the change).
    pub(super) fn disk_changed(&mut self) {
        self.disk_gen += 1;
        self.want_disk();
    }

    /// Reads `scripts\` again soon (from places without a `Context`).
    pub(super) fn want_disk(&mut self) {
        self.disk_dirty = true;
        if self.disk_queued {
            return;
        }
        let Some((app, me)) = self.disk_wake.clone() else { return };
        self.disk_queued = true;
        app.spawn(async move |cx| {
            me.update(cx, |this, cx| {
                this.disk_queued = false;
                this.refresh_disk(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Reads `scripts\` in the background, then shows what changed. If a read is running, another
    /// follows it.
    pub(super) fn refresh_disk(&mut self, cx: &mut Context<Self>) {
        self.disk_dirty = true;
        let Some(mut disk) = self.disk.take() else { return };
        self.disk_dirty = false;
        let gen = self.disk_gen;
        let scripts = self.scripts.clone();
        let exe = self.exe;
        let have: HashMap<PathBuf, Stamp> = self.live.files.iter().map(|f| (f.ini.path.clone(), f.stamp)).collect();
        let reloads = self.live.reload_cache.clone();
        cx.spawn(async move |this, cx| {
            let s = scripts.clone();
            let (disk, scan) = cx
                .background_executor()
                .spawn(async move {
                    let scan = disk.scan(&s, exe, &have, &reloads);
                    (disk, scan)
                })
                .await;
            this.update(cx, |this, cx| {
                this.disk = Some(disk);
                if this.disk_gen != gen || this.scripts != scripts {
                    this.refresh_disk(cx);
                    return;
                }
                // Asked for again meanwhile: read once more (a read that can't be shown yet waits
                // for the poll instead).
                let again = this.disk_dirty;
                if this.apply_scan(scan) {
                    cx.notify();
                }
                if again {
                    this.refresh_disk(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Shows a finished look. True if anything shown changed.
    fn apply_scan(&mut self, s: Scan) -> bool {
        let mut changed = std::mem::replace(&mut self.fp_text, s.fp) != self.fp_text;
        changed |= self.guard.set_keys(s.keys);
        changed |= std::mem::replace(&mut self.guard.lan_dll, s.lan_dll) != s.lan_dll;
        self.guard.binds = s.binds;
        self.masters = s.masters;
        // Not while typing, dragging or choosing: entry ids and rows would move. Retried next second.
        if self.edit.is_some() || self.live.drag.is_some() || self.capture.is_some() || self.open_choice.is_some() {
            self.disk_dirty = true;
            return changed;
        }
        changed |= self.set_mods(s.mods);
        changed |= self.set_live_files(s.live);
        if self.ini.as_ref().is_some_and(|f| f.changed_on_disk()) {
            self.load_selected();
            changed = true;
        }
        changed |= !self.disk_ready;
        self.disk_ready = true;
        if self.prof.settle {
            self.prof.settle = false;
            self.prof.switching = false;
            self.busy = false;
            changed = true;
        }
        changed
    }

    /// A new mod list: the selected mod stays selected if it is still there.
    fn set_mods(&mut self, new: Vec<Mod>) -> bool {
        if self.mods.len() == new.len() && self.mods.iter().zip(&new).all(|(a, b)| same_mod(a, b)) {
            return false;
        }
        let keep = self.selected.and_then(|i| self.mods.get(i)).map(|m| m.name.clone());
        self.mods = new;
        self.selected = keep.as_ref().and_then(|n| self.mods.iter().position(|m| &m.name == n));
        if keep.is_some() && self.selected.is_none() {
            self.ini = None;
            self.ini_error = None;
            self.rows.clear();
            self.sel_live = false;
            if !(self.live.open || self.dl.open || self.saves_open || self.prof.open) {
                self.open_live();
            }
        }
        true
    }

    fn set_live_files(&mut self, slots: Vec<Slot>) -> bool {
        let before: Vec<(PathBuf, usize)> = self.live.files.iter().map(|f| (f.ini.path.clone(), f.m)).collect();
        let mut old: HashMap<PathBuf, LiveFile> = self.live.files.drain(..).map(|f| (f.ini.path.clone(), f)).collect();
        let mut fresh = false;
        for s in slots {
            match s {
                Slot::Keep(p, mi) => match old.remove(&p) {
                    Some(mut f) => {
                        f.m = mi;
                        self.live.files.push(f);
                    }
                    None => self.disk_dirty = true,
                },
                Slot::New(f) => {
                    fresh = true;
                    self.live.files.push(f);
                }
            }
        }
        fresh || self.live.files.iter().map(|f| (&f.ini.path, f.m)).ne(before.iter().map(|(p, m)| (p, *m)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(a: &[Mod], b: &[Mod]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_mod(x, y))
    }

    /// A hand-installed Fusion Fix (an INI with no `;@` lines) is listed under its file name, so
    /// its row gets the CLASH tag; a LAN fix's systemdetection.dll next to the game is seen, and
    /// seen again once the game's own is back.
    #[test]
    fn replaced_tools_are_seen() {
        let root = std::env::temp_dir().join(format!("sccmm-tools-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("scripts");
        fs::create_dir_all(&dir).unwrap();
        let ff = crate::install::FUSION_FIX;
        fs::write(dir.join(format!("{ff}.asi")), b"MZ").unwrap();
        fs::write(dir.join(format!("{ff}.ini")), "[GENERAL]\nSkipIntro = 1\nWindowedMode = 1\n").unwrap();
        let reloads = Reloads::default();
        let mut d = Disk::default();
        let s = d.scan(&dir, None, &HashMap::new(), &reloads);
        assert!(s.mods.iter().any(|m| m.name == ff && m.on()));
        assert!(!s.lan_dll);
        let lan = crate::game::tests::dll(0x5000_0000, &["WS2_32.dll"]);
        fs::write(root.join("systemdetection.dll"), &lan).unwrap();
        assert!(d.scan(&dir, None, &HashMap::new(), &reloads).lan_dll);
        fs::write(root.join("systemdetection.dll"), b"MZ no winsock").unwrap();
        assert!(!d.scan(&dir, None, &HashMap::new(), &reloads).lan_dll);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn follows_the_folder() {
        let dir = std::env::temp_dir().join(format!("sccmm-disk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let ini = |title: &str, on: u32| format!(";@mod title=\"{title}\" tip=\"t\"\n[Main]\n;@ switch master label=\"ON\"\nEnabled={on}\n;@ key label=\"GO\"\nGo=F1\n;@ label=\"X\"\nX=1\n");
        fs::write(dir.join("ConvictionA.asi"), b"a").unwrap();
        fs::write(dir.join("ConvictionA.ini"), ini("A", 1)).unwrap();
        fs::write(dir.join("ConvictionB.asi.disabled"), b"b").unwrap();
        fs::write(dir.join("ConvictionB.ini"), ini("B", 1)).unwrap();
        let reloads = Reloads::default();
        let mut d = Disk::default();
        let s = d.scan(&dir, None, &HashMap::new(), &reloads);
        assert!(same(&s.mods, &mods::scan(&dir)));
        assert_eq!(s.mods.len(), 2);
        assert_eq!(s.binds["ConvictionA"][0].canon.as_deref(), Some("f1"));
        assert!(s.keys.0.is_empty(), "B is off: no clash");

        // A mod copied in, one deleted, one switched in its INI.
        fs::write(dir.join("ConvictionC.asi"), b"c").unwrap();
        fs::write(dir.join("ConvictionC.ini"), ini("C", 1)).unwrap();
        fs::remove_file(dir.join("ConvictionB.asi.disabled")).unwrap();
        fs::write(dir.join("ConvictionA.ini"), ini("A", 0) + "; longer\n").unwrap();
        let s = d.scan(&dir, None, &HashMap::new(), &reloads);
        assert!(same(&s.mods, &mods::scan(&dir)));
        assert_eq!(s.mods.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["ConvictionA", "ConvictionC"]);
        assert_eq!(s.mods[0].master, Some(false));
        assert!(!d.inis.contains_key("convictionb.ini"));
        fs::write(dir.join("ConvictionA.ini"), ini("A", 1)).unwrap();
        let s = d.scan(&dir, None, &HashMap::new(), &reloads);
        assert_eq!(s.keys.1.len(), 2, "A and C both use F1");

        // MOD MENU files: read when new or changed, kept otherwise.
        for n in ["ConvictionA", "ConvictionC"] {
            let asi = dir.join(format!("{n}.asi"));
            let m = fs::metadata(&asi).unwrap();
            reloads.lock().unwrap().insert(asi, (Some((m.modified().unwrap(), m.len())), true));
        }
        let s = d.scan(&dir, None, &HashMap::new(), &reloads);
        let have: HashMap<PathBuf, Stamp> = s
            .live
            .iter()
            .map(|x| match x {
                Slot::New(f) => (f.ini.path.clone(), f.stamp),
                Slot::Keep(..) => panic!("nothing to keep yet"),
            })
            .collect();
        assert_eq!(have.len(), 2);
        let s = d.scan(&dir, None, &have, &reloads);
        assert!(s.live.iter().all(|x| matches!(x, Slot::Keep(..))));
        fs::write(dir.join("ConvictionC.ini"), ini("C", 1).replace("X=1", "X=22")).unwrap();
        let s = d.scan(&dir, None, &have, &reloads);
        assert!(matches!(&s.live[0], Slot::Keep(_, 0)));
        assert!(matches!(&s.live[1], Slot::New(f) if f.ini.get("Main", "X") == Some("22") && f.m == 1));
        let _ = fs::remove_dir_all(&dir);
    }
}
