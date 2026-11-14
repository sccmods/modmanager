//! What Conviction.Guard found during the last game run, in `scripts\.guard\`:
//! `Patches.txt` (game code each mod changed, and code two mods both changed) and `Crash.txt`
//! (which mod crashed the game). Crashes Guard can't catch (heap corruption, fast fail) are looked
//! up in Windows Error Reporting's Application log entry for the same process.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

/// Two mods changed the same game code; `second` replaced what `first` had written there.
#[derive(Clone, Debug, PartialEq)]
pub struct Clash {
    pub first: String,
    pub second: String,
}

/// Bytes a mod changed: module file name, offset, length.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub owner: String,
    pub module: String,
    pub rva: u32,
    pub len: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// In the mod's own code.
    Own,
    /// In game code the mod changed.
    Patch,
    /// The mod was running further up the crashed thread.
    Stack,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Crash {
    pub pid: u32,
    /// Module and offset, e.g. `LeadD3DRender.dll+0x1248`.
    pub fault: String,
    pub culprit: Option<(String, Why)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Process the patch ledger belongs to (0 = no ledger).
    pub pid: u32,
    pub clashes: Vec<Clash>,
    pub spans: Vec<Span>,
    /// When Patches.txt was last written (a mod updated after that may have changed).
    pub patches_at: Option<SystemTime>,
    pub crash: Option<Crash>,
    pub crash_at: Option<SystemTime>,
}

fn kv(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=').map(|v| v.trim().to_string()))
}

/// `Name+0xRVA` -> (name, rva).
fn split_loc(loc: &str) -> Option<(String, u32)> {
    let (m, off) = loc.rsplit_once("+0x")?;
    Some((m.to_string(), u32::from_str_radix(off, 16).ok()?))
}

pub fn parse_patches(text: &str) -> (u32, Vec<Clash>, Vec<Span>) {
    let pid = kv(text, "Pid").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut clashes = Vec::new();
    let mut spans = Vec::new();
    for l in text.lines() {
        if let Some(v) = l.strip_prefix("Clash=") {
            let f: Vec<&str> = v.split('|').collect();
            if f.len() >= 2 {
                let c = Clash { first: f[0].to_string(), second: f[1].to_string() };
                if !clashes.contains(&c) {
                    clashes.push(c);
                }
            }
        } else if let Some(v) = l.strip_prefix("Patch=") {
            let f: Vec<&str> = v.split('|').collect();
            if let (3, Some((module, rva)), Ok(len)) = (f.len(), split_loc(f.get(1).unwrap_or(&"")), f[f.len() - 1].parse()) {
                spans.push(Span { owner: f[0].to_string(), module, rva, len });
            }
        }
    }
    (pid, clashes, spans)
}

pub fn parse_crash(text: &str) -> Crash {
    let why = match kv(text, "Why").as_deref() {
        Some("own") => Some(Why::Own),
        Some("patch") => Some(Why::Patch),
        Some("stack") => Some(Why::Stack),
        _ => None,
    };
    let culprit = kv(text, "Mod").filter(|m| !m.is_empty()).zip(why);
    Crash { pid: kv(text, "Pid").and_then(|v| v.parse().ok()).unwrap_or(0), fault: kv(text, "Fault").unwrap_or_default(), culprit }
}

fn mtime(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

pub fn read(scripts: &Path) -> Report {
    let d = scripts.join(".guard");
    let mut r = Report::default();
    if let Ok(t) = fs::read_to_string(d.join("Patches.txt")) {
        (r.pid, r.clashes, r.spans) = parse_patches(&t);
        r.patches_at = mtime(&d.join("Patches.txt"));
    }
    if let Ok(t) = fs::read_to_string(d.join("Crash.txt")) {
        r.crash = Some(parse_crash(&t));
        r.crash_at = mtime(&d.join("Crash.txt"));
    }
    // A mod updated since that run may not clash any more.
    let fresh = |stem: &str| {
        let t = mtime(&scripts.join(format!("{stem}.asi"))).or_else(|| mtime(&scripts.join(format!("{stem}{}", crate::mods::DISABLED_EXT))));
        matches!((t, r.patches_at), (Some(t), Some(at)) if t <= at)
    };
    let clashes = std::mem::take(&mut r.clashes);
    r.clashes = clashes.into_iter().filter(|c| fresh(&c.first) && fresh(&c.second)).collect();
    r
}

impl Report {
    /// The mod that changed the bytes at module+rva.
    pub fn owner_at(&self, module: &str, rva: u32) -> Option<&str> {
        let m = module.strip_suffix(".asi").unwrap_or(module);
        self.spans
            .iter()
            .find(|s| s.module.eq_ignore_ascii_case(m) && rva.wrapping_sub(s.rva) < s.len.max(1))
            .map(|s| s.owner.as_str())
    }

    /// The crash of the ledger's process, from Crash.txt or else from Windows Error Reporting.
    pub fn last_crash(&self) -> Option<&Crash> {
        self.crash.as_ref().filter(|c| self.pid == 0 || c.pid == self.pid)
    }

    /// Culprit of a WER entry: the faulting module if it is a mod, else whoever patched the bytes.
    pub fn from_wer(&self, pid: u32, module: &str, offset: u32) -> Crash {
        let fault = format!("{module}+0x{offset:X}");
        let culprit = match module.strip_suffix(".asi").or_else(|| module.strip_suffix(".ASI")) {
            Some(stem) => Some((stem.to_string(), Why::Own)),
            None => self.owner_at(module, offset).map(|o| (o.to_string(), Why::Patch)),
        };
        Crash { pid, fault, culprit }
    }
}

/// Windows Error Reporting's entry for a crash of the game process `pid`: (faulting module, offset).
pub fn wer_fault(pid: u32) -> Option<(String, u32)> {
    use windows_sys::Win32::System::EventLog::*;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let path = wide("Application");
    let query = wide("*[System[Provider[@Name='Application Error'] and EventID=1000 and TimeCreated[timediff(@SystemTime) <= 172800000]]]");
    unsafe {
        let q = EvtQuery(0, path.as_ptr(), query.as_ptr(), EvtQueryChannelPath | EvtQueryReverseDirection);
        if q == 0 {
            return None;
        }
        let mut found = None;
        'events: for _ in 0..8 {
            let mut ev = [0isize; 16];
            let mut n = 0u32;
            if EvtNext(q, ev.len() as u32, ev.as_mut_ptr(), 0, 0, &mut n) == 0 {
                break;
            }
            for &e in &ev[..n as usize] {
                if found.is_none() {
                    let mut buf = vec![0u16; 8192];
                    let (mut used, mut props) = (0u32, 0u32);
                    let bytes = (buf.len() * 2) as u32;
                    if EvtRender(0, e, EvtRenderEventXml, bytes, buf.as_mut_ptr().cast(), &mut used, &mut props) != 0 {
                        let xml = String::from_utf16_lossy(&buf[..(used as usize / 2).min(buf.len())]);
                        found = wer_match(&xml, pid);
                    }
                }
                EvtClose(e);
            }
            if found.is_some() {
                break 'events;
            }
        }
        EvtClose(q);
        found
    }
}

