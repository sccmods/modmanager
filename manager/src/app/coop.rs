//! PLAY WITH A FRIEND: the card at the top of the MOD MENU page. Installs ZeroTier, hosts a
//! private network on this PC (friends who join are let in while the card is open) or joins a
//! friend's, and shows the address the game uses. With the LAN CO-OP mod installed that address
//! is written to `my_ip.txt` next to the game. Network ids live in SCCModManager.ini [Coop].

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, ClipboardItem, Context, SharedString};

use super::picker::{save_setting, settings_path};
use super::view::*;
use super::ModManager;
use crate::i18n::{tr, trf};
use crate::ini::IniFile;
use crate::zerotier::{self as zt, Api, ApiError, Snap};

const POLL: Duration = Duration::from_secs(2);
const STAGE_DOWNLOAD: u64 = 0;
const STAGE_PROMPT: u64 = 1;

pub(super) struct Job {
    pub stage: Arc<AtomicU64>,
    pub done: Arc<AtomicU64>,
    pub total: Arc<AtomicU64>,
    /// Shown for jobs without stages.
    pub what: &'static str,
}

#[derive(Default)]
pub(super) struct Coop {
    pub open: bool,
    pub installed: bool,
    pub token: bool,
    /// Game folder the firewall rules were made for.
    pub firewall_for: String,
    /// Our own network (kept for next time) and the friend's we joined.
    pub hosted: Option<String>,
    pub joined: Option<String>,
    /// Friend's network id, pasted, not joined yet.
    pub paste: Option<String>,
    pub snap: Option<Snap>,
    pub err: Option<ApiError>,
    pub job: Option<Job>,
    polling: bool,
    last_poll: Option<Instant>,
    /// Address last written to my_ip.txt.
    my_ip: Option<String>,
}

fn setting(f: &Option<IniFile>, key: &str) -> Option<String> {
    f.as_ref()?.get("Coop", key).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string)
}

fn store(key: &str, value: &str) -> Result<(), String> {
    let comment = match key {
        "Open" => "; PLAY WITH A FRIEND card unfolded (1) or folded (0).",
        "Firewall" => "; Game folder the co-op firewall rules were made for.",
        "Hosted" => "; Your co-op network, reused each time you host.",
        "Joined" => "; The friend's network you joined.",
        _ => "; Address last written to my_ip.txt (removed again when you leave).",
    };
    save_setting("Coop", key, value, comment)
}

impl Coop {
    pub fn load() -> Coop {
        let f = settings_path().and_then(|p| IniFile::load_utf8(&p).ok());
        Coop {
            open: setting(&f, "Open").as_deref() != Some("0"),
            installed: zt::installed(),
            token: Api::local().is_some(),
            firewall_for: setting(&f, "Firewall").unwrap_or_default(),
            hosted: setting(&f, "Hosted").and_then(|s| zt::clean_network_id(&s)),
            joined: setting(&f, "Joined").and_then(|s| zt::clean_network_id(&s)),
            my_ip: setting(&f, "MyIp"),
            ..Default::default()
        }
    }

    /// The network we're in now: (hosting?, network).
    pub(super) fn active(&self) -> Option<(bool, &zt::Net)> {
        let nets = &self.snap.as_ref()?.nets;
        let find = |id: &Option<String>| id.as_ref().and_then(|id| nets.iter().find(|n| n.id == *id));
        find(&self.hosted).map(|n| (true, n)).or_else(|| find(&self.joined).map(|n| (false, n)))
    }

    fn ip(&self) -> Option<&str> {
        self.active()?.1.ip.as_deref()
    }

    fn needs_setup(&self, system: &Path) -> bool {
        !self.token || !self.firewall_for.eq_ignore_ascii_case(&system.to_string_lossy()) || self.err == Some(ApiError::Denied)
    }

    fn friends(&self) -> Vec<&zt::Member> {
        let Some(s) = &self.snap else { return Vec::new() };
        s.members.iter().filter(|m| m.id != s.node).collect()
    }

