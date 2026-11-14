//! Conviction.Guard's findings in the mod list: a CRASH tag on the mod that crashed the game last
//! time, a CLASH tag on two switched-on mods that change the same game code, and a footer note
//! when a crash happens while the manager is open.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, Context};

use super::view::*;
use super::ModManager;
use crate::guard::{self, Crash, Report, Why};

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
            Some((m, Why::Own)) => format!("The game crashed in {}.", self.title_of(m)),
            Some((m, Why::Patch)) => format!("The game crashed in game code {} changed.", self.title_of(m)),
            Some((m, Why::Stack)) => format!("The game crashed while {} was running.", self.title_of(m)),
            None => "The game crashed.".to_string(),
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
                    Why::Own => "The game crashed in this mod last time.",
                    Why::Patch => "The game crashed in game code this mod changed, last time.",
                    Why::Stack => "This mod was running when the game crashed last time.",
                };
                return Some(("CRASH", tip));
            }
        }
        let c = self.guard.report.clashes.iter().find(|c| {
            (c.first.eq_ignore_ascii_case(&m.name) && self.mod_on(&c.second)) || (c.second.eq_ignore_ascii_case(&m.name) && self.mod_on(&c.first))
        })?;
        let tip = if c.first.eq_ignore_ascii_case(&m.name) {
            format!("{} overwrites game code this mod changed. Turn one of them off.", self.title_of(&c.second))
        } else {
            format!("Overwrites game code {} changed. Turn one of them off.", self.title_of(&c.first))
        };
        Some(("CLASH", intern(tip)))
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
