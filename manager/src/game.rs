//! Finding, launching and stopping Conviction_game.exe.
//!
//! Only the game in the managed folder is touched: a process counts as "the game" when its full
//! image path is `<system dir>\Conviction_game.exe`, so another copy of the game (or anything else
//! that happens to share the file name) is never stopped.

use std::path::{Path, PathBuf};
use std::process::Command;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};

pub const GAME_EXE: &str = "Conviction_game.exe";

fn exe_path(system_dir: &Path) -> PathBuf {
    system_dir.join(GAME_EXE)
}

/// Which exe it is: the PE header's TimeDateStamp and SizeOfImage (the 4 GB flag doesn't change
/// them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExeId {
    pub stamp: u32,
    pub image_size: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    Retail,
    Ubi2015,
    Steam,
    Unknown,
}

/// The builds the mods know (scc::GameBuild in common\scc.h).
pub const RETAIL: ExeId = ExeId { stamp: 0x4BF6_EA5E, image_size: 0x0112_1000 };
pub const UBI2015: ExeId = ExeId { stamp: 0x55DC_9376, image_size: 0x0112_2000 };
pub const STEAM: ExeId = ExeId { stamp: 0x4C09_7BE1, image_size: 0x0117_A000 };

impl ExeId {
    pub fn build(self) -> Build {
        match self {
            RETAIL => Build::Retail,
            UBI2015 => Build::Ubi2015,
            STEAM => Build::Steam,
            _ => Build::Unknown,
        }
    }
}

impl Build {
    pub fn label(self) -> &'static str {
        match self {
            Build::Retail => crate::i18n::mark("RETAIL 1.04"),
            Build::Ubi2015 => crate::i18n::mark("UBISOFT CONNECT 2015"),
            Build::Steam => crate::i18n::mark("STEAM"),
            Build::Unknown => crate::i18n::mark("UNKNOWN"),
        }
    }
}

pub(crate) fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

pub(crate) fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The PE header offset and the id of a 32-bit exe's bytes.
pub fn exe_id(b: &[u8]) -> Option<(usize, ExeId)> {
    if b.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(b, 0x3C)? as usize;
    if pe % 4 != 0 || b.get(pe..pe + 4)? != b"PE\0\0" || u16_at(b, pe + 0x18)? != 0x10B {
        return None;
    }
    Some((pe, ExeId { stamp: u32_at(b, pe + 8)?, image_size: u32_at(b, pe + 0x50)? }))
}

/// The game exe's id, from its first 4 KB.
pub fn read_exe_id(system_dir: &Path) -> Option<ExeId> {
    use std::io::Read;
    let mut b = Vec::with_capacity(4096);
    std::fs::File::open(exe_path(system_dir)).ok()?.take(4096).read_to_end(&mut b).ok()?;
    exe_id(&b).map(|(_, id)| id)
}

/// The game's own systemdetection.dll: its PE header's TimeDateStamp.
const SYSTEMDETECTION_STAMP: u32 = 0x4BAB_AC36;

/// True when `systemdetection.dll` next to the game isn't the game's own and imports winsock, as
/// the LAN fixes that replace it do. The same test the mods make (`scc::SystemDetectionReplaced`
/// == 2); the file is only read.
pub fn lan_dll(system_dir: &Path) -> bool {
    let path = system_dir.join("systemdetection.dll");
    let Ok(m) = std::fs::metadata(&path) else { return false };
    if !m.is_file() || m.len() == 0 || m.len() >= 64 << 20 {
        return false;
    }
    std::fs::read(&path).is_ok_and(|b| imports_winsock(&b))
}