    /// For COPY LOGS: the co-op network state, without network ids or tokens (the report gets
    /// pasted in public). ZeroTier addresses are private to the network, so they stay.
    pub(super) fn report_lines(&self, system: &Path) -> Vec<String> {
        let mut out = Vec::new();
        if !self.installed {
            out.push("ZeroTier: not installed".into());
            return out;
        }
        out.push(format!("ZeroTier: installed; setup {}", if self.needs_setup(system) { "NOT finished (FINISH SETUP)" } else { "finished" }));
        if let Some(e) = &self.err {
            out.push(format!("ZeroTier error: {}", match e {
                ApiError::Down => "service not answering".to_string(),
                ApiError::Denied => "access token refused".to_string(),
                ApiError::NotFound => "not found".to_string(),
                ApiError::Other(o) => o.chars().filter(|c| !c.is_control()).take(200).collect(),
            }));
        }
        let Some(snap) = &self.snap else {
            out.push("ZeroTier state: not read yet".into());
            return out;
        };
        out.push(format!("ZeroTier service: {}", if snap.online { "online" } else { "OFFLINE" }));
        match self.active() {
            None => out.push(format!("Co-op network: none joined (saved: hosted {}, joined {})",
                if self.hosted.is_some() { "yes" } else { "no" }, if self.joined.is_some() { "yes" } else { "no" })),
            Some((host, net)) => {
                out.push(format!("Co-op network: {} ({}), this PC {}", if host { "hosting" } else { "joined a friend's" }, net.status,
                    net.ip.as_deref().unwrap_or("has no address yet")));
                if host {
                    let friends = self.friends();
                    if friends.is_empty() { out.push("Friends in the network: none".into()); }
                    for f in friends {
                        out.push(format!("Friend: {}, {}", if f.authorized { "let in" } else { "NOT let in" }, f.ip.as_deref().unwrap_or("no address")));
                    }
                }
            }
        }
        out
    }
}

fn status_text(s: &str) -> (&'static str, u32) {
    match s {
        "OK" => (tr("CONNECTED"), GREEN),
        "REQUESTING_CONFIGURATION" => (tr("WAITING FOR THE HOST: THEIR CARD MUST BE OPEN"), MUTED),
        "ACCESS_DENIED" => (tr("THE HOST HASN'T LET YOU IN YET"), RED_HOVER),
        "NOT_FOUND" => (tr("NO SUCH NETWORK: CHECK THE ID"), ERROR),
        "PORT_ERROR" => (tr("ZEROTIER'S NETWORK DRIVER FAILED: RESTART THE PC"), ERROR),
        "CLIENT_TOO_OLD" => (tr("ZEROTIER IS TOO OLD FOR THIS NETWORK: UPDATE IT"), ERROR),
        _ => (tr("CONNECTING"), MUTED),
    }
}

impl ModManager {
    /// Keeps a [Coop] setting in SCCModManager.ini, saying so if it can't (it would be lost on
    /// the next start). Call after setting the status, which would hide the error.
    fn store(&mut self, key: &str, value: &str) {
        if let Err(e) = store(key, value) {
            self.set_error(trf("CAN'T SAVE THE SETTING: {0}", &[&e]));
        }
    }

    /// Remove only the address this manager wrote before choosing another game folder.
    pub(super) fn clear_coop_binding(&mut self) {
        if let Some(ip) = self.coop.my_ip.take() {
            zt::remove_my_ip(&self.system_dir, &ip);
            self.store("MyIp", "");
        }
    }

    /// The LAN CO-OP mod binds to the address in my_ip.txt.
    fn lan_mod_installed(&self) -> bool {
        self.system_dir.join("scripts").join("ConvictionLAN.asi").exists()
    }

