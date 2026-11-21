//! 4 GB memory: the large-address-aware flag in Conviction_game.exe (2 GB of address space without
//! it). Windows reads it from the exe header at start, so the file itself changes: FileHeader
//! Characteristics bit 0x20 and the header checksum. Size, TimeDateStamp and SizeOfImage stay the
//! same, so the mods still recognise the exe. A game update or file check (Ubisoft Connect's
//! VERIFY FILES) undoes it: checked at start and at every PLAY. Retail 1.04 and Ubisoft Connect
//! 2015 only; the Ubisoft exe is Authenticode-signed and the patch voids that signature (Windows
//! doesn't check it for a plain exe). See notes\large-address-aware.md.

use std::fs;
use std::path::{Path, PathBuf};

use crate::game::{self, u16_at};

const FLAG: u16 = 0x20;
/// The exe as it was before the first patch.
pub const BACKUP: &str = "Conviction_game.exe.orig";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    On,
    Off,
    /// Not a build the mods know: left alone.
    Unknown,
}

/// The PE header offset of a known build's exe.
fn pe(b: &[u8]) -> Option<usize> {
    let (pe, id) = game::exe_id(b)?;
    (id.build() != game::Build::Unknown && b.len() >= pe + 0x5C).then_some(pe)
}

pub fn state_of(b: &[u8]) -> State {
    match pe(b).and_then(|pe| u16_at(b, pe + 0x16)) {
        Some(ch) if ch & FLAG != 0 => State::On,
        Some(_) => State::Off,
        None => State::Unknown,
    }
}

/// The PE checksum: 16-bit words summed with carries folded, the checksum field skipped, plus the
/// file length.
fn checksum(b: &[u8], field: usize) -> u32 {
    let mut sum: u32 = 0;
    for (i, w) in b.chunks(2).enumerate() {
        let at = i * 2;
        if at == field || at == field + 2 {
            continue;
        }
        sum += u32::from(w[0]) | u32::from(*w.get(1).unwrap_or(&0)) << 8;
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    sum = (sum & 0xFFFF) + (sum >> 16);
    sum.wrapping_add(b.len() as u32)
}

/// `b` with the flag set or cleared (None if it isn't a known build).
pub fn with_flag(b: &[u8], on: bool) -> Option<Vec<u8>> {
    let pe = pe(b)?;
    let mut out = b.to_vec();
    let ch = u16_at(b, pe + 0x16)?;
    let ch = if on { ch | FLAG } else { ch & !FLAG };
    out[pe + 0x16..pe + 0x18].copy_from_slice(&ch.to_le_bytes());
    let sum = checksum(&out, pe + 0x58);
    out[pe + 0x58..pe + 0x5C].copy_from_slice(&sum.to_le_bytes());
    Some(out)
}

fn exe(system_dir: &Path) -> PathBuf {
    system_dir.join(game::GAME_EXE)
}

/// Access denied / sharing violation: another program has the file open.
fn in_use(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32))
}

/// Writes `data` to `to` through a temp file next to it, so a failed write leaves `to` as it was.
/// A virus scan of the new file or a program reading `to` blocks the swap for a moment: retried
/// for 3 s. Runs off the UI thread.
fn replace(to: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = to.with_extension("exe.tmp");
    let mut r = fs::write(&tmp, data);
    if r.is_ok() {
        for n in 0.. {
            r = fs::rename(&tmp, to);
            match &r {
                Err(e) if in_use(e) && n < 15 => std::thread::sleep(std::time::Duration::from_millis(200)),
                _ => break,
            }
        }
    }
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r.map_err(|e| if in_use(&e) { "ANOTHER PROGRAM HAS IT OPEN".to_string() } else { e.to_string().to_uppercase() })
}

/// The game exe's flag now.
#[cfg(test)]
fn state(system_dir: &Path) -> State {
    fs::read(exe(system_dir)).map_or(State::Unknown, |b| state_of(&b))
}