/// A 32-bit PE that isn't the game's own systemdetection.dll and imports ws2_32.dll or
/// wsock32.dll. Any bytes are safe: whatever doesn't fit is "no".
fn imports_winsock(b: &[u8]) -> bool {
    let at = |o: u64| usize::try_from(o).ok();
    let u32_ = |o: u64| at(o).and_then(|o| u32_at(b, o)).map(u64::from);
    let u16_ = |o: u64| at(o).and_then(|o| u16_at(b, o)).map(u64::from);
    let Some((pe, id)) = exe_id(b) else { return false };
    if id.stamp == SYSTEMDETECTION_STAMP {
        return false;
    }
    let pe = pe as u64;
    let (Some(sections), Some(opt)) = (u16_(pe + 6), u16_(pe + 0x14)) else { return false };
    let table = pe + 0x18 + opt;
    // An RVA's offset in the file, from the section that holds it.
    let offset = |rva: u64| {
        (0..sections).find_map(|i| {
            let s = table + i * 40;
            let (va, raw, ptr) = (u32_(s + 12)?, u32_(s + 16)?, u32_(s + 20)?);
            (rva >= va && rva < va + raw).then(|| rva - va + ptr)
        })
        .filter(|&o| o < b.len() as u64)
    };
    let Some(dir) = u32_(pe + 0x80).filter(|&r| r != 0).and_then(offset) else { return false };
    for k in 0..64 {
        let d = dir + k * 20;
        if d + 20 > b.len() as u64 {
            break;
        }
        let Some(name) = u32_(d + 12) else { break };
        if name == 0 {
            break;
        }
        let Some(n) = offset(name).and_then(at) else { continue };
        let dll: Vec<u8> = b[n..].iter().take(31).take_while(|&&c| c != 0).copied().collect();
        if dll.eq_ignore_ascii_case(b"ws2_32.dll") || dll.eq_ignore_ascii_case(b"wsock32.dll") {
            return true;
        }
    }
    false
}

/// Case-insensitive path comparison after resolving `.`/`..` and symlinks where possible.
fn same_file(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    norm(a).to_string_lossy().to_lowercase() == norm(b).to_string_lossy().to_lowercase()
}

fn image_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 32768];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// Process ids of the game running from `system_dir`.
pub fn running_pids(system_dir: &Path) -> Vec<u32> {
    pids_of(&exe_path(system_dir))
}

/// Process ids of programs running from the exe `want`.
pub fn pids_of(want: &Path) -> Vec<u32> {
    let name_want = want.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut pids = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return pids;
        }
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut pe) != 0;
        while ok {
            let len = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
            let name = String::from_utf16_lossy(&pe.szExeFile[..len]);
            if name.eq_ignore_ascii_case(&name_want) && image_path(pe.th32ProcessID).is_some_and(|p| same_file(&p, want)) {
                pids.push(pe.th32ProcessID);
            }
            ok = Process32NextW(snap, &mut pe) != 0;
        }
        CloseHandle(snap);
    }
    pids
}

pub fn is_running(system_dir: &Path) -> bool {
    !running_pids(system_dir).is_empty()
}

/// Kills the game running from `system_dir`. Returns how many processes were stopped.
pub fn stop(system_dir: &Path) -> usize {
    let mut n = 0;
    for pid in running_pids(system_dir) {
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !h.is_null() {
                if TerminateProcess(h, 1) != 0 {
                    n += 1;
                }
                CloseHandle(h);
            }
        }
    }
    n
}

/// Waits (blocking, up to `timeout_ms`) until the game is gone.
pub fn wait_stopped(system_dir: &Path, timeout_ms: u64) -> bool {
    let start = std::time::Instant::now();
    while is_running(system_dir) {
        if start.elapsed().as_millis() as u64 > timeout_ms {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    true
}

/// How PLAY started the game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Started {
    Direct,
    /// Ubisoft Connect starts it; the game shows up a few seconds later.
    Connect,
    /// Steam and then Ubisoft Connect start it asynchronously.
    Steam,
}

/// Opens a launcher URL through its registered Windows handler.
fn launch_url(url: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, url) = (wide("open"), wide(url));
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), url.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    r as isize > 32
}

fn launch_connect(product: u32) -> bool {
    launch_url(&format!("uplay://launch/{product}/0"))
}

/// Both the ASI checkbox and its master setting must be on. The ASI only knows
/// the Ubisoft Connect 2015 executable; leave other builds on their normal path.
fn skip_connect(system_dir: &Path) -> bool {
    launcher_skip_enabled(system_dir, Build::Ubi2015, "ConvictionNoConnect")
}

