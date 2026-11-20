//! Conviction.Guard's findings in the mod list: a CRASH tag on the mod that crashed the game last
//! time, a CLASH tag on two switched-on mods that change the same game code, a KEYS tag (and a red
//! key field) where two switched-on mods use the same hotkey, and a footer note when a crash
//! happens while the manager is open.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, Context};

use super::view::*;
use super::ModManager;
use crate::guard::{self, Crash, Report, Why};
use crate::i18n::{tr, trf};
use crate::ini::IniFile;
use crate::keys;
use crate::schema::{self, Ctl};

#[derive(Default)]
pub(super) struct GuardState {
    report: Report,
    /// Windows Error Reporting's crash for `report.pid`, when Guard wrote no Crash.txt.
    wer: Option<Crash>,
    /// Process whose WER entry was (being) looked up.
    wer_pid: u32,
    /// Process of the run that was already over when the manager started (not announced).
    boot_pid: Option<u32>,
    /// Process whose crash the footer announced.
    told_pid: u32,
    /// Hotkeys another switched-on mod also uses: (mod, section, key) lowercase -> tooltip.
    key_fields: HashMap<(String, String, String), &'static str>,
    /// Mods with such a hotkey: mod lowercase -> tooltip of its first one.
    key_mods: HashMap<String, &'static str>,
    /// What the hotkeys were last worked out from: each mod's on / off and INI time and size.
    key_sig: Vec<(bool, Option<(std::time::SystemTime, u64)>)>,
}

/// Tooltips are `&'static str`: each distinct text is kept once.
fn intern(s: String) -> &'static str {
    static SEEN: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut seen = SEEN.get_or_init(Default::default).lock().unwrap();
    if let Some(&t) = seen.get(s.as_str()) {
        return t;
    }
    let t: &'static str = Box::leak(s.into_boxed_str());
    seen.insert(t);
    t
}

impl ModManager {
    fn title_of(&self, stem: &str) -> String {
        self.mods.iter().find(|m| m.name.eq_ignore_ascii_case(stem)).map(|m| m.title.clone()).unwrap_or_else(|| stem.to_string())
    }

    fn mod_on(&self, stem: &str) -> bool {
        self.mods.iter().any(|m| m.name.eq_ignore_ascii_case(stem) && m.on())
    }

    fn guard_crash(&self) -> Option<&Crash> {
        self.guard.report.last_crash().or(self.guard.wer.as_ref().filter(|c| c.pid == self.guard.report.pid))
    }

    /// New report from the poll. True if anything shown changed.
    pub(super) fn set_guard(&mut self, report: Report, cx: &mut Context<Self>) -> bool {
        let g = &mut self.guard;
        let changed = g.report != report;
        g.report = report;
        if g.boot_pid.is_none() {
            // Whatever is there when the manager starts is old news: tags only, no footer note.
            g.boot_pid = Some(g.report.pid);
            g.told_pid = g.report.last_crash().map_or(0, |c| c.pid);
        }
        if g.wer.as_ref().is_some_and(|c| c.pid != g.report.pid) {
            g.wer = None;
        }
        // The run is over and Guard wrote no crash report: ask Windows Error Reporting (its entry
        // can take a few seconds to appear).
        let pid = g.report.pid;
        if !self.running && pid != 0 && g.report.last_crash().is_none() && g.wer_pid != pid {
            g.wer_pid = pid;
            cx.spawn(async move |this, cx| {
                for wait in [3u64, 10] {
                    cx.background_executor().timer(Duration::from_secs(wait)).await;
                    if let Some((module, off)) = cx.background_executor().spawn(async move { guard::wer_fault(pid) }).await {
                        this.update(cx, |this, cx| {
                            if this.guard.report.pid == pid {
                                this.guard.wer = Some(this.guard.report.from_wer(pid, &module, off));
                                this.announce_crash();
                                cx.notify();
                            }
                        })
                        .ok();
                        break;
                    }
                }
            })
            .detach();
        }
        let before = self.guard.told_pid;
        self.announce_crash();
        changed || before != self.guard.told_pid
    }

    /// Footer note for a crash that happened while the manager was open.
    fn announce_crash(&mut self) {
        let Some(c) = self.guard_crash().cloned() else { return };
        if c.pid == self.guard.told_pid || Some(c.pid) == self.guard.boot_pid && c.pid != 0 {
            return;
        }
        self.guard.told_pid = c.pid;
        let msg = match &c.culprit {
            Some((m, Why::Own)) => trf("The game crashed in {0}.", &[&self.title_of(m)]),
            Some((m, Why::Patch)) => trf("The game crashed in game code {0} changed.", &[&self.title_of(m)]),
            Some((m, Why::Stack)) => trf("The game crashed while {0} was running.", &[&self.title_of(m)]),
            None => tr("The game crashed.").to_string(),
        };
        self.set_error(msg);
    }

