//! Co-op over ZeroTier (a virtual LAN): installing it, the one elevated setup step, and its local
//! API (http://127.0.0.1:9993, header X-ZT1-AUTH) for hosting a network on this PC's built-in
//! controller or joining a friend's.
//!
//! The installer is ZeroTier's own signed MSI from download.zerotier.com; it only runs if
//! Authenticode says it is signed by ZeroTier, Inc. Admin rights are asked for once: the manager
//! starts itself elevated (`--coop-setup`) to run the MSI, copy the API token to where a normal
//! user can read it and allow the game through Windows Firewall.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use serde_json::{json, Value};

use crate::net;

pub const MSI_URL: &str = "https://download.zerotier.com/dist/ZeroTier%20One.msi";
const SIGNER: &str = "ZeroTier, Inc.";
const SERVICE: &str = "ZeroTierOneService";
const PROGRAM_DATA_DIR: &str = r"ZeroTier\One";
const TOKEN: &str = "authtoken.secret";
const RULE: &str = "SCC Mod Manager co-op";
/// Hosted networks hand out 10.147.47.1-254: clear of the usual home LAN ranges.
const NET_PREFIX: &str = "10.147.47";
pub const NET_NAME: &str = "SCC co-op";
/// The LAN CO-OP mod binds the game to the first line of this file.
pub const MY_IP: &str = "my_ip.txt";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn program_data() -> PathBuf {
    let pd = std::env::var_os("PROGRAMDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    pd.join(PROGRAM_DATA_DIR)
}

/// `%LOCALAPPDATA%\ZeroTier`: where ZeroTier's own UI keeps the user's copy of the token.
pub fn user_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(|d| PathBuf::from(d).join("ZeroTier"))
}

// ---------------------------------------------------------------------------------------------
// Installed?
// ---------------------------------------------------------------------------------------------

fn service_exists() -> bool {
    use windows_sys::Win32::System::Services::*;
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return false;
        }
        let s = OpenServiceW(scm, wide(SERVICE).as_ptr(), SERVICE_QUERY_STATUS);
        let found = !s.is_null();
        if found {
            CloseServiceHandle(s);
        }
        CloseServiceHandle(scm);
        found
    }
}

/// Test hook for the UI: `SCCMM_ZT_API=<base url>|<token>` talks to a stand-in service.
fn stand_in() -> Option<Api> {
    let v = std::env::var("SCCMM_ZT_API").ok()?;
    let (base, token) = v.split_once('|')?;
    base.starts_with("http://127.0.0.1:").then(|| Api { base: base.into(), token: token.into() })
}

pub fn installed() -> bool {
    if stand_in().is_some() {
        return true;
    }
    let d = program_data();
    d.join("zerotier-one_x64.exe").is_file() || d.join("zerotier-one_x86.exe").is_file() || service_exists()
}

// ---------------------------------------------------------------------------------------------
// The local API
// ---------------------------------------------------------------------------------------------

