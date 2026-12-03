//! Installing and removing the manager itself, with no installer framework.
//!
//! `SCCModManager-Setup.exe` is this same exe: started under a name with "setup" in it (or with
//! `--install`) it copies itself to `%LOCALAPPDATA%\Programs\SCC Mod Manager` (per user, no admin),
//! registers there (Settings > Apps and Control Panel's uninstall entry, App Paths for Win+R, Start
//! menu and desktop shortcuts), offers the game's Microsoft runtimes when they're missing and starts
//! the installed copy. `--uninstall` (what Apps runs) closes the manager and takes all of that away
//! again. The game folder, the mods in it and the saves are never touched.
//!
//! The runtimes are Microsoft's own installers: VC++ 2005 gets its own entry in Apps. DirectX June
//! 2010 has no uninstaller and its DLLs are shared with other games, so it's left in place.

use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use crate::i18n::{tr, trf};
use crate::reg::{self, Value, HKEY_CURRENT_USER};

pub const INSTALL_ARG: &str = "--install";
pub const UNINSTALL_ARG: &str = "--uninstall";

const APP_NAME: &str = "SCC Mod Manager";
const EXE_NAME: &str = "SCCModManager.exe";
const PUBLISHER: &str = "sccmods";
const URL: &str = "https://github.com/sccmods/modmanager";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\SCCModManager";
const APP_PATHS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths\SCCModManager.exe";
/// The entry the old Inno Setup installer made, replaced by ours.
const INNO_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{5C3B8E2A-7F41-4D6C-9A1E-2B7D4F0C8E61}_is1";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Handles the install / uninstall runs. None: start the manager as usual.
pub fn main(args: &[String]) -> Option<i32> {
    let exe = std::env::current_exe().ok()?;
    let setup_name = exe.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup"));
    let first = args.first().map(String::as_str);
    if first == Some(UNINSTALL_ARG) {
        crate::app::lang_startup();
        return Some(match uninstall(&exe) {
            Ok(()) => 0,
            Err(e) => {
                message(&trf("SCC Mod Manager couldn't be removed completely: {0}", &[&e]), true);
                1
            }
        });
    }
    if first == Some(INSTALL_ARG) || (setup_name && args.is_empty()) {
        crate::app::lang_startup();
        return Some(match install(&exe) {
            Ok(()) => 0,
            Err(e) => {
                message(&trf("SCC Mod Manager couldn't be installed: {0}", &[&e]), true);
                1
            }
        });
    }
    None
}

/// At a normal start of the installed copy: keeps the Apps entry's version and size right after a
/// self-update. Nothing for a copy run from anywhere else.
pub fn refresh() {
    let (Ok(exe), Some(dir)) = (std::env::current_exe(), install_dir()) else { return };
    if !same_path(&exe, &dir.join(EXE_NAME)) || reg::string(HKEY_CURRENT_USER, UNINSTALL_KEY, "DisplayName").is_none() {
        return;
    }
    if reg::string(HKEY_CURRENT_USER, UNINSTALL_KEY, "DisplayVersion").as_deref() != Some(env!("CARGO_PKG_VERSION")) {
        let _ = register(&dir.join(EXE_NAME));
    }
}

// ---------------------------------------------------------------------------------------------
// Where things go
// ---------------------------------------------------------------------------------------------

fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY};
    unsafe {
        let mut p: windows_sys::core::PWSTR = null_mut();
        // A fresh profile may not have a Programs directory yet. Resolve its target
        // without requiring it to exist; installation creates it, portable runs don't.
        let ok = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut p) == 0 && !p.is_null();
        let out = ok.then(|| {
            let n = (0..).take_while(|&i| *p.add(i) != 0).count();
            PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))
        });
        CoTaskMemFree(p as *const c_void);
        out
    }
}

/// `%LOCALAPPDATA%\Programs\SCC Mod Manager`.
pub fn install_dir() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_UserProgramFiles).map(|p| p.join(APP_NAME))
}

fn start_menu_link() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Programs).map(|p| p.join(format!("{APP_NAME}.lnk")))
}

/// The Start menu folder the old Inno Setup installer made.
fn old_start_menu_dir() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Programs).map(|p| p.join(APP_NAME))
}

