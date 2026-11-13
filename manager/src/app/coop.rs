//! PLAY WITH A FRIEND: the card at the top of the MOD MENU page. Installs ZeroTier, hosts a
//! private network on this PC (friends who join are let in while the card is open) or joins a
//! friend's, and shows the address the game uses. With the LAN fix installed that address is
//! written to `my_ip.txt` next to the game. Network ids live in SCCModManager.ini [Coop].

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, ClipboardItem, Context, MouseButton, SharedString};

use super::picker::{save_setting, settings_path};
use super::view::*;
use super::ModManager;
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

fn store(key: &str, value: &str) {
    let comment = match key {
        "Open" => "; PLAY WITH A FRIEND card unfolded (1) or folded (0).",
        "Firewall" => "; Game folder the co-op firewall rules were made for.",
        "Hosted" => "; Your co-op network, reused each time you host.",
        "Joined" => "; The friend's network you joined.",
        _ => "; Address last written to my_ip.txt (removed again when you leave).",
    };
    let _ = save_setting("Coop", key, value, comment);
}

impl Coop {
    pub fn load() -> Coop {
        let f = settings_path().and_then(|p| IniFile::load(&p).ok());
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
    fn active(&self) -> Option<(bool, &zt::Net)> {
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
}

fn status_text(s: &str) -> (&'static str, u32) {
    match s {
        "OK" => ("CONNECTED", GREEN),
        "REQUESTING_CONFIGURATION" => ("WAITING FOR THE HOST: THEIR CARD MUST BE OPEN", MUTED),
        "ACCESS_DENIED" => ("THE HOST HASN'T LET YOU IN YET", RED_HOVER),
        "NOT_FOUND" => ("NO SUCH NETWORK: CHECK THE ID", ERROR),
        "PORT_ERROR" => ("ZEROTIER'S NETWORK DRIVER FAILED: RESTART THE PC", ERROR),
        "CLIENT_TOO_OLD" => ("ZEROTIER IS TOO OLD FOR THIS NETWORK: UPDATE IT", ERROR),
        _ => ("CONNECTING", MUTED),
    }
}

impl ModManager {
    /// scc-lan-fix or our LAN mod: both bind to the address in my_ip.txt.
    fn lan_fix_installed(&self) -> bool {
        self.system_dir.join("scripts").join("ConvictionLAN.asi").exists()
            || self.dl.state.packages.contains_key("lan-fix")
            || self.dl.items.iter().find(|i| i.id == "lan-fix").is_some_and(|i| crate::install::detect(&self.system_dir, i).is_some())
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

    /// The LAN fix binds the game to the address in my_ip.txt: keep it current.
    fn sync_my_ip(&mut self) {
        let Some(ip) = self.coop.ip().map(str::to_string) else {
            // Left outside the manager: don't bind the game to a dead address.
            let c = &self.coop;
            if c.snap.is_some() && c.err.is_none() && c.active().is_none() {
                if let Some(old) = self.coop.my_ip.take() {
                    zt::remove_my_ip(&self.system_dir, &old);
                    store("MyIp", "");
                }
            }
            return;
        };
        if !self.lan_fix_installed() {
            return;
        }
        match zt::write_my_ip(&self.system_dir, &ip) {
            Ok(_) if self.coop.my_ip.as_deref() != Some(&ip) => {
                self.coop.my_ip = Some(ip.clone());
                store("MyIp", &ip);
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
        if self.coop.job.is_some() {
            return;
        }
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

    fn system_text(&self) -> String {
        self.system_dir.to_string_lossy().to_string()
    }

    fn setup_done(&mut self) {
        let s = self.system_text();
        store("Firewall", &s);
        self.coop.firewall_for = s;
        self.coop.token = Api::local().is_some();
        self.coop.err = None;
    }

    fn install_zerotier(&mut self, cx: &mut Context<Self>) {
        let system = self.system_dir.clone();
        self.coop_job("", cx, move |j| {
            let msi = zt::download_installer(&mut |d, t| {
                j.done.store(d, Ordering::Relaxed);
                j.total.store(t.unwrap_or(0), Ordering::Relaxed);
                true
            })?;
            j.stage.store(STAGE_PROMPT, Ordering::Relaxed);
            zt::run_setup(&system, Some(&msi))
        }, |this, _| {
            this.setup_done();
            this.set_status("ZEROTIER INSTALLED");
        });
    }

    fn finish_setup(&mut self, cx: &mut Context<Self>) {
        let system = self.system_dir.clone();
        self.coop_job("WAITING FOR THE WINDOWS PROMPT...", cx, move |_| zt::run_setup(&system, None), |this, _| {
            this.setup_done();
            this.set_status("CO-OP SETUP DONE");
        });
    }

    fn api() -> Result<Api, String> {
        Api::local().ok_or_else(|| "CAN'T READ ZEROTIER'S TOKEN: PRESS FINISH SETUP".to_string())
    }

    fn host(&mut self, cx: &mut Context<Self>) {
        let (hosted, joined) = (self.coop.hosted.clone(), self.coop.joined.clone());
        self.coop_job("STARTING YOUR NETWORK...", cx, move |_| {
            let api = Self::api()?;
            let (node, _) = api.node().map_err(|e| e.text())?;
            let id = api.host_network(&node, hosted.as_deref()).map_err(|e| e.text())?;
            if let Some(j) = joined.filter(|j| *j != id) {
                api.leave(&j).map_err(|e| e.text())?;
            }
            api.join(&id).map_err(|e| e.text())?;
            Ok(id)
        }, |this, id| {
            store("Hosted", &id);
            if this.coop.joined.take().is_some() {
                store("Joined", "");
            }
            this.coop.hosted = Some(id);
            this.set_status("HOSTING: SEND YOUR FRIEND THE NETWORK ID");
        });
    }

    fn join(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.coop.paste.clone() else {
            self.set_error("PASTE YOUR FRIEND'S NETWORK ID FIRST");
            return;
        };
        let hosted = self.coop.hosted.clone();
        let in_hosted = self.coop.active().is_some_and(|(h, _)| h);
        self.coop_job("JOINING...", cx, move |_| {
            let api = Self::api()?;
            if let Some(h) = hosted.filter(|h| in_hosted && *h != id) {
                api.leave(&h).map_err(|e| e.text())?;
            }
            api.join(&id).map_err(|e| e.text())?;
            Ok(id)
        }, |this, id| {
            store("Joined", &id);
            this.coop.joined = Some(id);
            this.coop.paste = None;
            this.set_status("JOINED: WAIT FOR CONNECTED");
        });
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        let Some((host, n)) = self.coop.active() else { return };
        let (id, left) = (n.id.clone(), n.id.clone());
        self.coop_job("LEAVING...", cx, move |_| Self::api()?.leave(&id).map_err(|e| e.text()), move |this, _| {
            if let Some(ip) = this.coop.my_ip.take() {
                zt::remove_my_ip(&this.system_dir, &ip);
                store("MyIp", "");
            }
            if !host {
                store("Joined", "");
                this.coop.joined = None;
            }
            if let Some(s) = this.coop.snap.as_mut() {
                s.nets.retain(|n| n.id != left);
                s.members.clear();
            }
            this.set_status(if host { "STOPPED HOSTING" } else { "LEFT THE NETWORK" });
        });
    }

    fn paste_id(&mut self, cx: &mut Context<Self>) {
        let t = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
        match zt::clean_network_id(&t) {
            Some(id) => {
                self.coop.paste = Some(id);
                self.set_status("");
            }
            None => self.set_error("THE CLIPBOARD HAS NO NETWORK ID (16 LETTERS AND DIGITS)"),
        }
    }

    fn copy_text(&mut self, s: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(s));
        self.set_status("COPIED");
    }

    fn toggle_coop(&mut self, cx: &mut Context<Self>) {
        self.coop.open = !self.coop.open;
        store("Open", if self.coop.open { "1" } else { "0" });
        if self.coop.open {
            self.coop_poll(cx);
        }
    }

    // ---- rendering

    fn note(text: impl Into<SharedString>, color: u32) -> gpui::Div {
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
        let b = Self::action_button(id, label.to_string(), enabled && self.coop.job.is_none(), primary, cx, on);
        Self::tipped(id, tip, b, cx).into_any_element()
    }

    /// Label, a big monospace value and COPY.
    fn copy_row(&self, id: &'static str, label: &'static str, value: &str, size: f32, tip: &'static str, cx: &mut Context<Self>) -> gpui::Div {
        let v = value.to_string();
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .child(div().w(px(190.)).flex_shrink_0().text_size(px(15.)).text_color(c(MUTED)).child(label))
            .child(div().font_family("Consolas").text_size(px(size)).child(value.to_string()))
            .child(self.tip_button(id, "COPY", tip, true, false, cx, move |this, _, cx| this.copy_text(v.clone(), cx)))
    }

    /// Short state for the folded card's header.
    fn coop_summary(&self) -> (String, u32) {
        let c = &self.coop;
        if !c.installed {
            return ("NOT SET UP".into(), DIM);
        }
        if c.needs_setup(&self.system_dir) {
            return ("FINISH SETUP".into(), RED_HOVER);
        }
        if c.err.is_some() {
            return ("ZEROTIER OFFLINE".into(), ERROR);
        }
        match c.active() {
            Some((true, _)) => {
                let n = c.friends().len();
                (format!("HOSTING · {n} FRIEND{}", if n == 1 { "" } else { "S" }), GREEN)
            }
            Some((false, n)) if n.status == "OK" => ("CONNECTED".into(), GREEN),
            Some((false, _)) => ("JOINING".into(), MUTED),
            None => ("READY".into(), MUTED),
        }
    }

    /// What to do next, by state.
    fn coop_body(&self, cx: &mut Context<Self>) -> gpui::Div {
        let co = &self.coop;
        let mut body = div().flex().flex_col().gap(px(10.)).px(px(10.)).py(px(10.)).bg(c(ROW)).text_size(px(17.));
        if let Some(j) = &co.job {
            let text = match (j.what, j.stage.load(Ordering::Relaxed)) {
                ("", STAGE_DOWNLOAD) => {
                    let (d, t) = (j.done.load(Ordering::Relaxed), j.total.load(Ordering::Relaxed));
                    format!("DOWNLOADING ZEROTIER {:.1} / {:.1} MB", d as f64 / 1_048_576., t as f64 / 1_048_576.)
                }
                ("", _) => "SIGNED BY ZEROTIER, INC. · INSTALLING: ANSWER THE WINDOWS PROMPT".into(),
                (w, _) => w.into(),
            };
            body = body.child(Self::note(text, TEXT));
        }
        if !co.installed {
            return body
                .child(Self::note("BOTH PLAYERS NEED ZEROTIER (FREE, NO ACCOUNT): IT LINKS YOUR TWO PCS LIKE ONE LAN.", MUTED))
                .child(div().flex().child(self.tip_button(
                    "coop-install",
                    "INSTALL ZEROTIER",
                    "Downloads ZeroTier One from zerotier.com and installs it only if it is signed by ZeroTier, Inc. It adds a network driver and needs admin rights: one Windows prompt. Also lets the game through Windows Firewall.",
                    true,
                    true,
                    cx,
                    |this, _, cx| this.install_zerotier(cx),
                )));
        }
        if co.needs_setup(&self.system_dir) {
            return body.child(Self::note("ONE MORE STEP: LET THIS PROGRAM USE ZEROTIER AND THE GAME THROUGH THE FIREWALL.", MUTED)).child(
                div().flex().child(self.tip_button(
                    "coop-setup",
                    "FINISH SETUP",
                    "One Windows prompt (admin): copies ZeroTier's access key to your user folder and allows Conviction_game.exe through Windows Firewall on all network types.",
                    true,
                    true,
                    cx,
                    |this, _, cx| this.finish_setup(cx),
                )),
            );
        }
        if let Some(e) = &co.err {
            body = body.child(Self::note(e.text(), ERROR));
        }
        match co.active() {
            None => {
                let pasted = co.paste.clone();
                let field = Self::field_box(("coop-paste", 0), pasted.is_some())
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(LINE)))
                    .on_mouse_down(MouseButton::Left, Self::press(cx, |this, _, cx| this.paste_id(cx)))
                    .child(match &pasted {
                        Some(id) => div().font_family("Consolas").child(id.clone()),
                        None => div().text_color(c(MUTED)).child("CLICK TO PASTE YOUR FRIEND'S NETWORK ID"),
                    });
                let field = Self::tipped("coop-paste", "Pastes the 16-character network id your friend copied from their card.", field, cx);
                body = body
                    .child(
                        div().flex().items_center().gap(px(12.)).child(self.tip_button(
                            "coop-host",
                            "HOST",
                            "Makes a private network on this PC (the same one each time) and shows its id to send your friend. Friends who join are let in while this card is open.",
                            co.err.is_none(),
                            true,
                            cx,
                            |this, _, cx| this.host(cx),
                        ))
                        .child(Self::note("OR", DIM))
                        .child(div().flex_1().min_w(px(0.)).flex().child(field))
                        .child(self.tip_button("coop-join", "JOIN", "Joins your friend's network. Their card must be open so they can let you in.", pasted.is_some() && co.err.is_none(), true, cx, |this, _, cx| this.join(cx))),
                    )
                    .child(Self::note("ONE PLAYER HOSTS, THE OTHER JOINS WITH THE HOST'S NETWORK ID.", DIM));
            }
            Some((true, n)) => {
                let stop = self.tip_button(
                    "coop-leave",
                    "STOP HOSTING",
                    "Takes this PC off your network. The network is kept, so the id stays the same next time.",
                    true,
                    false,
                    cx,
                    |this, _, cx| this.leave(cx),
                );
                body = body
                    .child(self.copy_row("coop-copy-id", "NETWORK ID", &n.id, 30., "Copy the network id to send your friend.", cx).child(div().flex_1()).child(stop))
                    .child(Self::note("SEND THIS ID TO YOUR FRIEND. KEEP THIS CARD OPEN: FRIENDS WHO JOIN ARE LET IN.", MUTED));
                let friends = co.friends();
                if friends.is_empty() {
                    body = body.child(Self::note("NO FRIEND HAS JOINED YET", DIM));
                }
                for m in friends {
                    let ip = m.ip.clone().unwrap_or_else(|| "GETTING AN ADDRESS...".into());
                    body = body.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .text_size(px(16.))
                            .child(div().w(px(190.)).flex_shrink_0().text_color(c(GREEN)).child("FRIEND JOINED"))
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
                            .items_center()
                            .gap(px(14.))
                            .child(div().w(px(190.)).flex_shrink_0().text_size(px(15.)).text_color(c(MUTED)).child("FRIEND'S NETWORK"))
                            .child(div().font_family("Consolas").text_size(px(22.)).child(n.id.clone()))
                            .child(Self::note(st, col))
                            .child(div().flex_1())
                            .child(self.tip_button("coop-leave", "LEAVE", "Leaves your friend's network.", true, false, cx, |this, _, cx| this.leave(cx))),
                    );
            }
        }
        if let Some(ip) = co.ip() {
            body = body.child(self.copy_row("coop-copy-ip", "YOUR CO-OP ADDRESS", ip, 24., "Copy your address on the co-op network (what your friend's game connects to).", cx));
            if self.lan_fix_installed() {
                body = body.child(Self::note("SAVED IN MY_IP.TXT SO THE LAN FIX USES THIS NETWORK.", DIM));
            }
        }
        body
    }

    fn coop_code(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let code = div()
            .id("coop-code")
            .flex()
            .items_center()
            .gap(px(14.))
            .child(div().w(px(190.)).flex_shrink_0().text_size(px(15.)).text_color(c(MUTED)).child("CO-OP CODE"))
            .child(div().font_family("Consolas").text_size(px(18.)).child(self.fp_text.clone()))
            .child(Self::note("SAME CODE = SAME MODS", DIM));
        Self::tipped("coop-code", "Fingerprint of your switched-on server mods and their settings (also bottom left). Compare it with your friend's: the same code means co-op will stay in sync.", code, cx)
    }

    /// The card at the top of the MOD MENU page.
    pub(super) fn coop_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.coop.open;
        let (summary, color) = self.coop_summary();
        let head = div()
            .id("coop-head")
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .pb(px(4.))
            .border_b_1()
            .border_color(c(LINE))
            .cursor_pointer()
            .hover(|s| s.text_color(c(LINE)))
            .on_mouse_down(MouseButton::Left, Self::press(cx, |this, _, cx| this.toggle_coop(cx)))
            .child(div().flex().items_center().gap(px(10.)).text_size(px(22.)).child(div().w(px(14.)).text_color(c(MUTED)).child(if open { "-" } else { "+" })).child("PLAY WITH A FRIEND"))
            .child(div().text_size(px(14.)).text_color(c(color)).child(summary));
        let head = Self::tipped("coop-head", "Co-op over the internet without accounts: one player hosts, the other joins. Click to fold.", head, cx);
        let mut card = div().flex().flex_col().flex_shrink_0().mb(px(18.)).child(head);
        if open {
            card = card.child(div().h(px(6.)).flex_shrink_0()).child(self.coop_body(cx).child(self.coop_code(cx)));
        }
        card.into_any_element()
    }
}
