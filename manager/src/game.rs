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
    Unknown,
}

/// The builds the mods know (scc::GameBuild in common\scc.h).
pub const RETAIL: ExeId = ExeId { stamp: 0x4BF6_EA5E, image_size: 0x0112_1000 };
pub const UBI2015: ExeId = ExeId { stamp: 0x55DC_9376, image_size: 0x0112_2000 };

impl ExeId {
    pub fn build(self) -> Build {
        match self {
            RETAIL => Build::Retail,
            UBI2015 => Build::Ubi2015,
            _ => Build::Unknown,
        }
    }
}

impl Build {
    pub fn label(self) -> &'static str {
        match self {
            Build::Retail => "RETAIL 1.04",
            Build::Ubi2015 => "UBISOFT CONNECT 2015",
            Build::Unknown => "UNKNOWN",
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
        return Err("GAME NOT FOUND".to_string());
    }
    Command::new(&exe).current_dir(system_dir).spawn().map(|_| ()).map_err(|e| format!("LAUNCH FAILED: {e}"))
}

/// The system folder for a folder the player picked: the game root, `src`, or `src\system` itself.
pub fn find_system(dir: &Path) -> Option<PathBuf> {
    [dir.to_path_buf(), dir.join("system"), dir.join("src").join("system")].into_iter().find(|d| exe_path(d).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(with(ExeId { stamp: RETAIL.stamp, image_size: UBI2015.image_size }), Some((0x120, Build::Unknown)));
        assert_eq!(exe_id(b"MZ"), None);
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
}