/// Sets the flag to `on` if it isn't already. Turning it off puts the backup back when that is the
/// same exe unpatched. Returns the state after.
pub fn apply(system_dir: &Path, on: bool) -> Result<State, String> {
    let path = exe(system_dir);
    let b = fs::read(&path).map_err(|e| format!("CAN'T READ THE GAME EXE: {}", e.to_string().to_uppercase()))?;
    let now = state_of(&b);
    if now == State::Unknown || (now == State::On) == on {
        return Ok(now);
    }
    if game::is_running(system_dir) {
        return Err("CLOSE THE GAME TO CHANGE 4 GB MEMORY".into());
    }
    let backup = system_dir.join(BACKUP);
    let fail = |e: String| format!("CAN'T CHANGE THE GAME EXE: {e}");
    if on {
        if !backup.exists() {
            replace(&backup, &b).map_err(fail)?;
        }
        replace(&path, &with_flag(&b, true).ok_or("UNKNOWN GAME VERSION")?).map_err(fail)?;
        return Ok(State::On);
    }
    let id = |x: &[u8]| game::exe_id(x).map(|(_, id)| id);
    let orig = fs::read(&backup).ok().filter(|o| o.len() == b.len() && state_of(o) == State::Off && id(o) == id(&b));
    let data = match orig {
        Some(o) => o,
        None => with_flag(&b, false).ok_or("UNKNOWN GAME VERSION")?,
    };
    replace(&path, &data).map_err(fail)?;
    Ok(State::Off)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::u32_at;

    /// A header: MZ, e_lfanew 0x80, PE32 with the build's stamp and image size.
    fn fake_of(id: game::ExeId, ch: u16) -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        b[..2].copy_from_slice(b"MZ");
        b[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x88..0x8C].copy_from_slice(&id.stamp.to_le_bytes());
        b[0x96..0x98].copy_from_slice(&ch.to_le_bytes());
        b[0x98..0x9A].copy_from_slice(&0x10Bu16.to_le_bytes());
        b[0xD0..0xD4].copy_from_slice(&id.image_size.to_le_bytes());
        for (i, x) in b[0x200..].iter_mut().enumerate() {
            *x = (i * 7) as u8;
        }
        b
    }

    fn fake(ch: u16) -> Vec<u8> {
        fake_of(game::RETAIL, ch)
    }

    #[test]
    fn sets_and_clears_the_flag() {
        for id in [game::RETAIL, game::UBI2015] {
            let b = fake_of(id, 0x103);
            assert_eq!(state_of(&b), State::Off);
            let on = with_flag(&b, true).unwrap();
            assert_eq!(state_of(&on), State::On);
            assert_eq!(u16_at(&on, 0x96), Some(0x123));
            assert_eq!(on.len(), b.len());
            // Only the flag and the checksum change.
            let diff: Vec<usize> = (0..b.len()).filter(|&i| b[i] != on[i]).collect();
            assert!(diff.iter().all(|&i| i == 0x96 || (0xD8..0xDC).contains(&i)), "{diff:x?}");
            let off = with_flag(&on, false).unwrap();
            assert_eq!(state_of(&off), State::Off);
            assert_eq!(u16_at(&off, 0x96), Some(0x103));
        }
    }

    /// `SCC_LAA_EXE` = a copy of a real Conviction_game.exe (never the game's own): its stored
    /// checksum is what `checksum` computes, and on / off changes only the flag and the checksum.
    #[test]
    fn real_exe_copy() {
        let Some(path) = std::env::var_os("SCC_LAA_EXE") else { return };
        let b = fs::read(&path).unwrap();
        let (pe, id) = game::exe_id(&b).unwrap();
        assert_ne!(id.build(), game::Build::Unknown, "{id:x?}");
        assert_eq!(u32_at(&b, pe + 0x58), Some(checksum(&b, pe + 0x58)), "stored checksum");
        let on = with_flag(&b, true).unwrap();
        assert_eq!(state_of(&on), State::On);
        let diff: Vec<usize> = (0..b.len()).filter(|&i| b[i] != on[i]).collect();
        assert!(diff.iter().all(|&i| i == pe + 0x16 || (pe + 0x58..pe + 0x5C).contains(&i)), "{diff:x?}");
        assert_eq!(with_flag(&on, false).unwrap(), b, "off gives the original bytes back");
        // apply() on a folder holding the copy.
        let dir = std::env::temp_dir().join(format!("sccmm-laa-real-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(game::GAME_EXE), &b).unwrap();
        assert_eq!(apply(&dir, true), Ok(State::On));
        assert_eq!(fs::read(dir.join(game::GAME_EXE)).unwrap(), on);
        assert_eq!(fs::read(dir.join(BACKUP)).unwrap(), b);
        assert_eq!(game::read_exe_id(&dir), Some(id), "the mods still see the same build");
        assert_eq!(apply(&dir, false), Ok(State::Off));
        assert_eq!(fs::read(dir.join(game::GAME_EXE)).unwrap(), b);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn checksum_is_stable() {
        let on = with_flag(&fake(0x103), true).unwrap();
        // Recomputing over the result gives the stored value.
        assert_eq!(u32_at(&on, 0xD8), Some(checksum(&on, 0xD8)));
    }

    #[test]
    fn other_exes_are_left_alone() {
        let mut b = fake(0x103);
        b[0x88] ^= 1;
        assert_eq!(state_of(&b), State::Unknown);
        assert!(with_flag(&b, true).is_none());
        assert_eq!(state_of(b"MZ"), State::Unknown);
    }

    #[test]
    fn apply_backs_up_and_restores() {
        let dir = std::env::temp_dir().join(format!("sccmm-laa-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let orig = fake(0x103);
        fs::write(dir.join(game::GAME_EXE), &orig).unwrap();
        assert_eq!(apply(&dir, true), Ok(State::On));
        assert_eq!(fs::read(dir.join(BACKUP)).unwrap(), orig);
        assert_eq!(state(&dir), State::On);
        assert_eq!(apply(&dir, true), Ok(State::On));
        assert_eq!(apply(&dir, false), Ok(State::Off));
        assert_eq!(fs::read(dir.join(game::GAME_EXE)).unwrap(), orig);
        let _ = fs::remove_dir_all(&dir);
    }
}