fn desktop_link() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Desktop).map(|p| p.join(format!("{APP_NAME}.lnk")))
}

fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().to_lowercase();
    norm(a) == norm(b)
}

// ---------------------------------------------------------------------------------------------
// Install
// ---------------------------------------------------------------------------------------------

fn install(src: &Path) -> Result<(), String> {
    let dir = install_dir().ok_or_else(|| tr("NO LOCALAPPDATA FOLDER").to_string())?;
    let exe = dir.join(EXE_NAME);
    if !same_path(src, &exe) {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        close_running(&exe);
        copy_exe(src, &exe)?;
    }
    register(&exe).map_err(|e| e.to_string())?;
    // Shortcuts are a convenience: a failure there doesn't undo the install.
    let _ = make_links(&exe, &dir);
    let _ = reg::delete_tree(HKEY_CURRENT_USER, INNO_KEY);
    for old in ["unins000.exe", "unins000.dat"] {
        let _ = std::fs::remove_file(dir.join(old));
    }
    notify_shell();
    runtimes();
    std::process::Command::new(&exe).current_dir(&dir).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// Copies through a temp file; a running copy is renamed aside first (Windows lets a running exe be
/// renamed, not overwritten) and deleted at the installed copy's next start.
fn copy_exe(src: &Path, to: &Path) -> Result<(), String> {
    let new = to.with_extension("exe.new");
    std::fs::copy(src, &new).map_err(|e| e.to_string())?;
    let old = to.with_extension("exe.old");
    let replacing = to.exists();
    if replacing {
        let _ = std::fs::remove_file(&old);
        if let Err(e) = std::fs::rename(to, &old) {
            let _ = std::fs::remove_file(&new);
            return Err(e.to_string());
        }
    }
    if let Err(e) = std::fs::rename(&new, to) {
        if replacing { let _ = std::fs::rename(&old, to); }
        let _ = std::fs::remove_file(&new);
        return Err(e.to_string());
    }
    let _ = std::fs::remove_file(&old);
    Ok(())
}

/// The Apps / Control Panel entry and App Paths.
fn register(exe: &Path) -> std::io::Result<()> {
    let dir = exe.parent().unwrap_or(exe);
    let exe_s = exe.display().to_string();
    let uninstall = format!("\"{exe_s}\" {UNINSTALL_ARG}");
    let icon = format!("{exe_s},0");
    let size_kb = std::fs::metadata(exe).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
    let date = today();
    let dir_s = dir.display().to_string();
    reg::set(
        HKEY_CURRENT_USER,
        UNINSTALL_KEY,
        &[
            ("DisplayName", Value::Str(APP_NAME)),
            ("DisplayVersion", Value::Str(env!("CARGO_PKG_VERSION"))),
            ("Publisher", Value::Str(PUBLISHER)),
            ("DisplayIcon", Value::Str(&icon)),
            ("InstallLocation", Value::Str(&dir_s)),
            ("InstallDate", Value::Str(&date)),
            ("UninstallString", Value::Str(&uninstall)),
            ("QuietUninstallString", Value::Str(&uninstall)),
            ("URLInfoAbout", Value::Str(URL)),
            ("HelpLink", Value::Str(URL)),
            ("EstimatedSize", Value::Dword(size_kb)),
            ("NoModify", Value::Dword(1)),
            ("NoRepair", Value::Dword(1)),
        ],
    )?;
    reg::set(HKEY_CURRENT_USER, APP_PATHS_KEY, &[("", Value::Str(&exe_s)), ("Path", Value::Str(&dir_s))])
}

/// YYYYMMDD, as Apps expects InstallDate.
fn today() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!("{:04}{:02}{:02}", t.wYear, t.wMonth, t.wDay)
}

fn make_links(exe: &Path, dir: &Path) -> Result<(), String> {
    if let Some(old) = old_start_menu_dir() {
        let _ = std::fs::remove_file(old.join(format!("{APP_NAME}.lnk")));
        let _ = std::fs::remove_dir(old);
    }
    let mut out = Ok(());
    for link in [start_menu_link(), desktop_link()].into_iter().flatten() {
        if let Err(e) = shortcut(&link, exe, dir) {
            out = Err(e);
        }
    }
    out
}

/// Tells Explorer the Start menu and the Apps list changed.
fn notify_shell() {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
}

