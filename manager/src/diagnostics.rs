//! A bounded, read-only support report. Only known text-log locations are collected; settings,
//! saves and memory dumps are never included. Collection runs off the UI thread.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

mod sync;

const LOG_LIMIT: usize = 12 * 1024;
const REPORT_LIMIT: usize = 256 * 1024;
const FILE_LIMIT: usize = 128;

/// Under `scripts\.log`: one folder per earlier game session, named by its last log write.
const PREVIOUS: &str = "previous";
const KEEP_SESSIONS: usize = 3;
/// Logs that explain co-op problems: first in the report, for this session and the one before.
const KEY_LOGS: [&str; 3] = ["Conviction.Sync.log", "ConvictionLAN.log", "ConvictionDesyncFix.log"];

pub struct Snapshot {
    pub coop_code: String,
    pub status: String,
    pub running: bool,
    pub language: &'static str,
    pub mods: Vec<String>,
    /// ZeroTier and co-op network state, one line each.
    pub coop: Vec<String>,
}

pub fn collect(system: &Path, snapshot: Snapshot) -> String {
    let scrub = Redactor::new(system);
    let mut out = format!("SCC Mod Manager troubleshooting report\nManager: {} ({})\n", env!("CARGO_PKG_VERSION"), std::env::consts::ARCH);
    let mut time = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTime(&mut time) };
    let _ = writeln!(out, "Collected: {:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC", time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond);
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = crate::reg::string(crate::reg::HKEY_LOCAL_MACHINE, key, "CurrentBuildNumber").unwrap_or_else(|| "unknown".into());
    let _ = writeln!(out, "Windows build: {build}\nLanguage: {}", snapshot.language);
    match crate::game::read_exe_id(system) {
        Some(id) => { let _ = writeln!(out, "Game: {} (timestamp {:08X}, image {:08X})", id.build().label(), id.stamp, id.image_size); }
        None => out.push_str("Game: executable missing or unreadable\n"),
    }
    let _ = writeln!(out, "Game running (cached UI): {}\nCO-OP code: {}\nLast manager status: {}", snapshot.running, snapshot.coop_code, snapshot.status);
    out.push_str("\nInstalled mods (on disk; startup state recorded by the manager):\n");
    if snapshot.mods.is_empty() { out.push_str("(none detected)\n"); }
    for m in snapshot.mods { let _ = writeln!(out, "{m}"); }
    if !snapshot.coop.is_empty() {
        out.push_str("\nCo-op:\n");
        for line in snapshot.coop { let _ = writeln!(out, "{line}"); }
    }
    divergence(system, &mut out);
    // Reserve room for all six priority tails even when redaction expands the text.
    out = bounded(scrub.text(&out), 24 * 1024);
    out.push_str(&bounded(scrub.text(&sync::report(system)), 48 * 1024));
    out.push_str("\nRecent logs (tails only; personal folder paths and credential fields removed):\n");
    let logs = log_files(system);
    if logs.is_empty() { out.push_str("No log files found. Start the game to generate mod logs.\n"); }
    for (i, path) in logs.iter().enumerate() {
        let name = path.strip_prefix(system).unwrap_or(path).to_string_lossy();
        let mut body = match read_tail(path) {
            Ok(s) => scrub.text(&s),
            Err(e) => format!("[Could not read log: {:?}]\n", e.kind()),
        };
        let age = fs::metadata(path).and_then(|m| m.modified()).ok()
            .and_then(|t| t.elapsed().ok()).map_or_else(|| "age unknown".into(), |d| format!("updated {}s ago", d.as_secs()));
        // Redaction may expand short credential lines. Keep the latest complete lines.
        if body.len() > 26 * 1024 {
            let start = body.ceil_char_boundary(body.len() - 26 * 1024);
            let tail = body[start..].split_once('\n').map_or("", |(_, tail)| tail);
            body = format!("[Earlier log content omitted]\n{tail}");
        }
        let section = format!("\n--- {} ({age}) ---\n{}", scrub.text(&name), body);
        if i == FILE_LIMIT || out.len() + section.len() + 100 > REPORT_LIMIT {
            let _ = writeln!(out, "\n[Report limit reached; {} more logs omitted]", logs.len() - i);
            break;
        }
        out.push_str(&section);
        if !out.ends_with('\n') { out.push('\n'); }
    }
    out
}