/// The token: the user's copy, else the service's own (readable when running as admin).
pub fn read_token() -> Option<String> {
    let mut places = Vec::new();
    if let Some(u) = user_dir() {
        places.push(u.join(TOKEN));
        places.push(u.join("One").join(TOKEN));
    }
    places.push(program_data().join(TOKEN));
    places.iter().find_map(|p| std::fs::read_to_string(p).ok()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

fn port() -> u16 {
    std::fs::read_to_string(program_data().join("zerotier-one.port")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(9993)
}

#[derive(Clone, Debug)]
pub struct Api {
    pub base: String,
    pub token: String,
}

#[derive(Debug, PartialEq)]
pub enum ApiError {
    /// The service isn't answering.
    Down,
    /// Wrong or missing token.
    Denied,
    NotFound,
    Other(String),
}

impl ApiError {
    pub fn text(&self) -> String {
        match self {
            ApiError::Down => crate::i18n::tr("ZEROTIER ISN'T ANSWERING: IS ITS SERVICE RUNNING?").into(),
            ApiError::Denied => crate::i18n::tr("ZEROTIER REFUSED THE MANAGER: PRESS FINISH SETUP").into(),
            ApiError::NotFound => crate::i18n::tr("ZEROTIER: NOT FOUND").into(),
            ApiError::Other(e) => format!("ZEROTIER: {e}"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Net {
    pub id: String,
    pub status: String,
    pub ip: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    pub id: String,
    pub authorized: bool,
    pub ip: Option<String>,
}

/// One look at ZeroTier.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snap {
    pub node: String,
    pub online: bool,
    pub nets: Vec<Net>,
    /// Members of the network we host (when it is joined), this PC included.
    pub members: Vec<Member>,
}

/// First IPv4 address of a list like `["10.147.47.3/24", "fd00::1/88"]`, without the prefix length.
fn first_v4(v: &Value) -> Option<String> {
    v.as_array()?.iter().filter_map(Value::as_str).find(|a| a.contains('.')).map(|a| a.split('/').next().unwrap_or(a).to_string())
}

fn str_of(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// 16 hex digits, lower case (spaces and a trailing newline from a paste are dropped). A friend's
/// chat message works too ("my id: 8056c2e21c000001"), as long as it holds exactly one id.
pub fn clean_network_id(s: &str) -> Option<String> {
    let id = |t: &str| (t.len() == 16 && t.bytes().all(|b| b.is_ascii_hexdigit())).then(|| t.to_ascii_lowercase());
    let joined: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(t) = id(&joined) { return Some(t); }
    let mut found = s.split(|c: char| !c.is_ascii_alphanumeric()).filter_map(id).collect::<Vec<_>>();
    found.dedup();
    (found.len() == 1).then(|| found.remove(0))
}

fn valid_node(s: &str) -> bool {
    s.len() == 10 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn network_body() -> Value {
    json!({
        "name": NET_NAME,
        "private": true,
        "enableBroadcast": true,
        "v4AssignMode": { "zt": true },
        "v6AssignMode": { "zt": false, "6plane": false, "rfc4193": false },
        "ipAssignmentPools": [{ "ipRangeStart": format!("{NET_PREFIX}.1"), "ipRangeEnd": format!("{NET_PREFIX}.254") }],
        "routes": [{ "target": format!("{NET_PREFIX}.0/24"), "via": null }],
    })
}

impl Api {
    pub fn local() -> Option<Api> {
        if let Some(a) = stand_in() {
            return Some(a);
        }
        Some(Api { base: format!("http://127.0.0.1:{}", port()), token: read_token()? })
    }

    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, ApiError> {
        let b = body.map(|v| v.to_string().into_bytes()).unwrap_or_default();
        let r = net::request(method, &format!("{}{path}", self.base), &[("X-ZT1-AUTH", &self.token)], &b, &mut |_, _| true)
            .map_err(|_| ApiError::Down)?;
        match r.status {
            200 if r.body.iter().all(u8::is_ascii_whitespace) => Ok(Value::Null),
            200 => serde_json::from_slice(&r.body).map_err(|e| ApiError::Other(e.to_string())),
            401 | 403 => Err(ApiError::Denied),
            404 => Err(ApiError::NotFound),
            s => Err(ApiError::Other(crate::i18n::trf("ERROR {0}", &[&s]))),
        }
    }

    pub fn node(&self) -> Result<(String, bool), ApiError> {
        let v = self.call("GET", "/status", None)?;
        let a = str_of(&v, "address");
        if !valid_node(&a) {
            return Err(ApiError::Other(crate::i18n::tr("NO NODE ADDRESS").into()));
        }
        Ok((a, v.get("online").and_then(Value::as_bool).unwrap_or(false)))
    }

    pub fn networks(&self) -> Result<Vec<Net>, ApiError> {
        let v = self.call("GET", "/network", None)?;
        Ok(v.as_array().map(|a| a.iter().map(net_of).collect()).unwrap_or_default())
    }

    pub fn join(&self, nwid: &str) -> Result<Net, ApiError> {
        self.call("POST", &format!("/network/{nwid}"), Some(&json!({}))).map(|v| net_of(&v))
    }

    pub fn leave(&self, nwid: &str) -> Result<(), ApiError> {
        match self.call("DELETE", &format!("/network/{nwid}"), None) {
            Ok(_) | Err(ApiError::NotFound) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// `reuse` if it is still on this node's controller, else a new network. Returns its id.
    pub fn host_network(&self, node: &str, reuse: Option<&str>) -> Result<String, ApiError> {
        if let Some(id) = reuse.filter(|id| id.starts_with(node)) {
            match self.call("GET", &format!("/controller/network/{id}"), None) {
                Ok(_) => return Ok(id.to_string()),
                Err(ApiError::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        let v = self.call("POST", &format!("/controller/network/{node}______"), Some(&network_body()))?;
        let id = [str_of(&v, "id"), str_of(&v, "nwid")].into_iter().find_map(|s| clean_network_id(&s));
        id.ok_or_else(|| ApiError::Other(crate::i18n::tr("THE CONTROLLER DIDN'T MAKE A NETWORK").into()))
    }

    /// Members of a hosted network; unauthorized ones are let in first. Returns them and how many
    /// were let in now.
    pub fn members(&self, nwid: &str, authorize: bool) -> Result<(Vec<Member>, usize), ApiError> {
        let v = self.call("GET", &format!("/controller/network/{nwid}/member"), None)?;
        let ids: Vec<String> = match &v {
            Value::Object(m) => m.keys().cloned().collect(),
            Value::Array(a) => a.iter().map(|m| [str_of(m, "id"), str_of(m, "address")].into_iter().find(|s| !s.is_empty()).unwrap_or_default()).collect(),
            _ => Vec::new(),
        };
        let (mut out, mut let_in) = (Vec::new(), 0);
        for id in ids.into_iter().filter(|i| valid_node(i)) {
            let path = format!("/controller/network/{nwid}/member/{id}");
            let mut m = self.call("GET", &path, None)?;
            let mut authorized = m.get("authorized").and_then(Value::as_bool).unwrap_or(false);
            if !authorized && authorize {
                m = self.call("POST", &path, Some(&json!({ "authorized": true })))?;
                authorized = m.get("authorized").and_then(Value::as_bool).unwrap_or(true);
                let_in += 1;
            }
            out.push(Member { id, authorized, ip: m.get("ipAssignments").and_then(first_v4) });
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok((out, let_in))
    }

    /// Node, joined networks, and the hosted network's members (letting new ones in).
    pub fn snapshot(&self, hosted: Option<&str>) -> Result<Snap, ApiError> {
        let (node, online) = self.node()?;
        let nets = self.networks()?;
        let mut members = Vec::new();
        if let Some(h) = hosted.filter(|h| h.starts_with(&node) && nets.iter().any(|n| n.id == *h)) {
            members = self.members(h, true)?.0;
        }
        Ok(Snap { node, online, nets, members })
    }
}

fn net_of(v: &Value) -> Net {
    let id = [str_of(v, "id"), str_of(v, "nwid")].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
    Net { id, status: str_of(v, "status"), ip: v.get("assignedAddresses").and_then(first_v4) }
}

// ---------------------------------------------------------------------------------------------
// my_ip.txt (the LAN CO-OP mod's interface binding)
// ---------------------------------------------------------------------------------------------

/// Writes `ip` as the first line of `<system>\my_ip.txt` unless it is already there.
pub fn write_my_ip(system: &Path, ip: &str) -> Result<bool, String> {
    let p = system.join(MY_IP);
    if std::fs::read_to_string(&p).is_ok_and(|s| s.lines().next().map(str::trim) == Some(ip)) {
        return Ok(false);
    }
    std::fs::write(&p, format!("{ip}\r\n")).map(|_| true).map_err(|e| crate::i18n::trf("CAN'T WRITE {0}: {1}", &[&MY_IP, &e]))
}

/// Removes `my_ip.txt` if it still holds `ip` (a file the player wrote is left alone).
pub fn remove_my_ip(system: &Path, ip: &str) {
    let p = system.join(MY_IP);
    if std::fs::read_to_string(&p).is_ok_and(|s| s.lines().next().map(str::trim) == Some(ip)) {
        let _ = std::fs::remove_file(&p);
    }
}

// ---------------------------------------------------------------------------------------------
// Authenticode
// ---------------------------------------------------------------------------------------------

/// The organisation (O=) of the certificate that signed `path`, if Windows trusts the signature.
pub fn signer(path: &Path) -> Result<String, String> {
    use windows_sys::Win32::Security::Cryptography::{CertGetNameStringW, CERT_NAME_ATTR_TYPE, szOID_ORGANIZATION_NAME};
    use windows_sys::Win32::Security::WinTrust::*;
    let wpath = wide(&path.to_string_lossy());
    let mut file = WINTRUST_FILE_INFO { cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: wpath.as_ptr(), hFile: null_mut(), pgKnownSubject: null_mut() };
    unsafe {
        let mut wd: WINTRUST_DATA = std::mem::zeroed();
        wd.cbStruct = std::mem::size_of::<WINTRUST_DATA>() as u32;
        wd.dwUIChoice = WTD_UI_NONE;
        wd.fdwRevocationChecks = WTD_REVOKE_WHOLECHAIN;
        wd.dwProvFlags = WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT;
        wd.dwUnionChoice = WTD_CHOICE_FILE;
        wd.Anonymous.pFile = &mut file;
        wd.dwStateAction = WTD_STATEACTION_VERIFY;
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let r = WinVerifyTrust(null_mut(), &mut action, &mut wd as *mut _ as *mut c_void);
        let out = if r != 0 {
            Err(crate::i18n::trf("NOT VALIDLY SIGNED ({0})", &[&format!("0x{:08X}", r as u32)]))
        } else {
            let pd = WTHelperProvDataFromStateData(wd.hWVTStateData);
            let sg = if pd.is_null() { null_mut() } else { WTHelperGetProvSignerFromChain(pd, 0, 0, 0) };
            if sg.is_null() || (*sg).csCertChain == 0 || (*sg).pasCertChain.is_null() {
                Err(crate::i18n::tr("NO SIGNER CERTIFICATE").to_string())
            } else {
                let cert = (*(*sg).pasCertChain).pCert;
                let mut buf = [0u16; 256];
                let n = CertGetNameStringW(cert, CERT_NAME_ATTR_TYPE, 0, szOID_ORGANIZATION_NAME as *const c_void, buf.as_mut_ptr(), buf.len() as u32);
                Ok(String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)]))
            }
        };
        wd.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(null_mut(), &mut action, &mut wd as *mut _ as *mut c_void);
        out
    }
}

/// Ok only for a valid signature by ZeroTier, Inc.
pub fn check_installer(path: &Path) -> Result<(), String> {
    let org = signer(path)?;
    if org.eq_ignore_ascii_case(SIGNER) {
        Ok(())
    } else {
        Err(crate::i18n::trf("SIGNED BY \"{0}\", NOT {1}: NOT INSTALLED", &[&org, &SIGNER.to_uppercase()]))
    }
}

/// Downloads the MSI to `%TEMP%\sccmodmanager-zerotier\` and checks its signature.
pub fn download_installer(progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<PathBuf, String> {
    let r = net::get(MSI_URL, &[], progress)?;
    if r.status == 451 {
        // "Unavailable for legal reasons": ZeroTier's server refuses some countries.
        return Err(crate::i18n::tr("ZEROTIER REFUSED THE DOWNLOAD (451, YOUR REGION): GET THE WINDOWS INSTALLER FROM ZEROTIER.COM IN YOUR BROWSER, INSTALL IT, THEN PRESS FINISH SETUP").into());
    }
    if r.status != 200 {
        return Err(crate::i18n::trf("ZEROTIER DOWNLOAD FAILED ({0})", &[&r.status]));
    }
    let dir = std::env::temp_dir().join("sccmodmanager-zerotier");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join("ZeroTierOne.msi");
    std::fs::write(&p, &r.body).map_err(|e| crate::i18n::trf("CAN'T SAVE THE INSTALLER: {0}", &[&e]))?;
    if let Err(e) = check_installer(&p) {
        let _ = std::fs::remove_file(&p);
        return Err(e);
    }
    Ok(p)
}

// ---------------------------------------------------------------------------------------------
// The elevated step
// ---------------------------------------------------------------------------------------------

pub const SETUP_ARG: &str = "--coop-setup";
const EXIT_SIGNATURE: i32 = 20;
const EXIT_MSI: i32 = 21;
const EXIT_TOKEN: i32 = 22;
const EXIT_FIREWALL: i32 = 23;
const EXIT_ARGS: i32 = 24;
const ERROR_CANCELLED: i32 = 1223;

/// No trailing backslash: `"C:\x\"` would escape the closing quote.
fn quote(p: &Path) -> String {
    format!("\"{}\"", p.to_string_lossy().trim_end_matches('\\'))
}

/// Arguments for the elevated run (after the exe name).
pub fn setup_args(system: &Path, user_dir: &Path, msi: Option<&Path>) -> String {
    let mut s = format!("{SETUP_ARG} {} {}", quote(system), quote(user_dir));
    if let Some(m) = msi {
        s.push_str(&format!(" --msi {}", quote(m)));
    }
    s
}

/// Starts the manager elevated for the setup step (one Windows prompt) and waits for it.
pub fn run_setup(system: &Path, msi: Option<&Path>) -> Result<(), String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows_sys::Win32::UI::Shell::*;
    let user = user_dir().ok_or(crate::i18n::tr("NO LOCALAPPDATA FOLDER"))?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (file, params, verb) = (wide(&exe.to_string_lossy()), wide(&setup_args(system, &user, msi)), wide("runas"));
    let code = unsafe {
        let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = file.as_ptr();
        sei.lpParameters = params.as_ptr();
        sei.nShow = 1; // SW_SHOWNORMAL: msiexec /qb shows its progress window
        if ShellExecuteExW(&mut sei) == 0 {
            let e = std::io::Error::last_os_error();
            return Err(if e.raw_os_error() == Some(ERROR_CANCELLED) { crate::i18n::tr("CANCELLED AT THE WINDOWS PROMPT").into() } else { crate::i18n::trf("CAN'T GET ADMIN RIGHTS: {0}", &[&e]) });
        }
        if sei.hProcess.is_null() {
            return Err(crate::i18n::tr("THE SETUP DIDN'T START").into());
        }
        WaitForSingleObject(sei.hProcess, INFINITE);
        let mut code = 0u32;
        GetExitCodeProcess(sei.hProcess, &mut code);
        CloseHandle(sei.hProcess);
        code as i32
    };
    match code {
        0 => Ok(()),
        EXIT_SIGNATURE => Err(crate::i18n::tr("THE INSTALLER ISN'T SIGNED BY ZEROTIER: NOT INSTALLED").into()),
        EXIT_MSI => Err(crate::i18n::tr("THE ZEROTIER INSTALLER FAILED OR WAS CANCELLED").into()),
        EXIT_TOKEN => Err(crate::i18n::tr("ZEROTIER HASN'T MADE ITS TOKEN YET: TRY FINISH SETUP AGAIN").into()),
        EXIT_FIREWALL => Err(crate::i18n::tr("COULDN'T ADD THE FIREWALL RULES").into()),
        c => Err(crate::i18n::trf("SETUP FAILED ({0})", &[&c])),
    }
}

fn system32(exe: &str) -> PathBuf {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buf = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    PathBuf::from(String::from_utf16_lossy(&buf[..n.min(buf.len())])).join(exe)
}

/// netsh arguments for the game's inbound rules: (delete, add) per protocol.
pub fn firewall_commands(game: &Path) -> Vec<Vec<String>> {
    let prog = game.to_string_lossy();
    let mut out = Vec::new();
    for proto in ["UDP", "TCP"] {
        let name = format!("name=\"{RULE} ({proto})\"");
        out.push(vec!["advfirewall".into(), "firewall".into(), "delete".into(), "rule".into(), name.clone()]);
        out.push(
            ["advfirewall", "firewall", "add", "rule", &name, "dir=in", "action=allow", &format!("program=\"{prog}\""), &format!("protocol={proto}"), "profile=any", "enable=yes"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        );
    }
    out
}

/// Exit code of the elevated run (`--coop-setup <system> <user dir> [--msi <file>]`).
pub fn setup_main(args: &[String]) -> i32 {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let (Some(system), Some(user)) = (args.first(), args.get(1)) else { return EXIT_ARGS };
    let (system, user) = (PathBuf::from(system), PathBuf::from(user));
    if let Some(msi) = args.iter().position(|a| a == "--msi").and_then(|i| args.get(i + 1)).map(PathBuf::from) {
        // Checked again here: this run has admin rights.
        if check_installer(&msi).is_err() {
            return EXIT_SIGNATURE;
        }
        let st = std::process::Command::new(system32("msiexec.exe")).arg("/i").arg(&msi).arg("/qb").status();
        if !st.is_ok_and(|s| matches!(s.code(), Some(0 | 1641 | 3010))) {
            return EXIT_MSI;
        }
        let _ = std::fs::remove_file(&msi);
    }
    // The service writes its token on first start.
    let src = program_data().join(TOKEN);
    let mut token = None;
    for _ in 0..60 {
        token = std::fs::read(&src).ok().filter(|t| !t.is_empty());
        if token.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let Some(token) = token else { return EXIT_TOKEN };
    let dst = user.join(TOKEN);
    if std::fs::read(&dst).ok().as_deref() != Some(token.as_slice()) && (std::fs::create_dir_all(&user).is_err() || std::fs::write(&dst, &token).is_err()) {
        return EXIT_TOKEN;
    }
    let netsh = system32("netsh.exe");
    for (i, a) in firewall_commands(&system.join(crate::game::GAME_EXE)).iter().enumerate() {
        let mut c = std::process::Command::new(&netsh);
        c.creation_flags(NO_WINDOW);
        for x in a {
            c.raw_arg(x);
        }
        let ok = c.output().is_ok_and(|o| o.status.success());
        // Deleting a rule that isn't there fails: fine.
        if !ok && i % 2 == 1 {
            return EXIT_FIREWALL;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[test]
    fn network_ids() {
        assert_eq!(clean_network_id(" 8056C2E21C000001\r\n").as_deref(), Some("8056c2e21c000001"));
        assert!(clean_network_id("8056c2e21c00000").is_none());
        assert!(clean_network_id("8056c2e21c00000g").is_none());
        assert_eq!(clean_network_id("Network ID: 8056C2E21C000001, see you in LAN").as_deref(), Some("8056c2e21c000001"));
        assert_eq!(clean_network_id("8056c2e21c000001\n8056c2e21c000001").as_deref(), Some("8056c2e21c000001"));
        assert!(clean_network_id("8056c2e21c000001 or 8056c2e21c000002").is_none());
        assert!(clean_network_id("x8056c2e21c000001").is_none());
    }

    #[test]
    fn addresses() {
        assert_eq!(first_v4(&json!(["fd00::1/88", "10.147.47.3/24"])).as_deref(), Some("10.147.47.3"));
        assert_eq!(first_v4(&json!([])), None);
    }

    #[test]
    fn body_and_args() {
        let b = network_body();
        assert_eq!(b["private"], true);
        assert_eq!(b["v4AssignMode"]["zt"], true);
        assert_eq!(b["routes"][0]["target"], "10.147.47.0/24");
        let a = setup_args(Path::new(r"C:\Games\SCC\system\"), Path::new(r"C:\Users\x\AppData\Local\ZeroTier"), Some(Path::new(r"C:\T\z.msi")));
        assert_eq!(a, r#"--coop-setup "C:\Games\SCC\system" "C:\Users\x\AppData\Local\ZeroTier" --msi "C:\T\z.msi""#);
        let fw = firewall_commands(Path::new(r"C:\Games\Splinter Cell\system\Conviction_game.exe"));
        assert_eq!(fw.len(), 4);
        assert_eq!(fw[0][4], r#"name="SCC Mod Manager co-op (UDP)""#);
        assert!(fw[1].contains(&r#"program="C:\Games\Splinter Cell\system\Conviction_game.exe""#.to_string()));
        assert!(fw[1].contains(&"profile=any".to_string()) && fw[3].contains(&"protocol=TCP".to_string()));
    }

    #[test]
    fn my_ip_file() {
        let d = std::env::temp_dir().join(format!("sccmm-myip-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert!(write_my_ip(&d, "10.147.47.9").unwrap());
        assert!(!write_my_ip(&d, "10.147.47.9").unwrap());
        assert_eq!(std::fs::read_to_string(d.join(MY_IP)).unwrap(), "10.147.47.9\r\n");
        remove_my_ip(&d, "10.147.47.8");
        assert!(d.join(MY_IP).exists(), "someone else's address stays");
        remove_my_ip(&d, "10.147.47.9");
        assert!(!d.join(MY_IP).exists());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn signatures() {
        let d = std::env::temp_dir().join(format!("sccmm-sig-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("unsigned.msi");
        std::fs::write(&f, b"not an installer").unwrap();
        assert!(check_installer(&f).is_err());
        std::fs::remove_dir_all(&d).ok();
        // Signed, but not by ZeroTier.
        let pwsh = Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe");
        if pwsh.exists() {
            assert_eq!(signer(pwsh).unwrap(), "Microsoft Corporation");
            assert!(check_installer(pwsh).unwrap_err().contains("NOT ZEROTIER"));
        }
        // The real installer, if a copy was downloaded for testing (SCCMM_ZT_MSI).
        if let Some(m) = std::env::var_os("SCCMM_ZT_MSI").map(PathBuf::from).filter(|p| p.exists()) {
            check_installer(&m).unwrap();
        }
    }

    // ---- a fake ZeroTier service

    #[derive(Default)]
    struct Fake {
        node: String,
        joined: BTreeMap<String, String>,
        networks: BTreeMap<String, BTreeMap<String, bool>>,
        log: Vec<String>,
    }

    fn respond(fake: &Mutex<Fake>, method: &str, path: &str, auth: Option<&str>, body: &str) -> (u32, String) {
        let mut f = fake.lock().unwrap();
        f.log.push(format!("{method} {path} {body}"));
        if auth != Some("tok") {
            return (401, "{}".into());
        }
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let node = f.node.clone();
        match (method, parts.as_slice()) {
            ("GET", ["status"]) => (200, json!({ "address": node, "online": true }).to_string()),
            ("GET", ["network"]) => {
                let nets: Vec<Value> = f
                    .joined
                    .iter()
                    .map(|(id, st)| {
                        let ok = st == "OK";
                        json!({ "id": id, "status": st, "assignedAddresses": if ok { json!(["fd00::1/88", "10.147.47.1/24"]) } else { json!([]) } })
                    })
                    .collect();
                (200, Value::Array(nets).to_string())
            }
            ("POST", ["network", id]) => {
                let st = match f.networks.get(*id) {
                    Some(m) if m.get(&node) == Some(&true) => "OK",
                    Some(_) => "ACCESS_DENIED",
                    None if id.starts_with(&node) => "NOT_FOUND",
                    None => "REQUESTING_CONFIGURATION",
                };
                if let Some(m) = f.networks.get_mut(*id) {
                    m.entry(node.clone()).or_insert(false);
                }
                f.joined.insert(id.to_string(), st.into());
                (200, json!({ "id": id, "status": st }).to_string())
            }
            ("DELETE", ["network", id]) => {
                f.joined.remove(*id);
                (200, "{}".into())
            }
            ("POST", ["controller", "network", id]) if id.ends_with("______") => {
                assert!(body.contains("\"private\":true"));
                let nwid = format!("{node}000001");
                f.networks.insert(nwid.clone(), BTreeMap::new());
                (200, json!({ "id": nwid, "nwid": nwid }).to_string())
            }
            ("GET", ["controller", "network", id]) => match f.networks.contains_key(*id) {
                true => (200, json!({ "id": id }).to_string()),
                false => (404, "{}".into()),
            },
            ("GET", ["controller", "network", id, "member"]) => match f.networks.get(*id) {
                Some(m) => (200, Value::Object(m.keys().map(|k| (k.clone(), json!(1))).collect()).to_string()),
                None => (404, "{}".into()),
            },
            ("GET" | "POST", ["controller", "network", id, "member", mid]) => {
                let set = body.contains("\"authorized\":true");
                let Some(m) = f.networks.get_mut(*id) else { return (404, "{}".into()) };
                let a = m.entry(mid.to_string()).or_insert(false);
                *a |= set;
                let a = *a;
                if a && *mid == node {
                    f.joined.insert(id.to_string(), "OK".into());
                }
                (200, json!({ "id": mid, "authorized": a, "ipAssignments": if a { json!(["10.147.47.7"]) } else { json!([]) } }).to_string())
            }
            _ => (404, "{}".into()),
        }
    }

    /// Serves `fake` on a loopback port until the test ends.
    fn serve(fake: Arc<Mutex<Fake>>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { break };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let (head, body) = loop {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break (String::new(), String::new());
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    let t = String::from_utf8_lossy(&buf).to_string();
                    if let Some(i) = t.find("\r\n\r\n") {
                        let len = t[..i].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                        if buf.len() >= i + 4 + len {
                            break (t[..i].to_string(), t[i + 4..i + 4 + len].to_string());
                        }
                    }
                };
                let mut lines = head.lines();
                let first: Vec<&str> = lines.next().unwrap_or("").split(' ').collect();
                let auth = head.lines().find_map(|l| l.strip_prefix("X-ZT1-AUTH: "));
                let (st, out) = respond(&fake, first.first().copied().unwrap_or(""), first.get(1).copied().unwrap_or(""), auth, &body);
                let _ = write!(s, "HTTP/1.1 {st} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
            }
        });
        base
    }

    #[test]
    fn host_and_join_against_a_fake_service() {
        let fake = Arc::new(Mutex::new(Fake { node: "aaaaaaaaaa".into(), ..Default::default() }));
        let base = serve(fake.clone());
        let bad = Api { base: base.clone(), token: "nope".into() };
        assert_eq!(bad.node(), Err(ApiError::Denied));
        let api = Api { base, token: "tok".into() };
        assert_eq!(api.node().unwrap(), ("aaaaaaaaaa".to_string(), true));

        // HOST: a new network, joined, then this node and a friend let in by the poll.
        let id = api.host_network("aaaaaaaaaa", Some("bbbbbbbbbb000001")).unwrap();
        assert_eq!(id, "aaaaaaaaaa000001");
        api.join(&id).unwrap();
        fake.lock().unwrap().networks.get_mut(&id).unwrap().insert("cccccccccc".into(), false);
        let snap = api.snapshot(Some(&id)).unwrap();
        assert_eq!(snap.members.len(), 2);
        assert!(snap.members.iter().all(|m| m.authorized && m.ip.as_deref() == Some("10.147.47.7")));
        let snap = api.snapshot(Some(&id)).unwrap();
        let n = snap.nets.iter().find(|n| n.id == id).unwrap();
        assert_eq!((n.status.as_str(), n.ip.as_deref()), ("OK", Some("10.147.47.1")));
        // Reused next time, not made again.
        assert_eq!(api.host_network("aaaaaaaaaa", Some(&id)).unwrap(), id);
        assert_eq!(fake.lock().unwrap().log.iter().filter(|l| l.starts_with("POST /controller/network/aaaaaaaaaa______")).count(), 1);
        // A second poll lets nobody in twice.
        let (_, let_in) = api.members(&id, true).unwrap();
        assert_eq!(let_in, 0);

        // JOIN someone else's network, then leave.
        let other = "dddddddddd000001";
        assert_eq!(api.join(other).unwrap().status, "REQUESTING_CONFIGURATION");
        assert!(api.networks().unwrap().iter().any(|n| n.id == other && n.ip.is_none()));
        api.leave(other).unwrap();
        assert!(!api.networks().unwrap().iter().any(|n| n.id == other));
    }

    #[test]
    fn service_down() {
        // Nothing listens on this port.
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        let api = Api { base: format!("http://127.0.0.1:{port}"), token: "tok".into() };
        assert_eq!(api.node(), Err(ApiError::Down));
    }
}