// ---- .lnk files through the shell's IShellLinkW (COM by hand: windows-sys has no interfaces)

type Hr = i32;
type Fn0 = usize;

#[repr(C)]
struct UnknownVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const windows_sys::core::GUID, *mut *mut c_void) -> Hr,
    add_ref: Fn0,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct ShellLinkVtbl {
    base: UnknownVtbl,
    get_path: Fn0,
    get_id_list: Fn0,
    set_id_list: Fn0,
    get_description: Fn0,
    set_description: unsafe extern "system" fn(*mut c_void, *const u16) -> Hr,
    get_working_directory: Fn0,
    set_working_directory: unsafe extern "system" fn(*mut c_void, *const u16) -> Hr,
    get_arguments: Fn0,
    set_arguments: Fn0,
    get_hotkey: Fn0,
    set_hotkey: Fn0,
    get_show_cmd: Fn0,
    set_show_cmd: Fn0,
    get_icon_location: Fn0,
    set_icon_location: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> Hr,
    set_relative_path: Fn0,
    resolve: Fn0,
    set_path: unsafe extern "system" fn(*mut c_void, *const u16) -> Hr,
}

#[repr(C)]
struct PersistFileVtbl {
    base: UnknownVtbl,
    get_class_id: Fn0,
    is_dirty: Fn0,
    load: Fn0,
    save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> Hr,
}

const CLSID_SHELL_LINK: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
const IID_SHELL_LINK_W: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
const IID_PERSIST_FILE: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);

fn shortcut(link: &Path, exe: &Path, dir: &Path) -> Result<(), String> {
    use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    let check = |hr: Hr, what: &str| if hr < 0 { Err(format!("{what} 0x{:08X}", hr as u32)) } else { Ok(()) };
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut sl: *mut c_void = null_mut();
        check(CoCreateInstance(&CLSID_SHELL_LINK, null_mut(), CLSCTX_INPROC_SERVER, &IID_SHELL_LINK_W, &mut sl), "ShellLink")?;
        let vt = &**(sl as *mut *const ShellLinkVtbl);
        let (exe_w, dir_w, desc_w) = (wide(&exe.display().to_string()), wide(&dir.display().to_string()), wide(APP_NAME));
        let mut r = check((vt.set_path)(sl, exe_w.as_ptr()), "SetPath")
            .and(check((vt.set_working_directory)(sl, dir_w.as_ptr()), "SetWorkingDirectory"))
            .and(check((vt.set_description)(sl, desc_w.as_ptr()), "SetDescription"))
            .and(check((vt.set_icon_location)(sl, exe_w.as_ptr(), 0), "SetIconLocation"));
        if r.is_ok() {
            let mut pf: *mut c_void = null_mut();
            r = check((vt.base.query_interface)(sl, &IID_PERSIST_FILE, &mut pf), "IPersistFile");
            if r.is_ok() {
                let pvt = &**(pf as *mut *const PersistFileVtbl);
                let link_w = wide(&link.display().to_string());
                r = check((pvt.save)(pf, link_w.as_ptr(), 1), "Save");
                (pvt.base.release)(pf);
            }
        }
        (vt.base.release)(sl);
        r
    }
}

// ---------------------------------------------------------------------------------------------
// The game's runtimes
// ---------------------------------------------------------------------------------------------

struct Runtime {
    title: &'static str,
    url: &'static str,
    file: &'static str,
    args: &'static str,
    missing: fn() -> bool,
}

const RUNTIMES: [Runtime; 2] = [
    Runtime {
        title: "Visual C++ 2005",
        url: "https://download.microsoft.com/download/8/B/4/8B42259F-5D70-43F4-AC2E-4B208FD8D66A/vcredist_x86.EXE",
        file: "vcredist2005_x86.exe",
        args: "/q",
        missing: vc_missing,
    },
    Runtime {
        title: "DirectX (June 2010)",
        url: "https://download.microsoft.com/download/1/7/1/1718CCC4-6315-4D8E-9543-8E28A4E18C4C/dxwebsetup.exe",
        file: "dxwebsetup.exe",
        args: "/Q",
        missing: dx_missing,
    },
];

fn windows_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
}