fn bounded(mut text: String, limit: usize) -> String {
    if text.len() > limit {
        let marker = "\n[Section truncated]\n";
        text.truncate(text.floor_char_boundary(limit - marker.len()));
        text.push_str(marker);
    }
    text
}

// Do not follow junctions or symlinks into unrelated folders.
fn ordinary(path: &Path, directory: bool) -> bool {
    use std::os::windows::fs::MetadataExt;
    fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & 0x400 == 0 && if directory { m.is_dir() } else { m.is_file() })
}

fn log_files(system: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let scripts = system.join("scripts");
    if ordinary(&scripts, true) {
        let guard = scripts.join(".guard");
        if ordinary(&guard, true) {
            for name in ["Crash.txt", "Crash.prev.txt", "Patches.txt"] {
                let path = guard.join(name);
                if ordinary(&path, false) { files.push(path); }
            }
        }
    }
    for stem in ["version", "dinput8", "winmm", "dsound", "d3d9", "xinput1_3", "UltimateASILoader"] {
        let path = system.join(format!("{stem}.log"));
        if ordinary(&path, false) { files.push(path); }
    }
    let dir = scripts.join(".log");
    if ordinary(&scripts, true) && ordinary(&dir, true) {
        let mut current = logs_in(&dir);
        // The session before: a relaunch after a failed co-op match must not lose its logs.
        let mut previous = previous_sessions(&dir).into_iter().next().map(|d| logs_in(&d)).unwrap_or_default();
        // Co-op failures are explained by these; with every mod installed the rest can fill the report.
        let key = |p: &PathBuf| p.file_name().is_some_and(|n| KEY_LOGS.iter().any(|k| n.eq_ignore_ascii_case(k)));
        for list in [&mut current, &mut previous] { list.sort_by_key(|p| !key(p)); }
        let (key_previous, rest_previous): (Vec<_>, Vec<_>) = previous.into_iter().partition(key);
        let at = current.iter().take_while(|p| key(p)).count();
        let other = std::mem::take(&mut files);
        files.extend(current.drain(..at));
        files.extend(key_previous);
        files.extend(other);
        files.extend(current);
        files.extend(rest_previous);
    }
    files
}

/// The `*.log` files directly in `dir`, newest first.
fn logs_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut logs: Vec<_> = entries.take(512).filter_map(Result::ok).map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("log")) && ordinary(p, false)).collect();
    // A fresh failure should survive the report limit, even with many older mod logs.
    logs.sort_by_cached_key(|p| (std::cmp::Reverse(fs::metadata(p).and_then(|m| m.modified()).ok()), p.clone()));
    logs
}

/// The earlier sessions' folders under `scripts\.log\previous`, newest first (their names sort by time).
fn previous_sessions(log_dir: &Path) -> Vec<PathBuf> {
    let root = log_dir.join(PREVIOUS);
    if !ordinary(&root, true) { return Vec::new(); }
    let Ok(entries) = fs::read_dir(&root) else { return Vec::new() };
    let mut dirs: Vec<_> = entries.take(256).filter_map(Result::ok).map(|e| e.path()).filter(|p| ordinary(p, true)).collect();
    dirs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    dirs
}

/// `YYYY-MM-DD HH-MM-SS` in local time, for a session folder name.
fn stamp(t: std::time::SystemTime) -> String {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let since = t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let ticks = (since.as_secs() + 11_644_473_600) * 10_000_000 + u64::from(since.subsec_nanos() / 100);
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
    let ok = unsafe { FileTimeToSystemTime(&ft, &mut utc) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0 };
    if !ok { return format!("session-{}", since.as_secs()); }
    format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute, local.wSecond)
}

