//! A bounded, read-only support report. Only known text-log locations are collected; settings,
//! saves and memory dumps are never included. Collection runs off the UI thread.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const LOG_LIMIT: usize = 12 * 1024;
const REPORT_LIMIT: usize = 256 * 1024;
const FILE_LIMIT: usize = 64;

pub struct Snapshot {
    pub coop_code: String,
    pub status: String,
    pub running: bool,
    pub language: &'static str,
    pub mods: Vec<String>,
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
    let _ = writeln!(out, "Game running: {}\nCO-OP code: {}\nLast manager status: {}", snapshot.running, snapshot.coop_code, snapshot.status);
    out.push_str("\nInstalled mods (on disk; startup state recorded by the manager):\n");
    if snapshot.mods.is_empty() { out.push_str("(none detected)\n"); }
    for m in snapshot.mods { let _ = writeln!(out, "{m}"); }
    out = scrub.text(&out);
    out.push_str("\nRecent logs (tails only; personal folder paths and credential fields removed):\n");
    let logs = log_files(system);
    if logs.is_empty() { out.push_str("No log files found. Start the game to generate mod logs.\n"); }
    for (i, path) in logs.iter().enumerate() {
        let name = path.strip_prefix(system).unwrap_or(path).to_string_lossy();
        let body = match read_tail(path) {
            Ok(s) => scrub.text(&s),
            Err(e) => format!("[Could not read log: {:?}]\n", e.kind()),
        };
        let age = fs::metadata(path).and_then(|m| m.modified()).ok()
            .and_then(|t| t.elapsed().ok()).map_or_else(|| "age unknown".into(), |d| format!("updated {}s ago", d.as_secs()));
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
        if let Ok(entries) = fs::read_dir(dir) {
            let mut logs: Vec<_> = entries.take(512).filter_map(Result::ok).map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("log")) && ordinary(p, false)).collect();
            // A fresh failure should survive the report limit, even with many older mod logs.
            logs.sort_by_cached_key(|p| (std::cmp::Reverse(fs::metadata(p).and_then(|m| m.modified()).ok()), p.clone()));
            files.extend(logs);
        }
    }
    files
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
            Self(path)
        }
        fn put(&self, name: &str, data: impl AsRef<[u8]>) { fs::write(self.0.join(name), data).unwrap(); }
        fn report(&self) -> String {
            collect(&self.0, Snapshot { coop_code: "AB12CD34".into(), status: "Ready".into(), running: false, language: "en", mods: vec!["Conviction.Test: ON".into()] })
        }
    }
    impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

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
