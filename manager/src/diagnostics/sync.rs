//! Read-only snapshots for Copy Logs. The probes are independent and can race game exit.
use super::{ordinary, LOG_LIMIT};
use std::fmt::Write;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::time::SystemTime;
use windows_sys::Win32::{
    Foundation::{
        GetLastError, ERROR_BAD_LENGTH, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_FILES,
        INVALID_HANDLE_VALUE,
    },
    NetworkManagement::IpHelper::{GetExtendedUdpTable, UDP_TABLE_OWNER_PID},
    Networking::WinSock::AF_INET,
    System::{
        Diagnostics::ToolHelp::*,
        Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

pub(super) fn report(system: &Path) -> String {
    let pids = crate::game::running_pids(system);
    let mut out =
        String::from("\nCo-op sync diagnostics (snapshot)\nManaged game PIDs (full path): ");
    if pids.is_empty() {
        out.push_str("none verified\n");
    } else {
        let _ = writeln!(out, "{pids:?}");
    }
    let scripts = system.join("scripts");
    out.push_str("Status.txt (historical; LastBlock may be from an earlier event): ");
    match status(&scripts) {
        Ok((fields, modified, ticks)) => {
            let age = age(modified, SystemTime::now());
            let verdict = correlate(&fields, &pids, ticks, created);
            let _ = writeln!(out, "{age}; {verdict}\n{fields}");
        }
        Err(e) => {
            let _ = writeln!(out, "missing or unavailable ({:?})", e.kind());
        }
    }
    let (port, source) = port(&scripts);
    let _ = writeln!(out, "IPv4 UDP {port} ({source}; runtime setting unknown)");
    owners(&mut out, &pids, udp(port));
    for pid in pids {
        modules(&mut out, pid, loaded(system, pid));
    }
    out
}

fn status(scripts: &Path) -> io::Result<(String, Option<SystemTime>, u64)> {
    let dir = scripts.join(".sync");
    let path = dir.join("Status.txt");
    if !ordinary(scripts, true) || !ordinary(&dir, true) || !ordinary(&path, false) {
        return Err(io::ErrorKind::NotFound.into());
    }
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    let mut bytes = vec![0; meta.len().min(LOG_LIMIT as u64) as usize];
    if meta.len() > LOG_LIMIT as u64 {
        // Pid is first and LastBlock last. Discard both cut lines, including any orphaned secret.
        let (head, tail) = bytes.split_at_mut(LOG_LIMIT / 2);
        file.read_exact(head)?;
        file.seek(SeekFrom::Start(meta.len() - tail.len() as u64))?;
        file.read_exact(tail)?;
        let mut joined = head[..head.iter().rposition(|&b| b == b'\n').unwrap_or(0)].to_vec();
        joined.extend_from_slice(b"\n[Middle of status omitted]\n");
        if let Some(i) = tail.iter().position(|&b| b == b'\n') {
            joined.extend_from_slice(&tail[i + 1..]);
        }
        bytes = joined;
    } else {
        file.read_exact(&mut bytes)?;
    }
    // Sync writes narrow text. Never strip embedded controls after credential matching:
    // e.g. UTF-16 bytes would hide a password key until the clipboard is sanitized.
    let text = String::from_utf8_lossy(&bytes);
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let fields = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with(';'))
        .collect::<Vec<_>>()
        .join("\n");
    Ok((fields, meta.modified().ok(), meta.last_write_time()))
}

fn age(modified: Option<SystemTime>, now: SystemTime) -> String {
    modified
        .and_then(|t| now.duration_since(t).ok())
        .map_or_else(
            || "age unknown".into(),
            |d| format!("updated {}s ago", d.as_secs()),
        )
}

fn correlate(
    fields: &str,
    pids: &[u32],
    written: u64,
    start: impl FnOnce(u32) -> Option<u64>,
) -> &'static str {
    let mut ids = fields.lines().filter_map(|l| l.strip_prefix("Pid="));
    let Some(pid) = ids
        .next()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|&p| p != 0 && ids.next().is_none())
    else {
        return "PID missing or invalid";
    };
    if !pids.contains(&pid) {
        return "PID unmatched among verified games";
    }
    match start(pid) {
        Some(t) if t != 0 && written != 0 => {
            if written < t {
                "PID matches but status predates process (possible PID reuse)"
            } else {
                "PID and write time consistent with managed process"
            }
        }
        _ => "PID matches; timing unverifiable",
    }
}

// Both timestamps are FILETIME ticks, retaining subsecond precision for fast restarts.
fn created(pid: u32) -> Option<u64> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(handle);
        let (mut start, mut exit, mut kernel, mut user) = std::mem::zeroed();
        (GetProcessTimes(
            process.as_raw_handle(),
            &mut start,
            &mut exit,
            &mut kernel,
            &mut user,
        ) != 0)
            .then(|| (u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime))
    }
}