/// An early ASI handles both startup layers of the original Steam executable.
fn skip_steam(system_dir: &Path) -> bool {
    launcher_skip_enabled(system_dir, Build::Steam, "ConvictionNoSteam")
}

fn launcher_skip_enabled(system_dir: &Path, build: Build, stem: &str) -> bool {
    if read_exe_id(system_dir).map(|id| id.build()) != Some(build) {
        return false;
    }
    let scripts = system_dir.join("scripts");
    if !scripts.join(format!("{stem}.asi")).is_file() {
        return false;
    }
    crate::ini::IniFile::load(&scripts.join(format!("{stem}.ini")))
        .ok()
        .and_then(|ini| ini.get("MAIN", "Enabled").and_then(|v| v.parse::<i32>().ok()))
        == Some(1)
}

/// Starts the game. With the matching launcher-skip mod enabled, starts the exe directly; otherwise a Ubisoft
/// Connect install goes the way Connect's own shortcuts do (started
/// directly, its exe loads Connect's ubiorbitapi_r2.dll and can hand the start to Connect). Otherwise
/// the exe runs from its system folder (its working directory), with no shell and no arguments.
pub fn launch(system_dir: &Path) -> Result<(Started, Option<String>), String> {
    let exe = exe_path(system_dir);
    if !std::fs::metadata(&exe).is_ok_and(|m| m.is_file()) {
        return Err(crate::i18n::tr("GAME NOT FOUND").to_string());
    }
    // Each mod rewrites its log at startup: keep the last session's for COPY LOGS.
    crate::diagnostics::keep_previous_logs(system_dir);
    let settings = std::env::current_exe().ok().map(|e| e.with_file_name("SCCModManager.ini"));
    let paths = crate::saves::Paths::find(settings.as_deref());
    // A display-name preference must not prevent an otherwise working game from starting.
    let (username, warning) = match crate::profiles::prepare_player(system_dir, paths.user_ini.as_deref()) {
        Ok(name) => (name, None),
        Err(e) => (String::new(), Some(e)),
    };
    let local_steam = skip_steam(system_dir);
    if !local_steam && steam_install(system_dir) {
        if !launch_url(&format!("steam://rungameid/{STEAM_APP}")) {
            return Err(crate::i18n::tr("COULD NOT START STEAM").to_string());
        }
        return Ok((Started::Steam, warning));
    }
    if !local_steam && !skip_connect(system_dir) && ubisoft_product(system_dir).is_some_and(launch_connect) {
        return Ok((Started::Connect, warning));
    }
    let mut command = Command::new(&exe);
    command.current_dir(system_dir);
    if !username.is_empty() { command.env("SCC_PLAYER_NAME", username); }
    if let Some(saves) = paths.saves { command.env("SCC_NOCONNECT_SAVE_DIR", saves); }
    command.spawn().map(|_| (Started::Direct, warning)).map_err(|e| crate::i18n::trf("LAUNCH FAILED: {0}", &[&e]))
}

/// The system folder for a folder the player picked: the game root, `src`, or `src\system` itself.
pub fn find_system(dir: &Path) -> Option<PathBuf> {
    [dir.to_path_buf(), dir.join("system"), dir.join("src").join("system")].into_iter().find(|d| exe_path(d).is_file())
}

// ---- installs the launchers know

const UBI_LAUNCHER: &str = r"SOFTWARE\WOW6432Node\Ubisoft\Launcher";
/// Steam's app id for the game (store.steampowered.com/app/33220).
const STEAM_APP: &str = "33220";

/// A registry or VDF path as a Windows path: `\` separators, no trailing one.
fn norm(s: &str) -> PathBuf {
    let s = s.trim().replace('/', "\\");
    let t = s.trim_end_matches('\\');
    PathBuf::from(if t.ends_with(':') { format!("{t}\\") } else { t.to_string() })
}

/// Ubisoft Connect's own folder.
pub fn launcher_dir() -> Option<PathBuf> {
    crate::reg::string(crate::reg::HKEY_LOCAL_MACHINE, UBI_LAUNCHER, "InstallDir").map(|s| norm(&s))
}