/// (module, offset) from an Application Error event's XML if it is the game process `pid`.
fn wer_match(xml: &str, pid: u32) -> Option<(String, u32)> {
    let data: Vec<&str> = xml
        .split("<Data")
        .skip(1)
        .map(|d| d.split_once('>').map(|(_, r)| r.split("</Data>").next().unwrap_or("")).unwrap_or(""))
        .collect();
    // AppName, AppVersion, AppTimeStamp, ModuleName, ModuleVersion, ModuleTimeStamp, ExceptionCode,
    // FaultingOffset, ProcessId, ...
    if data.len() < 9 || !data[0].eq_ignore_ascii_case(crate::game::GAME_EXE) {
        return None;
    }
    let hex = |s: &str| u32::from_str_radix(s.trim().trim_start_matches("0x").trim_start_matches("0X"), 16).ok();
    if hex(data[8])? != pid {
        return None;
    }
    let off = u64::from_str_radix(data[7].trim().trim_start_matches("0x"), 16).ok()? as u32;
    Some((data[3].to_string(), off))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCHES: &str = "; x\r\nPid=42\r\nStarted=2026-11-13 17:00:00\r\n\
        Patch=ConvictionBloom|LeadD3DRender.dll+0x1240|5\r\n\
        Patch=ConvictionSonar|LeadD3DRender.dll+0x2000|4\r\n\
        Clash=ConvictionBloom|ConvictionSonar|LeadD3DRender.dll+0x1240|4\r\n\
        Clash=ConvictionBloom|ConvictionSonar|LeadD3DRender.dll+0x1300|4\r\n\
        Chain=ConvictionNoDebrief|ConvictionNonLethal|Conviction_game.exe+0x10|4\r\n";

    #[test]
    fn patches() {
        let (pid, clashes, spans) = parse_patches(PATCHES);
        assert_eq!(pid, 42);
        assert_eq!(clashes, vec![Clash { first: "ConvictionBloom".into(), second: "ConvictionSonar".into() }]);
        assert_eq!(spans.len(), 2);
        let r = Report { pid, clashes, spans, ..Default::default() };
        assert_eq!(r.owner_at("LeadD3DRender.dll", 0x1244), Some("ConvictionBloom"));
        assert_eq!(r.owner_at("leadd3drender.dll", 0x1245), None);
        let c = r.from_wer(42, "LeadD3DRender.dll", 0x2002);
        assert_eq!(c.culprit, Some(("ConvictionSonar".into(), Why::Patch)));
        let c = r.from_wer(42, "ConvictionTaser.asi", 0x99);
        assert_eq!(c.culprit, Some(("ConvictionTaser".into(), Why::Own)));
        assert_eq!(r.from_wer(42, "ntdll.dll", 0x1).culprit, None);
    }

    #[test]
    fn crash() {
        let c = parse_crash("; x\r\nTime=t\r\nPid=42\r\nCode=C0000005\r\nFault=Conviction_game.exe+0x1525\r\nMod=ModB\r\nWhy=stack\r\nStack=ModB\r\n");
        assert_eq!(c.pid, 42);
        assert_eq!(c.culprit, Some(("ModB".into(), Why::Stack)));
        assert_eq!(parse_crash("Pid=1\r\nMod=\r\nWhy=\r\n").culprit, None);
        let r = Report { pid: 7, crash: Some(c.clone()), ..Default::default() };
        assert!(r.last_crash().is_none()); // an older run's crash
    }

    #[test]
    fn wer() {
        let xml = "<Event><EventData><Data Name='AppName'>Conviction_game.exe</Data><Data Name='AppVersion'>1.0</Data>\
            <Data Name='AppTimeStamp'>4bab</Data><Data Name='ModuleName'>ntdll.dll</Data><Data Name='ModuleVersion'>10</Data>\
            <Data Name='ModuleTimeStamp'>1</Data><Data Name='ExceptionCode'>c0000374</Data><Data Name='FaultingOffset'>0x000e6c13</Data>\
            <Data Name='ProcessId'>0x2a</Data></EventData></Event>";
        assert_eq!(wer_match(xml, 42), Some(("ntdll.dll".into(), 0xe6c13)));
        assert_eq!(wer_match(xml, 43), None);
    }
}