    /// Tooltip for mod `i`'s tag, if it has one: (label, text).
    fn guard_note(&self, i: usize) -> Option<(&'static str, &'static str)> {
        let m = &self.mods[i];
        if !m.on() {
            return None;
        }
        if let Some((who, why)) = self.guard_crash().and_then(|c| c.culprit.as_ref()) {
            if who.eq_ignore_ascii_case(&m.name) {
                let tip = match why {
                    Why::Own => tr("The game crashed in this mod last time."),
                    Why::Patch => tr("The game crashed in game code this mod changed, last time."),
                    Why::Stack => tr("This mod was running when the game crashed last time."),
                };
                return Some((tr("CRASH"), tip));
            }
        }
        let c = self.guard.report.clashes.iter().find(|c| {
            (c.first.eq_ignore_ascii_case(&m.name) && self.mod_on(&c.second)) || (c.second.eq_ignore_ascii_case(&m.name) && self.mod_on(&c.first))
        });
        if let Some(c) = c {
            let tip = if c.first.eq_ignore_ascii_case(&m.name) {
                trf("{0} overwrites game code this mod changed. Turn one of them off.", &[&self.title_of(&c.second)])
            } else {
                trf("Overwrites game code {0} changed. Turn one of them off.", &[&self.title_of(&c.first)])
            };
            return Some((tr("CLASH"), intern(tip)));
        }
        self.guard.key_mods.get(&m.name.to_ascii_lowercase()).map(|t| (tr("KEYS"), *t))
    }

    /// Finds hotkeys bound in two switched-on mods. Reads the INIs: call it when the fingerprint
    /// changes, never while drawing.
    pub(super) fn refresh_key_clashes(&mut self) {
        // key -> (mod, section, ini key, setting name)
        let mut binds: HashMap<String, Vec<(usize, String, String, String)>> = HashMap::new();
        for (mi, m) in self.mods.iter().enumerate() {
            if !m.on() {
                continue;
            }
            let Some(f) = m.ini.as_ref().and_then(|p| IniFile::load(p).ok()) else { continue };
            for (i, r) in schema::rows(&m.name, &f) {
                let e = &f.entries[i];
                if r.ctl != Ctl::Key {
                    continue;
                }
                if let Some(k) = keys::canon(&e.value) {
                    binds.entry(k).or_default().push((mi, e.section.to_ascii_lowercase(), e.key.to_ascii_lowercase(), schema::label(&r, e)));
                }
            }
        }
        let (mut fields, mut mods) = (HashMap::new(), HashMap::new());
        for (k, list) in &binds {
            for a in list {
                let Some(b) = list.iter().find(|b| b.0 != a.0) else { continue };
                let tip = intern(trf("{0} is also {1} in {2}. Change one of them.", &[&keys::label(k), &b.3, &self.mods[b.0].title]));
                let name = self.mods[a.0].name.to_ascii_lowercase();
                fields.insert((name.clone(), a.1.clone(), a.2.clone()), tip);
                mods.entry(name).or_insert(tip);
            }
        }
        self.guard.key_fields = fields;
        self.guard.key_mods = mods;
    }

    /// Re-reads the hotkeys if a mod was switched or an INI changed (file metadata only otherwise).
    /// True if they were re-read.
    pub(super) fn key_clashes_tick(&mut self) -> bool {
        let sig: Vec<_> = self
            .mods
            .iter()
            .map(|m| {
                let meta = m.ini.as_ref().and_then(|p| std::fs::metadata(p).ok());
                (m.on(), meta.and_then(|x| Some((x.modified().ok()?, x.len()))))
            })
            .collect();
        if sig == self.guard.key_sig {
            return false;
        }
        self.guard.key_sig = sig;
        self.refresh_key_clashes();
        true
    }

    /// A settings row's tooltip: the clash for a hotkey another mod also uses, else the setting's.
    pub(super) fn row_tip(&self, id: usize, rule: &schema::Rule) -> &'static str {
        if rule.ctl == Ctl::Key {
            if let Some(t) = self.key_clash(id) {
                return t;
            }
        }
        rule.tip
    }

    /// Tooltip if key setting `id` is also bound in another switched-on mod.
    pub(super) fn key_clash(&self, id: usize) -> Option<&'static str> {
        let m = &self.mods[self.mod_of(id)?];
        let e = self.file(id)?.entries.get(super::live::split(id).1)?;
        let k = (m.name.to_ascii_lowercase(), e.section.to_ascii_lowercase(), e.key.to_ascii_lowercase());
        self.guard.key_fields.get(&k).copied()
    }

    pub(super) fn guard_tag(&self, i: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (label, tip) = self.guard_note(i)?;
        let tag = div()
            .id(("guard", i))
            .flex_shrink_0()
            .px(px(4.))
            .border_1()
            .border_color(c(ERROR))
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(c(ERROR))
            .child(label);
        Some(Self::tipped(format!("guard-{i}"), tip, tag, cx).into_any_element())
    }
}