fn port(scripts: &Path) -> (u16, &'static str) {
    let fallback = (
        9113,
        "default fallback; missing, invalid or unreadable [Sync] Port",
    );
    let path = scripts.join("Conviction.Sync.ini");
    if !ordinary(scripts, true) || !ordinary(&path, false) {
        return fallback;
    }
    if !path.is_absolute() || !path.metadata().is_ok_and(|m| m.len() <= 256 * 1024) {
        return fallback;
    }
    // Use the same Windows profile parser as Sync, including Unicode INIs.
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::{w, Win32::System::WindowsProgramming::GetPrivateProfileIntW};
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    match unsafe { GetPrivateProfileIntW(w!("Sync"), w!("Port"), 0, path.as_ptr()) } {
        p @ 1024..=65535 => (p as u16, "Conviction.Sync.ini [Sync] Port on disk"),
        _ => fallback,
    }
}

fn udp(port: u16) -> Result<Vec<u32>, u32> {
    // DWORD-aligned count followed by MIB_UDPROW_OWNER_PID rows (address, port, PID).
    let mut words = vec![0u32; 1024];
    for _ in 0..4 {
        let mut bytes = (words.len() * 4) as u32;
        let code = unsafe {
            GetExtendedUdpTable(
                words.as_mut_ptr().cast(),
                &mut bytes,
                0,
                AF_INET.into(),
                UDP_TABLE_OWNER_PID,
                0,
            )
        };
        match code {
            0 => return decode(&words, bytes as usize, port),
            ERROR_INSUFFICIENT_BUFFER if bytes <= 16 * 1024 * 1024 => {
                words.resize((bytes as usize).div_ceil(4), 0)
            }
            _ => return Err(code),
        }
    }
    Err(ERROR_INSUFFICIENT_BUFFER)
}

fn decode(words: &[u32], bytes: usize, port: u16) -> Result<Vec<u32>, u32> {
    use windows_sys::Win32::Foundation::ERROR_INVALID_DATA;
    let (&count, rows) = words
        .get(..bytes / 4)
        .and_then(|w| w.split_first())
        .ok_or(ERROR_INVALID_DATA)?;
    if count as usize > rows.len() / 3 {
        return Err(ERROR_INVALID_DATA);
    }
    let mut ids: Vec<_> = rows
        .chunks_exact(3)
        .take(count as usize)
        .filter(|r| u16::from_be(r[1] as u16) == port)
        .map(|r| r[2])
        .collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

fn owners(out: &mut String, games: &[u32], result: Result<Vec<u32>, u32>) {
    match result {
        Err(e) => {
            let _ = writeln!(out, "UDP owners unavailable (Windows error {e})");
        }
        Ok(ids) if ids.is_empty() => out.push_str("UDP owners: none observed\n"),
        Ok(ids) => {
            for id in ids {
                let kind = if games.contains(&id) {
                    "managed game"
                } else {
                    "no verified game match"
                };
                let _ = writeln!(out, "UDP owner PID {id} ({kind})");
            }
        }
    }
}

#[derive(Default)]
struct Modules {
    names: Vec<String>,
    error: Option<u32>,
}

fn candidate(system: &Path, path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    let lower = name.to_ascii_lowercase();
    if !lower.ends_with(".asi")
        && !(lower.ends_with(".dll") && lower.starts_with("conviction.sync"))
    {
        return None;
    }
    let root = path
        .ancestors()
        .find(|p| p.as_os_str().eq_ignore_ascii_case(system.as_os_str()));
    Some(match root.and_then(|root| path.strip_prefix(root).ok()) {
        Some(rel)
            if rel
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))) =>
        {
            format!("<game>\\{}", rel.display())
        }
        _ => format!("<external>\\{name}"),
    })
}

fn loaded(system: &Path, pid: u32) -> Modules {
    let mut result = Modules::default();
    unsafe {
        for _ in 0..4 {
            let raw = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
            if raw == INVALID_HANDLE_VALUE {
                let code = GetLastError();
                result.error = Some(code);
                if code == ERROR_BAD_LENGTH {
                    continue;
                }
                break;
            }
            let snapshot = OwnedHandle::from_raw_handle(raw);
            let mut entry: MODULEENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of_val(&entry) as u32;
            let mut ok = Module32FirstW(snapshot.as_raw_handle(), &mut entry);
            if ok == 0 {
                result.error = Some(GetLastError());
                break;
            }
            while ok != 0 {
                let buf = &entry.szExePath;
                let len = buf.iter().position(|&w| w == 0).unwrap_or(buf.len());
                if let Some(name) =
                    candidate(system, Path::new(&String::from_utf16_lossy(&buf[..len])))
                {
                    result.names.push(name);
                }
                ok = Module32NextW(snapshot.as_raw_handle(), &mut entry);
            }
            let code = GetLastError();
            result.error = (code != ERROR_NO_MORE_FILES).then_some(code);
            break;
        }
    }
    result
}