/// Start Browse at Ubisoft's game/install location, or C:\ on a machine without it.
pub fn browse_dir() -> PathBuf {
    let mut dirs: Vec<PathBuf> = ubisoft_installs().into_iter().filter(|(id, _)| *id == 2).map(|(_, p)| p).collect();
    let usual = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"))
        .join("Ubisoft").join("Ubisoft Game Launcher");
    for launcher in launcher_dir().into_iter().chain(Some(usual)) {
        dirs.push(launcher.join("games"));
        dirs.push(launcher);
    }
    first_browse_dir(dirs)
}

fn first_browse_dir(dirs: impl IntoIterator<Item = PathBuf>) -> PathBuf {
    dirs.into_iter().find(|p| p.is_dir()).unwrap_or_else(|| PathBuf::from(r"C:\"))
}

/// Games Ubisoft Connect installed: (product id, game root) from `Installs\<id>\InstallDir`.
fn ubisoft_installs() -> Vec<(u32, PathBuf)> {
    use crate::reg::{string, subkeys, HKEY_LOCAL_MACHINE};
    let key = format!(r"{UBI_LAUNCHER}\Installs");
    subkeys(HKEY_LOCAL_MACHINE, &key)
        .into_iter()
        .filter_map(|id| Some((id.parse().ok()?, norm(&string(HKEY_LOCAL_MACHINE, &format!(r"{key}\{id}"), "InstallDir")?))))
        .collect()
}

/// Ubisoft Connect's product id when `system_dir` is in a game it installed.
pub fn ubisoft_product(system_dir: &Path) -> Option<u32> {
    let root = system_dir.parent()?.parent()?;
    ubisoft_installs().into_iter().find(|(_, r)| same_file(r, root)).map(|(id, _)| id)
}

/// The strings of a line of a Valve KeyValues file (`"key"  "value"`), with `\\` and `\"` unescaped.
fn vdf_strings(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut inside, mut esc) = (Vec::new(), String::new(), false, false);
    for ch in line.chars() {
        match (inside, esc, ch) {
            (false, _, '"') => inside = true,
            (false, _, _) => {}
            (true, true, c) => {
                cur.push(c);
                esc = false;
            }
            (true, false, '\\') => esc = true,
            (true, false, '"') => {
                out.push(std::mem::take(&mut cur));
                inside = false;
            }
            (true, false, c) => cur.push(c),
        }
    }
    out
}

/// Every value of `"key" "value"` lines in a VDF / ACF text.
fn vdf_values(text: &str, key: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| match vdf_strings(l).as_slice() {
            [k, v] if k.eq_ignore_ascii_case(key) && !v.is_empty() => Some(v.clone()),
            _ => None,
        })
        .collect()
}