/// The game's MSVCR80 / MSVCP80 (VC++ 2005, x86) live in WinSxS.
fn vc_missing() -> bool {
    let sxs = windows_dir().join("WinSxS");
    !std::fs::read_dir(sxs).is_ok_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().to_lowercase().starts_with("x86_microsoft.vc80.crt_1fc8b3b9a1e18e3b_")))
}

/// The game imports these x86 DirectX DLLs and creates XAudio 2.4 through COM.
/// Having only the imported DLLs is insufficient: audio startup can fault when
/// the legacy XAudio COM server is missing or points at a deleted file.
fn dx_missing() -> bool {
    let sys = windows_dir().join("SysWOW64");
    let dlls = ["d3dx9_41.dll", "d3dx10_41.dll", "xinput1_3.dll", "X3DAudio1_6.dll", "XAudio2_4.dll", "XAPOFX1_3.dll"];
    let audio = reg::string(
        windows_sys::Win32::System::Registry::HKEY_CLASSES_ROOT,
        r"WOW6432Node\CLSID\{03219E78-5BC3-44D1-B92E-F63D89CC6526}\InprocServer32",
        "",
    );
    !dlls.iter().all(|f| sys.join(f).is_file()) || !audio.is_some_and(|path| Path::new(&path).is_file())
}

/// Offers the missing runtimes and installs the ones accepted. Problems are said, not fatal: the
/// manager is installed either way.
fn runtimes() {
    let missing: Vec<&Runtime> = RUNTIMES.iter().filter(|r| (r.missing)()).collect();
    if missing.is_empty() {
        return;
    }
    let names = missing.iter().map(|r| r.title).collect::<Vec<_>>().join(", ");
    let ask = trf("The game needs {0} from Microsoft. Install it now?", &[&names]);
    if !ask_yes_no(&ask) {
        return;
    }
    let mut failed = Vec::new();
    for r in missing {
        if let Err(e) = install_runtime(r) {
            failed.push(format!("{}: {e}", r.title));
        }
    }
    if !failed.is_empty() {
        message(&trf("Not installed: {0}. The game may not start until it is.", &[&failed.join("; ")]), true);
    }
}

fn install_runtime(r: &Runtime) -> Result<(), String> {
    let resp = crate::net::get(r.url, &[], &mut |_, _| true)?;
    if resp.status != 200 {
        return Err(format!("HTTP {}", resp.status));
    }
    let dir = std::env::temp_dir().join("sccmodmanager-runtimes");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(r.file);
    std::fs::write(&path, &resp.body).map_err(|e| e.to_string())?;
    let signer = crate::zerotier::signer(&path);
    let result = match signer {
        Ok(org) if org.eq_ignore_ascii_case("Microsoft Corporation") => run_elevated(&path, r.args),
        Ok(org) => Err(trf("SIGNED BY \"{0}\", NOT {1}: NOT INSTALLED", &[&org, &"MICROSOFT CORPORATION"])),
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_file(&path);
    result
}

/// Runs `exe` with the Windows admin prompt and waits for it.
fn run_elevated(exe: &Path, args: &str) -> Result<(), String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows_sys::Win32::UI::Shell::*;
    let (file, params, verb) = (wide(&exe.display().to_string()), wide(args), wide("runas"));
    unsafe {
        let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = file.as_ptr();
        sei.lpParameters = params.as_ptr();
        sei.nShow = 1;
        if ShellExecuteExW(&mut sei) == 0 {
            let e = std::io::Error::last_os_error();
            return Err(if e.raw_os_error() == Some(1223) { tr("CANCELLED AT THE WINDOWS PROMPT").into() } else { e.to_string() });
        }
        if sei.hProcess.is_null() {
            return Ok(());
        }
        WaitForSingleObject(sei.hProcess, INFINITE);
        let mut code = 0u32;
        GetExitCodeProcess(sei.hProcess, &mut code);
        CloseHandle(sei.hProcess);
        // 3010: done, a restart finishes it.
        if code == 0 || code == 3010 { Ok(()) } else { Err(trf("SETUP FAILED ({0})", &[&code])) }
    }
}

// ---------------------------------------------------------------------------------------------
// Uninstall
// ---------------------------------------------------------------------------------------------