/// Before the game starts: moves the last session's mod logs (`scripts\.log\*.log`) into
/// `scripts\.log\previous\<time of its last log write>\` and keeps the newest three sessions, so
/// starting the game again doesn't overwrite the logs of a session that went wrong. Crash dumps
/// and other files stay where they are. Best effort: a log that can't move is left alone.
pub fn keep_previous_logs(system: &Path) {
    let dir = system.join("scripts").join(".log");
    if !ordinary(&system.join("scripts"), true) || !ordinary(&dir, true) { return; }
    // The manager's own frame log appends across runs; it stays.
    let logs: Vec<_> = logs_in(&dir).into_iter()
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().starts_with("sccmodmanager"))).collect();
    let Some(newest) = logs.iter().filter_map(|p| fs::metadata(p).and_then(|m| m.modified()).ok()).max() else { return };
    let root = dir.join(PREVIOUS);
    if fs::create_dir_all(&root).is_err() || !ordinary(&root, true) { return; }
    let name = stamp(newest);
    let mut target = root.join(&name);
    let mut n = 2;
    while target.exists() {
        target = root.join(format!("{name} ({n})"));
        n += 1;
    }
    if fs::create_dir(&target).is_err() { return; }
    let mut moved = 0;
    for log in &logs {
        if let Some(file) = log.file_name() {
            if fs::rename(log, target.join(file)).is_ok() { moved += 1; }
        }
    }
    if moved == 0 { let _ = fs::remove_dir(&target); }
    for old in previous_sessions(&dir).into_iter().skip(KEEP_SESSIONS) {
        let _ = fs::remove_dir_all(old);
    }
}

/// The game writes `DivergenceTracking\` (next to the exe or in its working folder) when a co-op
/// simulation check fails: a desync, as opposed to a dropped connection.
fn divergence(system: &Path, out: &mut String) {
    let roots = [Some(system.to_path_buf()), system.parent().and_then(Path::parent).map(Path::to_path_buf)];
    for root in roots.into_iter().flatten() {
        let dir = root.join("DivergenceTracking");
        if !ordinary(&dir, true) { continue; }
        let mut files = Vec::new();
        let mut stack = vec![(dir.clone(), 0)];
        while let Some((d, depth)) = stack.pop() {
            let Ok(entries) = fs::read_dir(&d) else { continue };
            for e in entries.take(256).filter_map(Result::ok) {
                let p = e.path();
                if ordinary(&p, true) && depth < 4 { stack.push((p, depth + 1)); } else if ordinary(&p, false) { files.push(p); }
            }
            if files.len() > 2000 { break; }
        }
        let mut dated: Vec<_> = files.into_iter().filter_map(|p| Some((fs::metadata(&p).and_then(|m| m.modified()).ok()?, p))).collect();
        dated.sort_by(|a, b| b.0.cmp(&a.0));
        let age = |t: std::time::SystemTime| t.elapsed().map_or_else(|_| "age unknown".into(), |d| format!("{}s ago", d.as_secs()));
        let _ = writeln!(out, "\nDivergenceTracking found (the game logs a co-op desync there): {} files", dated.len());
        for (t, p) in dated.iter().take(8) {
            let _ = writeln!(out, "{} ({})", p.strip_prefix(&root).unwrap_or(p).to_string_lossy(), age(*t));
        }
    }
}

fn read_tail(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut bom = [0; 2];
    let n = file.read(&mut bom)?;
    let utf16 = n == 2 && (bom == [0xFF, 0xFE] || bom == [0xFE, 0xFF]);
    let mut start = len.saturating_sub(LOG_LIMIT as u64);
    if utf16 { start += start % 2; }
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(len - start).read_to_end(&mut bytes)?;
    let text = if utf16 {
        let words: Vec<_> = bytes.chunks_exact(2).map(|b| if bom == [0xFF, 0xFE] { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) }).collect();
        String::from_utf16_lossy(&words)
    } else { String::from_utf8_lossy(&bytes).into_owned() };
    // Drop the partial first line, including any credential whose key was outside the tail.
    if start > 0 {
        Ok(format!("[Earlier log content omitted]\n{}", text.split_once('\n').map_or("", |(_, tail)| tail)))
    } else { Ok(text.trim_start_matches('\u{feff}').to_string()) }
}

