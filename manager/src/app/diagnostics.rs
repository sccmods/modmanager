use gpui::{ClipboardItem, Context};

use super::ModManager;
use crate::{diagnostics, i18n::{self, tr}};

impl ModManager {
    pub(super) fn copy_logs(&mut self, cx: &mut Context<Self>) {
        if self.copying_logs { return; }
        let system = self.system_dir.clone();
        let snapshot = diagnostics::Snapshot {
            coop_code: self.fp_text.clone(),
            status: self.status.clone(),
            running: self.running,
            language: i18n::CODES[i18n::current()],
            mods: self.mods.iter().map(|m| format!("{}: {}{}{}", m.name,
                if m.enabled { "ON" } else { "OFF" },
                if m.master == Some(false) { " (Enabled=0)" } else { "" },
                if self.loaded.contains(&m.name) { " [enabled at startup]" } else { "" })).collect(),
            coop: self.coop.report_lines(&self.system_dir),
        };
        self.copying_logs = true;
        self.set_status(tr("COPYING LOGS..."));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let dir = system.clone();
            let report = cx.background_executor().spawn(async move { diagnostics::collect(&dir, snapshot) }).await;
            this.update(cx, |this, cx| {
                this.copying_logs = false;
                if this.system_dir == system {
                    cx.write_to_clipboard(ClipboardItem::new_string(report));
                    this.set_status(tr("LOGS COPIED"));
                } else {
                    this.set_error(tr("GAME FOLDER CHANGED: COPY LOGS AGAIN"));
                }
                cx.notify();
            }).ok();
        }).detach();
    }
}