/// Game roots of Steam app 33220: each library in `libraryfolders.vdf` that has
/// `appmanifest_33220.acf`, joined with that manifest's `installdir`.
fn steam_installs() -> Vec<PathBuf> {
    use crate::reg::{string, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let Some(steam) = string(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")
        .or_else(|| string(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"))
        .map(|s| norm(&s))
    else {
        return Vec::new();
    };
    let vdf = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")).unwrap_or_default();
    let mut libs = vec![steam];
    libs.extend(vdf_values(&vdf, "path").iter().map(|p| norm(p)));
    libs.into_iter()
        .filter_map(|lib| {
            let apps = lib.join("steamapps");
            let acf = std::fs::read_to_string(apps.join(format!("appmanifest_{STEAM_APP}.acf"))).ok()?;
            let dir = vdf_values(&acf, "installdir").into_iter().next()?;
            // One plain folder name, nothing that climbs out of common\.
            let one = Path::new(&dir).components().count() == 1 && matches!(Path::new(&dir).components().next(), Some(std::path::Component::Normal(_)));
            one.then(|| apps.join("common").join(dir))
        })
        .collect()
}

/// Match the managed folder to an actual Steam app 33220 installation.
fn steam_install(system_dir: &Path) -> bool {
    steam_install_from(system_dir, &steam_installs())
}

/// A standard Steam library path also works when Steam's registry/VDF isn't readable.
fn steam_install_from(system_dir: &Path, roots: &[PathBuf]) -> bool {
    let root = system_dir.parent().and_then(Path::parent);
    let standard_path = root.and_then(Path::parent).is_some_and(|common| {
        common.file_name().is_some_and(|n| n.eq_ignore_ascii_case("common"))
            && common.parent().and_then(Path::file_name).is_some_and(|n| n.eq_ignore_ascii_case("steamapps"))
    });
    standard_path || roots.iter().filter_map(|root| find_system(root)).any(|system| same_file(&system, system_dir))
}

/// The system folder of a game Ubisoft Connect or Steam installed, if there is one.
pub fn detect() -> Option<PathBuf> {
    ubisoft_installs().into_iter().map(|(_, r)| r).chain(steam_installs()).find_map(|r| find_system(&r))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A 32-bit DLL with one section (RVA 0x1000 at file offset 0x200) holding an import
    /// directory that names `dlls`.
    pub(crate) fn dll(stamp: u32, dlls: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        b[..2].copy_from_slice(b"MZ");
        b[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        let pe = 0x80;
        b[pe..pe + 4].copy_from_slice(b"PE\0\0");
        b[pe + 6..pe + 8].copy_from_slice(&1u16.to_le_bytes());
        b[pe + 8..pe + 12].copy_from_slice(&stamp.to_le_bytes());
        b[pe + 0x14..pe + 0x16].copy_from_slice(&0xE0u16.to_le_bytes());
        b[pe + 0x18..pe + 0x1A].copy_from_slice(&0x10Bu16.to_le_bytes());
        b[pe + 0x80..pe + 0x84].copy_from_slice(&0x1000u32.to_le_bytes());
        let s = pe + 0x18 + 0xE0;
        b[s..s + 5].copy_from_slice(b".idat");
        b[s + 12..s + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        b[s + 16..s + 20].copy_from_slice(&0x200u32.to_le_bytes());
        b[s + 20..s + 24].copy_from_slice(&0x200u32.to_le_bytes());
        // Descriptors at 0x200 (a zero one ends them), names from 0x300.
        let mut name = 0x300;
        for (i, n) in dlls.iter().enumerate() {
            let d = 0x200 + i * 20;
            b[d + 12..d + 16].copy_from_slice(&(name as u32 - 0x200 + 0x1000).to_le_bytes());
            b[name..name + n.len()].copy_from_slice(n.as_bytes());
            name += n.len() + 1;
        }
        b
    }

    #[test]
    fn lan_dll_is_a_replaced_systemdetection_that_imports_winsock() {
        assert!(imports_winsock(&dll(0x5000_0000, &["KERNEL32.dll", "WS2_32.dll"])));
        assert!(imports_winsock(&dll(0x5000_0000, &["wsock32.DLL"])));
        assert!(!imports_winsock(&dll(0x5000_0000, &["KERNEL32.dll", "USER32.dll"])));
        assert!(!imports_winsock(&dll(SYSTEMDETECTION_STAMP, &["WS2_32.dll"])), "the game's own");
        assert!(!imports_winsock(b"original"));

        let dir = std::env::temp_dir().join(format!("sccmm-landll-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!lan_dll(&dir), "missing");
        std::fs::write(dir.join("systemdetection.dll"), dll(0x5000_0000, &["WS2_32.dll"])).unwrap();
        assert!(lan_dll(&dir));
        std::fs::write(dir.join("systemdetection.dll"), dll(SYSTEMDETECTION_STAMP, &[])).unwrap();
        assert!(!lan_dll(&dir));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Cut short anywhere, or with any header field at its largest, it's read without a panic.
    #[test]
    fn lan_dll_check_survives_bad_bytes() {
        let good = dll(0x5000_0000, &["WS2_32.dll"]);
        for n in 0..good.len() {
            let _ = imports_winsock(&good[..n]);
        }
        for at in 0..0x300 {
            for v in [0xFFu8, 0x7F, 0x80] {
                let mut b = good.clone();
                b[at] = v;
                let _ = imports_winsock(&b);
            }
        }
        for at in (0..0x2FC).step_by(2) {
            let mut b = good.clone();
            b[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            let _ = imports_winsock(&b);
        }
    }

    #[test]
    fn browse_prefers_existing_ubisoft_directory_and_falls_back_to_c() {
        let root = std::env::temp_dir().join(format!("sccmm-browse-{}", std::process::id()));
        let games = root.join("games");
        let missing = root.join("missing");
        std::fs::create_dir_all(&games).unwrap();
        assert_eq!(first_browse_dir([missing.clone(), games.clone(), root.clone()]), games);
        assert_eq!(first_browse_dir([missing]), PathBuf::from(r"C:\"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tells_builds_apart() {
        let mut b = vec![0u8; 0x200];
        b[..2].copy_from_slice(b"MZ");
        b[0x3C..0x40].copy_from_slice(&0x120u32.to_le_bytes());
        b[0x120..0x124].copy_from_slice(b"PE\0\0");
        b[0x138..0x13A].copy_from_slice(&0x10Bu16.to_le_bytes());
        let with = |id: ExeId| {
            let mut b = b.clone();
            b[0x128..0x12C].copy_from_slice(&id.stamp.to_le_bytes());
            b[0x170..0x174].copy_from_slice(&id.image_size.to_le_bytes());
            exe_id(&b).map(|(pe, id)| (pe, id.build()))
        };
        assert_eq!(with(RETAIL), Some((0x120, Build::Retail)));
        assert_eq!(with(UBI2015), Some((0x120, Build::Ubi2015)));
        assert_eq!(with(STEAM), Some((0x120, Build::Steam)));
        assert_eq!(Build::Steam.label(), "STEAM");
        assert_eq!(with(ExeId { stamp: STEAM.stamp, image_size: RETAIL.image_size }), Some((0x120, Build::Unknown)));
        assert_eq!(with(ExeId { stamp: RETAIL.stamp, image_size: UBI2015.image_size }), Some((0x120, Build::Unknown)));
        assert_eq!(exe_id(b"MZ"), None);
    }

    #[test]
    fn steam_launch_matches_library_path_or_registered_install() {
        let base = std::env::temp_dir().join(format!("sccmm-steam-launch-{}", std::process::id()));
        let root = base.join("custom install");
        let system = root.join("src/system");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(exe_path(&system), b"test marker").unwrap();
        assert!(steam_install_from(&system, &[root]));
        assert!(!steam_install_from(&system, &[]));
        assert!(steam_install_from(Path::new(r"D:\SteamLibrary\steamapps\common\Conviction\src\system"), &[]));
        assert!(steam_install_from(Path::new(r"D:\STEAMAPPS\COMMON\Conviction\src\system"), &[]));
        assert!(!steam_install_from(Path::new(r"D:\games\Conviction\src\system"), &[]));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn launcher_paths() {
        let ubi = "C:/Program Files (x86)/Ubisoft/Ubisoft Game Launcher/games/Splinter Cell Conviction/";
        assert_eq!(norm(ubi), PathBuf::from(r"C:\Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games\Splinter Cell Conviction"));
        assert_eq!(norm("D:/"), PathBuf::from("D:\\"));
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Steam \\\"Library\\\"\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"33220\"\t\t\"123\"\n\t\t}\n\t}\n}\n";
        assert_eq!(vdf_values(vdf, "path"), vec![r"C:\Program Files (x86)\Steam".to_string(), r#"D:\Steam "Library""#.to_string()]);
        assert!(vdf_values(vdf, "label").is_empty());
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"33220\"\n\t\"installdir\"\t\t\"Tom Clancy's Splinter Cell Conviction\"\n}\n";
        assert_eq!(vdf_values(acf, "INSTALLDIR"), vec!["Tom Clancy's Splinter Cell Conviction".to_string()]);
    }

    #[test]
    fn finds_the_system_folder() {
        let root = std::env::temp_dir().join(format!("sccmm-game-{}", std::process::id()));
        let sys = root.join("src").join("system");
        std::fs::create_dir_all(&sys).unwrap();
        assert_eq!(find_system(&root), None);
        std::fs::write(sys.join(GAME_EXE), b"").unwrap();
        assert_eq!(find_system(&root), Some(sys.clone()));
        assert_eq!(find_system(&root.join("src")), Some(sys.clone()));
        assert_eq!(find_system(&sys), Some(sys.clone()));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn launcher_skip_requires_enabled_mod_and_supported_build() {
        let sys = std::env::temp_dir().join(format!("sccmm-no-connect-{}", std::process::id()));
        let scripts = sys.join("scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        let mut exe = vec![0u8; 0x200];
        exe[..2].copy_from_slice(b"MZ");
        exe[0x3C..0x40].copy_from_slice(&0x120u32.to_le_bytes());
        exe[0x120..0x124].copy_from_slice(b"PE\0\0");
        exe[0x138..0x13A].copy_from_slice(&0x10Bu16.to_le_bytes());
        exe[0x128..0x12C].copy_from_slice(&UBI2015.stamp.to_le_bytes());
        exe[0x170..0x174].copy_from_slice(&UBI2015.image_size.to_le_bytes());
        std::fs::write(exe_path(&sys), &exe).unwrap();
        let ini = scripts.join("ConvictionNoConnect.ini");
        std::fs::write(&ini, "[MAIN]\nEnabled=1\n").unwrap();
        assert!(!skip_connect(&sys));
        let asi = scripts.join("ConvictionNoConnect.asi");
        std::fs::write(&asi, b"test marker").unwrap();
        assert!(skip_connect(&sys));
        for content in ["[MAIN]\nEnabled=0\n", "[MAIN]\nEnabled=invalid\n", "[MAIN]\nEnabled=-1\n", "[MAIN]\n"] {
            std::fs::write(&ini, content).unwrap();
            assert!(!skip_connect(&sys), "{content}");
        }
        std::fs::write(&ini, "[MAIN]\nEnabled=1\n").unwrap();
        std::fs::rename(&asi, scripts.join("ConvictionNoConnect.asi.disabled")).unwrap();
        assert!(!skip_connect(&sys));
        std::fs::write(&asi, b"test marker").unwrap();
        exe[0x128..0x12C].copy_from_slice(&RETAIL.stamp.to_le_bytes());
        exe[0x170..0x174].copy_from_slice(&RETAIL.image_size.to_le_bytes());
        std::fs::write(exe_path(&sys), &exe).unwrap();
        assert!(!skip_connect(&sys));
        exe[0x128..0x12C].copy_from_slice(&STEAM.stamp.to_le_bytes());
        exe[0x170..0x174].copy_from_slice(&STEAM.image_size.to_le_bytes());
        std::fs::write(exe_path(&sys), &exe).unwrap();
        assert!(!skip_connect(&sys));
        // Steam's separate package is the only way to select its direct path.
        let steam_ini = scripts.join("ConvictionNoSteam.ini");
        let steam_asi = scripts.join("ConvictionNoSteam.asi");
        std::fs::write(&steam_ini, "[MAIN]\nEnabled=1\n").unwrap();
        assert!(!skip_steam(&sys));
        std::fs::write(&steam_asi, b"test marker").unwrap();
        assert!(skip_steam(&sys));
        for content in ["[MAIN]\nEnabled=0\n", "[MAIN]\nEnabled=invalid\n", "[MAIN]\nEnabled=-1\n", "[MAIN]\n"] {
            std::fs::write(&steam_ini, content).unwrap();
            assert!(!skip_steam(&sys), "{content}");
        }
        std::fs::write(&steam_ini, "[MAIN]\nEnabled=1\n").unwrap();
        std::fs::rename(&steam_asi, scripts.join("ConvictionNoSteam.asi.disabled")).unwrap();
        assert!(!skip_steam(&sys));
        std::fs::write(&steam_asi, b"test marker").unwrap();
        exe[0x128..0x12C].copy_from_slice(&UBI2015.stamp.to_le_bytes());
        exe[0x170..0x174].copy_from_slice(&UBI2015.image_size.to_le_bytes());
        std::fs::write(exe_path(&sys), &exe).unwrap();
        assert!(!skip_steam(&sys));
        exe[0x128..0x12C].copy_from_slice(&RETAIL.stamp.to_le_bytes());
        exe[0x170..0x174].copy_from_slice(&RETAIL.image_size.to_le_bytes());
        std::fs::write(exe_path(&sys), &exe).unwrap();
        assert!(!skip_steam(&sys));
        std::fs::remove_dir_all(&sys).unwrap();
    }
}