struct Redactor(Vec<(String, &'static str)>);

impl Redactor {
    fn new(system: &Path) -> Self {
        let mut paths = vec![(system.to_string_lossy().into_owned(), "<game>")];
        if system.file_name().is_some_and(|n| n.eq_ignore_ascii_case("system")) {
            if let Some(src) = system.parent().filter(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("src"))) {
                if let Some(root) = src.parent() { paths.push((root.to_string_lossy().into_owned(), "<game-root>")); }
            }
        }
        for (name, label) in [("LOCALAPPDATA", "<local-app-data>"), ("APPDATA", "<app-data>"), ("USERPROFILE", "<user>")] {
            if let Ok(path) = std::env::var(name) { if !path.is_empty() { paths.push((path, label)); } }
        }
        let mut variants = Vec::new();
        for (path, label) in paths {
            for path in [path.replace('/', "\\"), path.replace('\\', "/")] {
                if !path.is_empty() { variants.push((path.to_ascii_lowercase(), label)); }
            }
        }
        variants.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
        Self(variants)
    }

    fn text(&self, text: &str) -> String {
        let mut out = String::new();
        for line in text.lines() {
            let lower = line.to_ascii_lowercase();
            let credential = lower.match_indices(['=', ':']).any(|(at, _)| {
                let key = &lower[..at];
                key.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|w|
                    ["token", "access_token", "refresh_token", "password", "passwd", "authorization", "apikey", "api_key", "secret", "client_secret"].contains(&w))
            }) || lower.contains("ghp_") || lower.contains("github_pat_");
            if credential { out.push_str("[Credential line removed]\n"); continue; }
            let mut line = line.to_string();
            for (path, label) in &self.0 {
                let mut from = 0;
                while let Some(at) = line[from..].to_ascii_lowercase().find(path) {
                    let at = from + at;
                    line.replace_range(at..at + path.len(), label);
                    from = at + label.len();
                }
            }
            // Clipboard text should not contain embedded NULs or terminal control sequences.
            out.extend(line.chars().filter(|c| !c.is_control() || *c == '\t'));
            out.push('\n');
        }
        out.trim_end_matches('\n').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!("sccmm-logs-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir_all(path.join("scripts/.log")).unwrap();
            fs::create_dir_all(path.join("scripts/.guard")).unwrap();
            fs::create_dir_all(path.join("scripts/.sync")).unwrap();
            Self(path)
        }
        fn put(&self, name: &str, data: impl AsRef<[u8]>) { fs::write(self.0.join(name), data).unwrap(); }
        fn report(&self) -> String {
            collect(&self.0, Snapshot { coop_code: "AB12CD34".into(), status: "Ready".into(), running: false, language: "en", mods: vec!["Conviction.Test: ON".into()], coop: vec!["ZeroTier: ready".into()] })
        }
    }
    impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn oversized_status_retains_identity_and_last_block_without_cut_lines() {
        let f = Fixture::new();
        f.put("scripts/.sync/Status.txt", format!("; comment\r\nPid=42\r\nLive=1\r\nToken={}\r\nBlocked=0\r\nLastBlock=Past event\r\n", "PRIVATE".repeat(LOG_LIMIT)));
        let report = f.report();
        for s in ["cached UI", "none verified", "PID unmatched", "Pid=42", "Live=1", "Middle of status omitted", "Blocked=0", "LastBlock=Past event"] {
            assert!(report.contains(s), "missing {s}");
        }
        assert!(!report.contains("PRIVATE"));
        f.put("scripts/.sync/Status.txt", format!("Pid=bad\nPassword=PRIVATE\nLastBlock={}\\scripts", f.0.display()));
        let report = f.report();
        assert!(report.contains("PID missing or invalid") && report.contains("LastBlock=<game>\\scripts"));
        assert!(!report.contains("PRIVATE"));
    }

    #[test]
    fn unicode_profile_port_and_unsupported_status_are_safe() {
        let f = Fixture::new();
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        f.put("scripts/Conviction.Sync.ini", wide("\u{feff}[Sync]\r\nPort=12345\r\n"));
        f.put("scripts/.sync/Status.txt", wide("\u{feff}Pid=42\r\nPassword=PRIVATE\r\n"));
        let report = f.report();
        assert!(report.contains("12345 (Conviction.Sync.ini"));
        assert!(report.contains("InvalidData") && !report.contains("PRIVATE"));
    }

    #[test]
    fn disk_port_is_scoped_validated_and_private() {
        let f = Fixture::new();
        assert!(f.report().contains("9113 (default fallback"));
        for (value, expected) in [("1023","9113 (default fallback"), ("65536","9113 (default fallback"),
            ("oops","9113 (default fallback"), ("1024","1024 (Conviction.Sync.ini"), ("65535","65535 (Conviction.Sync.ini")] {
            f.put("scripts/Conviction.Sync.ini", format!("[Other]\nPort=4567\n[sYnC]\npOrT={value}\nExtra=PRIVATE"));
            let report = f.report();
            assert!(report.contains(expected), "{value}");
            assert!(!report.contains("PRIVATE"));
        }
    }

    #[test]
    fn expanded_redaction_and_large_header_leave_room_for_both_sessions() {
        let f = Fixture::new();
        let data = "token=x\n".repeat(LOG_LIMIT / 8);
        for session in ["previous", "current"] {
            for name in KEY_LOGS { f.put(&format!("scripts/.log/{name}"), &data); }
            if session == "previous" { keep_previous_logs(&f.0); }
        }
        let report = collect(&f.0, Snapshot { coop_code: String::new(), status: "x\n".repeat(REPORT_LIMIT),
            running: false, language: "en", mods: vec![], coop: vec![] });
        assert!(report.len() <= REPORT_LIMIT && report.contains("Section truncated"));
        for name in KEY_LOGS { assert_eq!(report.matches(name).count(), 2); }
        assert!(!report.contains("token=x"));
    }

    #[test]
    fn support_report_collects_logs_without_settings_saves_or_dumps() {
        let f = Fixture::new();
        f.put("scripts/.log/Conviction.Test.log", format!("Hook installed\nPath: {}\\scripts\\test\nPassword=do-not-share\n", f.0.display()));
        f.put("version.log", "Loader started");
        f.put("scripts/.guard/Crash.txt", "Fault: C0000005");
        f.put("scripts/.guard/Crash.prev.txt", "Previous crash");
        f.put("scripts/.guard/Patches.txt", "Clash Test Other");
        for name in ["SCCModManager.ini", "Save.sav", "scripts/.guard/Crash.dmp", "scripts/.log/private.ini"] { f.put(name, "PRIVATE_CONTENT"); }
        let report = f.report();
        for text in ["AB12CD34", "Conviction.Test: ON", "Hook installed", "Loader started", "Fault: C0000005", "Previous crash", "Clash Test Other", "<game>\\scripts\\test"] { assert!(report.contains(text), "missing {text}"); }
        for text in ["PRIVATE_CONTENT", "do-not-share", &f.0.to_string_lossy()] { assert!(!report.contains(text), "leaked {text}"); }
        assert_eq!(fs::read_to_string(f.0.join("SCCModManager.ini")).unwrap(), "PRIVATE_CONTENT");
    }

    #[test]
    fn a_relaunch_keeps_the_last_sessions_logs_for_the_report() {
        let f = Fixture::new();
        let base = std::time::SystemTime::now() - std::time::Duration::from_secs(10 * 3600);
        for session in 0..5u64 {
            f.put("scripts/.log/ConvictionLAN.log", format!("session {session} lan"));
            fs::File::options().write(true).open(f.0.join("scripts/.log/ConvictionLAN.log")).unwrap()
                .set_modified(base + std::time::Duration::from_secs(session * 3600)).unwrap();
            keep_previous_logs(&f.0);
        }
        f.put("scripts/.log/ConvictionLAN.log", "current lan");
        f.put("scripts/.log/SCCModManager-frames.log", "frames");
        f.put("scripts/.log/Crash.dmp", "PRIVATE_DUMP");
        keep_previous_logs(&f.0);
        let log = f.0.join("scripts/.log");
        // The manager's own log and anything that isn't a .log stay put; three sessions are kept.
        assert!(log.join("SCCModManager-frames.log").is_file() && log.join("Crash.dmp").is_file());
        assert!(!log.join("ConvictionLAN.log").exists());
        let kept = previous_sessions(&log);
        assert_eq!(kept.len(), KEEP_SESSIONS);
        assert_eq!(fs::read_to_string(kept[0].join("ConvictionLAN.log")).unwrap(), "current lan");
        assert_eq!(fs::read_to_string(kept[2].join("ConvictionLAN.log")).unwrap(), "session 3 lan");
        // The game's next run writes a fresh log; the report carries both.
        f.put("scripts/.log/ConvictionLAN.log", "short relaunch");
        f.put("scripts/.sync/Status.txt", "; comment\r\nReady=0\r\nLastBlock=Different mods.\r\n");
        let report = f.report();
        for text in ["short relaunch", "current lan", "previous\\", "LastBlock=Different mods.", "ZeroTier: ready"] { assert!(report.contains(text), "missing {text}"); }
        for text in ["session 3 lan", "PRIVATE_DUMP", "; comment"] { assert!(!report.contains(text), "unexpected {text}"); }
        // Nothing to move: no empty session folder.
        let empty = Fixture::new();
        keep_previous_logs(&empty.0);
        assert!(previous_sessions(&empty.0.join("scripts/.log")).is_empty());
    }

    #[test]
    fn the_last_sessions_co_op_logs_survive_a_full_report() {
        let f = Fixture::new();
        f.put("scripts/.log/Conviction.Sync.log", "OLD SYNC VERDICT");
        f.put("scripts/.log/ConvictionLAN.log", "OLD LAN LOG");
        keep_previous_logs(&f.0);
        let data = format!("{}\n", "line of a busy mod log\n".repeat(1000));
        for i in 0..60 { f.put(&format!("scripts/.log/Conviction{i:02}.log"), &data); }
        f.put("scripts/.log/Conviction.Sync.log", "NEW SYNC VERDICT");
        let report = f.report();
        assert!(report.contains("Report limit reached"));
        for text in ["NEW SYNC VERDICT", "OLD SYNC VERDICT", "OLD LAN LOG"] { assert!(report.contains(text), "missing {text}"); }
        assert!(report.find("NEW SYNC VERDICT") < report.find("OLD SYNC VERDICT"));
    }

    #[test]
    fn divergence_tracking_files_are_listed_without_their_contents() {
        let f = Fixture::new();
        fs::create_dir_all(f.0.join("DivergenceTracking/Session1/Station1")).unwrap();
        f.put("DivergenceTracking/Session1/Station1/Frame42.txt", "PRIVATE_STATE");
        let report = f.report();
        assert!(report.contains("DivergenceTracking found") && report.contains("Frame42.txt"));
        assert!(!report.contains("PRIVATE_STATE"));
    }

    #[test]
    fn missing_or_locked_logs_still_produce_a_report() {
        use std::os::windows::fs::OpenOptionsExt;
        let f = Fixture::new();
        assert!(f.report().contains("No log files found"));
        f.put("version.log", "Locked");
        let _lock = fs::OpenOptions::new().read(true).share_mode(0).open(f.0.join("version.log")).unwrap();
        assert!(f.report().contains("Could not read log"));
    }

    #[test]
    fn long_logs_are_bounded_and_keep_the_latest_lines() {
        let f = Fixture::new();
        let data = format!("{}\nLATEST FAILURE\n", "old line\n".repeat(8000));
        for i in 0..80 { f.put(&format!("scripts/.log/{i:02}.log"), &data); }
        let report = f.report();
        assert!(report.contains("LATEST FAILURE"));
        assert!(report.contains("Earlier log content omitted"));
        assert!(report.contains("Report limit reached"));
        assert!(report.len() <= REPORT_LIMIT);
    }

    #[test]
    fn unicode_and_credential_redaction_survive_log_decoding() {
        let f = Fixture::new();
        let data: Vec<_> = "\u{feff}Loaded 日本語\nAuthorization: Bearer private\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        f.put("version.log", data);
        let report = f.report();
        assert!(report.contains("Loaded 日本語"));
        assert!(!report.contains("Bearer private"));
        let scrub = Redactor(vec![("c:\\users\\téšt".into(), "<user>")]);
        assert_eq!(scrub.text("C:\\Users\\téšt\\data\n[12:34] Token=secret\nghp_abcdef\0"), "<user>\\data\n[Credential line removed]\n[Credential line removed]");
    }
}