fn uninstall(me: &Path) -> Result<(), String> {
    let dir = install_dir().ok_or_else(|| tr("NO LOCALAPPDATA FOLDER").to_string())?;
    let exe = dir.join(EXE_NAME);
    close_running(&exe);
    let mut errors = Vec::new();
    for key in [UNINSTALL_KEY, APP_PATHS_KEY, INNO_KEY] {
        if let Err(e) = reg::delete_tree(HKEY_CURRENT_USER, key) {
            errors.push(e.to_string());
        }
    }
    for link in [start_menu_link(), desktop_link()].into_iter().flatten() {
        let _ = std::fs::remove_file(link);
    }
    if let Some(old) = old_start_menu_dir() {
        let _ = std::fs::remove_file(old.join(format!("{APP_NAME}.lnk")));
        let _ = std::fs::remove_dir(old);
    }
    notify_shell();
    // Only ever the install folder, and only while it still holds the manager.
    if exe.is_file() || dir.join("SCCModManager.exe.old").is_file() {
        if me.starts_with(&dir) || same_path(me.parent().unwrap_or(me), &dir) {
            // This exe can't delete itself: a hidden cmd removes the folder once it has exited.
            remove_after_exit(&dir);
        } else if let Err(e) = std::fs::remove_dir_all(&dir) {
            errors.push(e.to_string());
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

fn remove_after_exit(dir: &Path) {
    let d = dir.display().to_string().replace('"', "");
    // ~1 s for this process to exit, then up to 10 tries a second apart.
    let script = format!(
        "/d /c ping -n 2 127.0.0.1 >nul & for /l %i in (1,1,10) do @if exist \"{d}\" (rmdir /s /q \"{d}\" 2>nul & if exist \"{d}\" ping -n 2 127.0.0.1 >nul)"
    );
    let cmd = windows_dir().join("System32").join("cmd.exe");
    let _ = std::process::Command::new(cmd).raw_arg(script).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW).spawn();
}

// ---------------------------------------------------------------------------------------------
// Closing a running manager
// ---------------------------------------------------------------------------------------------

/// Asks every manager running from `exe` (other than this process) to close, and stops it if it
/// hasn't within 5 s.
fn close_running(exe: &Path) {
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};
    let me = unsafe { GetCurrentProcessId() };
    let pids: Vec<u32> = crate::game::pids_of(exe).into_iter().filter(|&p| p != me).collect();
    if pids.is_empty() {
        return;
    }
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> i32 {
        let pids = &*(lp as *const Vec<u32>);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pids.contains(&pid) {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        1
    }
    unsafe { EnumWindows(Some(each), &pids as *const Vec<u32> as LPARAM) };
    for pid in pids {
        unsafe {
            let h = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, pid);
            if h.is_null() {
                continue;
            }
            if WaitForSingleObject(h, 5000) != 0 {
                TerminateProcess(h, 1);
                WaitForSingleObject(h, 3000);
            }
            CloseHandle(h);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Messages (there's no window yet)
// ---------------------------------------------------------------------------------------------

fn message(text: &str, error: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK};
    let (t, c) = (wide(text), wide(APP_NAME));
    unsafe { MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION }) };
}

fn ask_yes_no(text: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONQUESTION, MB_YESNO};
    let (t, c) = (wide(text), wide(APP_NAME));
    unsafe { MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn replacing_the_manager_preserves_the_old_copy_on_failure() {
        let dir = std::env::temp_dir().join(format!("sccmm-setup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("setup.exe");
        let to = dir.join(EXE_NAME);
        std::fs::write(&src, b"new manager").unwrap();
        std::fs::write(&to, b"old manager").unwrap();
        let new = to.with_extension("exe.new");
        std::fs::write(&new, b"staging").unwrap();
        // Allow copying into the staged file, but deny renaming it into place.
        let lock = std::fs::OpenOptions::new().read(true).share_mode(3).open(&new).unwrap();
        assert!(copy_exe(&src, &to).is_err());
        assert_eq!(std::fs::read(&new).unwrap(), b"new manager", "copy succeeded before replacement failed");
        assert_eq!(std::fs::read(&to).unwrap(), b"old manager");
        assert!(!to.with_extension("exe.old").exists());
        drop(lock);
        copy_exe(&src, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"new manager");
        assert!(!new.exists() && !to.with_extension("exe.old").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