    /// Called every poll tick: looks at ZeroTier while the card is open.
    pub(super) fn coop_tick(&mut self, cx: &mut Context<Self>) {
        let c = &self.coop;
        if !self.live.open || !c.open || c.polling || c.job.is_some() || c.last_poll.is_some_and(|t| t.elapsed() < POLL) {
            return;
        }
        self.coop_poll(cx);
    }

    fn coop_poll(&mut self, cx: &mut Context<Self>) {
        self.coop.polling = true;
        let hosted = self.coop.hosted.clone();
        cx.spawn(async move |this, cx| {
            let (installed, token, snap) = cx
                .background_executor()
                .spawn(async move {
                    let installed = zt::installed();
                    let api = Api::local();
                    let snap = match (&api, installed) {
                        (Some(a), true) => Some(a.snapshot(hosted.as_deref())),
                        _ => None,
                    };
                    (installed, api.is_some(), snap)
                })
                .await;
            this.update(cx, |this, cx| {
                let c = &mut this.coop;
                c.polling = false;
                c.last_poll = Some(Instant::now());
                c.installed = installed;
                c.token = token;
                match snap {
                    Some(Ok(s)) => {
                        c.snap = Some(s);
                        c.err = None;
                    }
                    Some(Err(e)) => c.err = Some(e),
                    None => c.err = None,
                }
                this.sync_my_ip();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The LAN CO-OP mod binds the game to the address in my_ip.txt: keep it current.
    fn sync_my_ip(&mut self) {
        let Some(ip) = self.coop.ip().map(str::to_string) else {
            // Left outside the manager: don't bind the game to a dead address.
            let c = &self.coop;
            if c.snap.is_some() && c.err.is_none() && c.active().is_none() {
                if let Some(old) = self.coop.my_ip.take() {
                    zt::remove_my_ip(&self.system_dir, &old);
                    self.store("MyIp", "");
                }
            }
            return;
        };
        if !self.lan_mod_installed() {
            return;
        }
        match zt::write_my_ip(&self.system_dir, &ip) {
            Ok(_) if self.coop.my_ip.as_deref() != Some(&ip) => {
                self.coop.my_ip = Some(ip.clone());
                self.store("MyIp", &ip);
            }
            Ok(_) => {}
            Err(e) => self.set_error(e),
        }
    }

    /// Runs `work` off the UI thread as the card's job, then `done` with its result.
    fn coop_job<T: Send + 'static>(
        &mut self,
        what: &'static str,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Job) -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut Self, T) + 'static,
    ) {
        if self.operation_busy() {
            return;
        }
        self.commit_rename();
        self.commit_edit();
        self.capture = None;
        self.open_choice = None;
        let job = Job { stage: Arc::default(), done: Arc::default(), total: Arc::default(), what };
        let mine = Job { stage: job.stage.clone(), done: job.done.clone(), total: job.total.clone(), what };
        self.coop.job = Some(job);
        self.set_status("");
        cx.spawn(async move |this, cx| {
            let ticker = {
                let this = this.clone();
                cx.spawn(async move |cx| loop {
                    cx.background_executor().timer(Duration::from_millis(150)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                })
            };
            let r = cx.background_executor().spawn(async move { work(&mine) }).await;
            drop(ticker);
            this.update(cx, |this, cx| {
                this.coop.job = None;
                match r {
                    Ok(v) => done(this, v),
                    Err(e) => this.set_error(e),
                }
                this.coop_poll(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Firewall rules were made for `system`: the folder the setup ran for, which the game
    /// folder may no longer be (it can be changed while the setup waits).
    fn setup_done(&mut self, system: &Path) {
        let s = system.to_string_lossy().to_string();
        self.coop.firewall_for = s.clone();
        self.coop.token = Api::local().is_some();
        self.coop.err = None;
        self.store("Firewall", &s);
    }

    fn install_zerotier(&mut self, cx: &mut Context<Self>) {
        let system = self.system_dir.clone();
        let done_for = system.clone();
        self.coop_job("", cx, move |j| {
            let msi = zt::download_installer(&mut |d, t| {
                j.done.store(d, Ordering::Relaxed);
                j.total.store(t.unwrap_or(0), Ordering::Relaxed);
                true
            })?;
            j.stage.store(STAGE_PROMPT, Ordering::Relaxed);
            zt::run_setup(&system, Some(&msi))
        }, move |this, _| {
            this.set_status(tr("ZEROTIER INSTALLED"));
            this.setup_done(&done_for);
        });
    }

    fn finish_setup(&mut self, cx: &mut Context<Self>) {
        let system = self.system_dir.clone();
        let done_for = system.clone();
        self.coop_job(tr("WAITING FOR THE WINDOWS PROMPT..."), cx, move |_| zt::run_setup(&system, None), move |this, _| {
            this.set_status(tr("CO-OP SETUP DONE"));
            this.setup_done(&done_for);
        });
    }

    fn api() -> Result<Api, String> {
        Api::local().ok_or_else(|| tr("CAN'T READ ZEROTIER'S TOKEN: PRESS FINISH SETUP").to_string())
    }

    fn host(&mut self, cx: &mut Context<Self>) {
        if !self.coop_mods_ready(true, cx) { return; }
        let (hosted, joined) = (self.coop.hosted.clone(), self.coop.joined.clone());
        self.coop_job(tr("STARTING YOUR NETWORK..."), cx, move |_| {
            let api = Self::api()?;
            let (node, _) = api.node().map_err(|e| e.text())?;
            let id = api.host_network(&node, hosted.as_deref()).map_err(|e| e.text())?;
            if let Some(j) = joined.filter(|j| *j != id) {
                api.leave(&j).map_err(|e| e.text())?;
            }
            api.join(&id).map_err(|e| e.text())?;
            Ok(id)
        }, |this, id| {
            this.set_status(tr("HOSTING: SEND YOUR FRIEND THE NETWORK ID"));
            this.store("Hosted", &id);
            if this.coop.joined.take().is_some() {
                this.store("Joined", "");
            }
            this.coop.hosted = Some(id);
        });
    }

    fn join(&mut self, cx: &mut Context<Self>) {
        if !self.coop_mods_ready(true, cx) { return; }
        let Some(id) = self.coop.paste.clone() else {
            self.set_error(tr("PASTE YOUR FRIEND'S NETWORK ID FIRST"));
            return;
        };
        let hosted = self.coop.hosted.clone();
        let in_hosted = self.coop.active().is_some_and(|(h, _)| h);
        self.coop_job(tr("JOINING..."), cx, move |_| {
            let api = Self::api()?;
            if let Some(h) = hosted.filter(|h| in_hosted && *h != id) {
                api.leave(&h).map_err(|e| e.text())?;
            }
            api.join(&id).map_err(|e| e.text())?;
            Ok(id)
        }, |this, id| {
            this.set_status(tr("JOINED: WAIT FOR CONNECTED"));
            this.store("Joined", &id);
            this.coop.joined = Some(id);
            this.coop.paste = None;
        });
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        let Some((host, n)) = self.coop.active() else { return };
        let (id, left) = (n.id.clone(), n.id.clone());
        // my_ip.txt was written to this folder, even if the game folder changes meanwhile.
        let system = self.system_dir.clone();
        self.coop_job(tr("LEAVING..."), cx, move |_| Self::api()?.leave(&id).map_err(|e| e.text()), move |this, _| {
            this.set_status(if host { tr("STOPPED HOSTING") } else { tr("LEFT THE NETWORK") });
            if let Some(ip) = this.coop.my_ip.take() {
                zt::remove_my_ip(&system, &ip);
                this.store("MyIp", "");
            }
            if !host {
                this.store("Joined", "");
                this.coop.joined = None;
            }
            if let Some(s) = this.coop.snap.as_mut() {
                s.nets.retain(|n| n.id != left);
                s.members.clear();
            }
        });
    }

    fn paste_id(&mut self, cx: &mut Context<Self>) {
        let t = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
        match zt::clean_network_id(&t) {
            Some(id) => {
                self.coop.paste = Some(id);
                self.set_status("");
            }
            None => self.set_error(tr("THE CLIPBOARD HAS NO NETWORK ID (16 LETTERS AND DIGITS)")),
        }
    }

    fn copy_text(&mut self, s: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(s));
        self.set_status(tr("COPIED"));
    }

    fn toggle_coop(&mut self, cx: &mut Context<Self>) {
        self.coop.open = !self.coop.open;
        self.kick("fold:coop");
        self.store("Open", if self.coop.open { "1" } else { "0" });
        if self.coop.open {
            self.coop_poll(cx);
        }
    }

    // ---- rendering

    pub(super) fn coop_mods_ready(&mut self, check_running: bool, cx: &mut Context<Self>) -> bool {
        // No game-build check: an exe the manager doesn't recognise still gets to try co-op (the
        // mods log whether they patched it, and the CO-OP CODE shows a mismatch).
        let scripts = self.system_dir.join("scripts");
        let enabled = super::live::supports_coop(&scripts)
            && crate::ini::IniFile::load(&scripts.join("Conviction.Sync.ini")).ok()
                .is_some_and(|ini| ini.get("Sync", "Enabled").is_some_and(|value| value.trim() == "1"))
            && (!check_running || !self.running || self.live.status.as_ref().is_some_and(|status| !status.compatibility.is_empty()));
        if !enabled {
            self.set_error(tr("CO-OP NEEDS THE LIVE SETTINGS & CO-OP SYNC MOD, THEN A GAME RESTART"));
            self.open_downloads(cx);
        }
        enabled
    }

    fn msg(text: impl Into<SharedString>, color: u32) -> gpui::Div {
        div().text_size(px(15.)).text_color(c(color)).child(text.into())
    }

    fn tip_button(
        &self,
        id: &'static str,
        label: &str,
        tip: &'static str,
        enabled: bool,
        primary: bool,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut gpui::Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let b = self.action_button(id, label.to_string(), enabled && !self.operation_busy(), primary, cx, on);
        Self::tipped(id, tip, b, cx).into_any_element()
    }

    /// Label, a big monospace value and COPY.
    fn copy_row(&self, id: &'static str, label: &'static str, value: &str, size: f32, tip: &'static str, cx: &mut Context<Self>) -> gpui::Div {
        let v = value.to_string();
        div()
            .flex()
            .mirror()
            .items_center()
            .gap(px(14.))
            .child(div().w(px(190.)).flex_shrink_0().text_size(px(15.)).text_color(c(MUTED)).child(label))
            .child(div().font_family("Consolas").text_size(px(size)).child(value.to_string()))
            .child(self.tip_button(id, tr("COPY"), tip, true, false, cx, move |this, _, cx| this.copy_text(v.clone(), cx)))
    }

    /// Short state for the header (none until ZeroTier is set up and in use).
    fn coop_summary(&self) -> Option<(String, u32)> {
        let c = &self.coop;
        if !c.installed {
            return None;
        }
        if c.needs_setup(&self.system_dir) {
            return Some((tr("FINISH SETUP").into(), RED_HOVER));
        }
        if c.err.is_some() {
            return Some((tr("ZEROTIER OFFLINE").into(), ERROR));
        }
        Some(match c.active() {
            Some((true, _)) => {
                let n = c.friends().len();
                (if n == 1 { trf("HOSTING · {0} FRIEND", &[&n]) } else { trf("HOSTING · {0} FRIENDS", &[&n]) }, GREEN)
            }
            Some((false, n)) if n.status == "OK" => (tr("CONNECTED").into(), GREEN),
            Some((false, _)) => (tr("JOINING").into(), MUTED),
            None => return None,
        })
    }

    /// What to do next, by state.
    fn coop_body(&self, cx: &mut Context<Self>) -> gpui::Div {
        let co = &self.coop;
        let mut body = div().relative().flex().flex_col().gap(px(10.)).px(px(10.)).py(px(10.)).text_size(px(17.)).child(self.wide_bg());
        if let Some(status) = &self.live.status {
            if status.role != super::live::Role::Solo && !status.compatibility.is_empty() {
                body = body.child(Self::msg(status.compatibility.clone(), if status.compatible { TEXT } else { ERROR }));
            }
            if status.role == super::live::Role::Solo && !status.last_block.is_empty() {
                body = body.child(Self::msg(trf("THE LAST CO-OP MATCH LOST ITS CONNECTION BECAUSE CO-OP SYNC HELD ITS TRAFFIC BACK: {0}", &[&status.last_block]), ERROR));
            }
        }
        if let Some(j) = &co.job {
            let text = match (j.what, j.stage.load(Ordering::Relaxed)) {
                ("", STAGE_DOWNLOAD) => {
                    let (d, t) = (j.done.load(Ordering::Relaxed), j.total.load(Ordering::Relaxed));
                    trf("DOWNLOADING ZEROTIER {0} / {1} MB", &[&format!("{:.1}", d as f64 / 1_048_576.), &format!("{:.1}", t as f64 / 1_048_576.)])
                }
                ("", _) => tr("SIGNED BY ZEROTIER, INC. · INSTALLING: ANSWER THE WINDOWS PROMPT").into(),
                (w, _) => w.into(),
            };
            body = body.child(Self::msg(text, TEXT));
        }
        if !co.installed {
            return body.child(div().flex().mirror().child(self.tip_button(
                    "coop-install",
                    tr("INSTALL ZEROTIER"),
                    tr("Both players need it. Free, no account. Windows will ask for permission."),
                    true,
                    true,
                    cx,
                    |this, _, cx| this.install_zerotier(cx),
            )));
        }
        if co.needs_setup(&self.system_dir) {
            return body.child(
                div().flex().mirror().child(self.tip_button(
                    "coop-setup",
                    tr("FINISH SETUP"),
                    tr("Windows asks for permission once, then the game can get through the firewall."),
                    true,
                    true,
                    cx,
                    |this, _, cx| this.finish_setup(cx),
                )),
            );
        }
        if let Some(e) = &co.err {
            body = body.child(Self::msg(e.text(), ERROR));
        }
        match co.active() {
            None => {
                let pasted = co.paste.clone();
                let field = Self::field_box(("coop-paste", 0), pasted.is_some())
                    .cursor_pointer()
                    .when(self.kb_is("coop-paste"), |d| d.border_color(c(LINE)))
                    .hover(|s| s.border_color(c(LINE)))
                    .child(match &pasted {
                        Some(id) => div().font_family("Consolas").child(id.clone()),
                        None => div().text_color(c(MUTED)).child(tr("CLICK TO PASTE YOUR FRIEND'S NETWORK ID")),
                    });
                let field = self.nav("coop-paste", field, cx, |this, _, cx| this.paste_id(cx));
                let field = Self::tipped("coop-paste", tr("Paste the network id your friend sent you."), field, cx);
                body = body
                    .child(
                        div().flex().mirror().items_center().gap(px(12.)).child(self.tip_button(
                            "coop-host",
                            tr("HOST"),
                            tr("Start a network and send its id to your friend."),
                            co.err.is_none(),
                            true,
                            cx,
                            |this, _, cx| this.host(cx),
                        ))
                        .child(Self::msg(tr("OR"), DIM))
                        .child(div().flex_1().min_w(px(0.)).flex().child(field))
                        .child(self.tip_button("coop-join", tr("JOIN"), tr("Join your friend's network. They must have this card open."), pasted.is_some() && co.err.is_none(), true, cx, |this, _, cx| this.join(cx))),
                    );
            }
            Some((true, n)) => {
                let stop = self.tip_button(
                    "coop-leave",
                    tr("STOP HOSTING"),
                    tr("Leave your network. Its id stays the same next time."),
                    true,
                    false,
                    cx,
                    |this, _, cx| this.leave(cx),
                );
                body = body
                    .child(self.copy_row("coop-copy-id", tr("NETWORK ID"), &n.id, 30., tr("Copy the network id to send your friend."), cx).child(div().flex_1()).child(stop))
                    .child(Self::msg(tr("KEEP THIS CARD OPEN SO YOUR FRIEND IS LET IN."), MUTED));
                let friends = co.friends();
                if friends.is_empty() {
                    body = body.child(Self::msg(tr("NO FRIEND HAS JOINED YET"), DIM));
                }
                for m in friends {
                    let ip = m.ip.clone().unwrap_or_else(|| tr("GETTING AN ADDRESS...").into());
                    body = body.child(
                        div()
                            .flex()
                            .mirror()
                            .items_center()
                            .gap(px(14.))
                            .text_size(px(16.))
                            .child(div().w(px(190.)).flex_shrink_0().text_color(c(GREEN)).child(tr("FRIEND JOINED")))
                            .child(div().font_family("Consolas").child(format!("{}   {ip}", m.id))),
                    );
                }
            }
            Some((false, n)) => {
                let (st, col) = status_text(&n.status);
                body = body
                    .child(
                        div()
                            .flex()
                            .mirror()
                            .items_center()
                            .gap(px(14.))
                            .child(div().w(px(190.)).flex_shrink_0().text_size(px(15.)).text_color(c(MUTED)).child(tr("FRIEND'S NETWORK")))
                            .child(div().font_family("Consolas").text_size(px(22.)).child(n.id.clone()))
                            .child(Self::msg(st, col))
                            .child(div().flex_1())
                            .child(self.tip_button("coop-leave", tr("LEAVE"), tr("Leaves your friend's network."), true, false, cx, |this, _, cx| this.leave(cx))),
                    );
            }
        }
        if let Some(ip) = co.ip() {
            body = body.child(self.copy_row("coop-copy-ip", tr("YOUR CO-OP ADDRESS"), ip, 24., tr("Copy your co-op address."), cx));
        }
        body
    }

    /// The card at the top of the MOD MENU page.
    pub(super) fn coop_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.coop.open;
        let summary = self.coop_summary();
        let head = div()
            .id("coop-head")
            .flex()
            .mirror()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .pb(px(4.))
            .border_b_1()
            .border_color(c(LINE))
            .cursor_pointer()
            .when(self.kb_is("coop-head"), |d| d.text_color(c(LINE)))
            .hover(|s| s.text_color(c(LINE)))
            .child(div().flex().mirror().items_center().gap(px(10.)).text_size(px(22.)).child(div().w(px(30.)).flex().justify_center().child(self.chevron("fold:coop", open, -90., 0., 16., MUTED))).child(tr("PLAY WITH A FRIEND")).child(Self::experimental_tag("coop-experimental", cx)))
            .children(summary.map(|(t, col)| div().text_size(px(14.)).text_color(c(col)).child(t)));
        let head = self.nav("coop-head", head, cx, |this, _, cx| this.toggle_coop(cx));
        let head = Self::tipped("coop-head", tr("Play co-op over the internet: one hosts, the other joins."), head, cx);
        let mut card = div().flex().flex_col().flex_shrink_0().mb(px(18.)).child(head);
        if open {
            card = card.child(div().h(px(6.)).flex_shrink_0()).child(self.fade_in("fold:coop", self.coop_body(cx)));
        }
        card.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_is_per_game_folder() {
        // A setup made for one folder (the one it ran for) doesn't cover another.
        let c = Coop { token: true, firewall_for: r"D:\Games\SCC\src\system".into(), ..Default::default() };
        assert!(!c.needs_setup(Path::new(r"d:\games\scc\src\system")));
        assert!(c.needs_setup(Path::new(r"E:\SCC\src\system")));
        assert!(Coop { token: false, ..c }.needs_setup(Path::new(r"D:\Games\SCC\src\system")));
    }
}
