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
    let want = exe_path(system_dir);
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
            if name.eq_ignore_ascii_case(GAME_EXE) && image_path(pe.th32ProcessID).is_some_and(|p| same_file(&p, &want)) {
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

/// Starts the game from its system folder (the exe needs that as working directory). No shell is
/// involved and no arguments are passed.
pub fn launch(system_dir: &Path) -> Result<(), String> {
    let exe = exe_path(system_dir);
    if !std::fs::metadata(&exe).is_ok_and(|m| m.is_file()) {
        return Err(crate::i18n::tr("GAME NOT FOUND").to_string());
    }
    Command::new(&exe).current_dir(system_dir).spawn().map(|_| ()).map_err(|e| crate::i18n::trf("LAUNCH FAILED: {0}", &[&e]))
}

/// The system folder for a folder the player picked: the game root, `src`, or `src\system` itself.
pub fn find_system(dir: &Path) -> Option<PathBuf> {
    [dir.to_path_buf(), dir.join("system"), dir.join("src").join("system")].into_iter().find(|d| exe_path(d).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