fn modules(out: &mut String, pid: u32, list: Modules) {
    let _ = writeln!(out, "Loaded ASI/Sync candidates for PID {pid}:");
    if let Some(e) = list.error {
        let state = if list.names.is_empty() {
            "unavailable or incomplete"
        } else {
            "partial"
        };
        let _ = writeln!(out, "{state} (Windows error {e})");
    } else if list.names.is_empty() {
        out.push_str("none observed\n");
    }
    let mut seen = std::collections::HashSet::new();
    for name in list.names {
        let base = name
            .rsplit('\\')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let hint = if seen.insert(base) {
            ""
        } else {
            " (duplicate basename)"
        };
        let _ = writeln!(out, "  {name}{hint}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn age_and_identity_are_independent() {
        let t = SystemTime::UNIX_EPOCH;
        let later = t + std::time::Duration::from_secs(99999);
        assert_eq!(age(Some(t), later), "updated 99999s ago");
        assert_eq!(age(Some(later), t), "age unknown");
        assert_eq!(age(None, t), "age unknown");
        for bad in ["", "Pid=0", "Pid=x", "Pid=4\nPid=5"] {
            assert!(correlate(bad, &[4], 100, |_| unreachable!()).contains("invalid"));
        }
        assert!(correlate("Pid=5", &[4], 100, |_| unreachable!()).contains("unmatched"));
        for (written, start, label) in [
            (100, Some(100), "consistent"),
            (99, Some(100), "predates"),
            (0, Some(1), "unverifiable"),
            (100, None, "unverifiable"),
        ] {
            assert!(correlate("Pid=4", &[9, 4], written, |pid| {
                assert_eq!(pid, 4);
                start
            })
            .contains(label));
        }
    }

    #[test]
    fn udp_only_matching_owners_and_valid_rows() {
        let p = 9113u16;
        let network = u32::from(p.to_be());
        let table = [
            4,
            123456,
            network,
            42,
            0,
            network,
            42,
            0,
            p.into(),
            44,
            0,
            network,
            5,
        ];
        let bytes = std::mem::size_of_val(&table);
        assert_eq!(decode(&table, bytes, p), Ok(vec![5, 42]));
        for len in [0, bytes - 1, bytes + 4] {
            assert!(decode(&table, len, p).is_err());
        }
        assert!(decode(&[u32::MAX], 4, p).is_err());
        let mut out = String::new();
        owners(&mut out, &[42], decode(&table, bytes, p));
        assert!(out.contains("42 (managed game)") && out.contains("5 (no verified game match)"));
        assert!(!out.contains("123456") && !out.contains("44"));
        out.clear();
        owners(&mut out, &[], Err(5));
        assert!(out.contains("unavailable") && !out.contains("none observed"));
        out.clear();
        owners(&mut out, &[], Ok(vec![]));
        assert!(out.contains("none observed"));
    }

    #[test]
    fn module_paths_and_incomplete_snapshots() {
        let system = Path::new(r"C:\Game");
        let names = [
            r"C:\GAME\scripts\Conviction.Sync.asi",
            r"C:\GameOther\Private\CONVICTION.SYNC.ASI",
            r"C:\Game\Conviction.Sync.dll",
            r"C:\Game\other.dll",
        ]
        .into_iter()
        .filter_map(|p| candidate(system, Path::new(p)))
        .collect();
        let mut out = String::new();
        modules(
            &mut out,
            42,
            Modules {
                names,
                error: Some(299),
            },
        );
        for s in [
            r"<game>\scripts\Conviction.Sync.asi",
            r"<external>\CONVICTION.SYNC.ASI",
            "duplicate basename",
            "partial",
            "299",
            "Conviction.Sync.dll",
        ] {
            assert!(out.contains(s));
        }
        for s in ["Private", "other.dll", "none observed"] {
            assert!(!out.contains(s));
        }
        out.clear();
        modules(
            &mut out,
            42,
            Modules {
                names: vec![],
                error: Some(5),
            },
        );
        assert!(out.contains("unavailable") && !out.contains("none observed"));
        out.clear();
        modules(&mut out, 42, Modules::default());
        assert!(out.contains("none observed"));
    }
}
