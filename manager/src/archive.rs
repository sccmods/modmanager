//! Reading the archives mods ship in: `.zip` (stored or deflate) and `.tar.gz`. Only regular files
//! are returned, with `/` separators; paths that could escape the install folder are rejected.
//! Small on purpose: flate2 is already in the dependency tree, so this costs a few KB.

use std::io::Read;

pub struct File {
    pub path: String,
    pub data: Vec<u8>,
}

fn u16le(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}
fn u32le(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Normalises an archive path, or None for anything unsafe (absolute, `..`, drive letters) or
/// that Windows would write somewhere else (device names, trailing dots / blanks, control chars).
pub fn clean_path(p: &str) -> Option<String> {
    let p = p.replace('\\', "/");
    let mut parts = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => continue,
            ".." => return None,
            s if !windows_name(s) => return None,
            s => parts.push(s),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn windows_name(s: &str) -> bool {
    const DEVICES: [&str; 22] = [
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1",
        "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    let stem = s.split('.').next().unwrap_or(s).trim_end().to_ascii_lowercase();
    !s.ends_with(['.', ' '])
        && !s.chars().any(|c| c < ' ' || matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*'))
        && !DEVICES.contains(&stem.as_str())
}

pub fn read(name: &str, bytes: &[u8]) -> Result<Vec<File>, String> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        unzip(bytes)
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let mut tar = Vec::new();
        flate2::read::MultiGzDecoder::new(bytes).read_to_end(&mut tar).map_err(|e| crate::i18n::trf("bad gzip: {0}", &[&e]))?;
        untar(&tar)
    } else {
        // A bare file (e.g. a single DLL release asset).
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        Ok(vec![File { path: clean_path(base).ok_or(crate::i18n::tr("bad file name"))?, data: bytes.to_vec() }])
    }
}

pub fn unzip(b: &[u8]) -> Result<Vec<File>, String> {
    const EOCD: &[u8] = b"PK\x05\x06";
    let start = b.len().saturating_sub(22 + 65535);
    let eocd = (start..b.len().saturating_sub(21)).rev().find(|&i| &b[i..i + 4] == EOCD).ok_or(crate::i18n::tr("not a zip file"))?;
    let count = u16le(b, eocd + 10).ok_or(crate::i18n::tr("truncated zip"))?;
    let mut at = u32le(b, eocd + 16).ok_or(crate::i18n::tr("truncated zip"))?;
    if at == 0xFFFF_FFFF {
        return Err(crate::i18n::tr("zip64 archives are not supported").into());
    }
    let mut out = Vec::new();
    for _ in 0..count {
        let bad = || crate::i18n::tr("corrupt zip directory").to_string();
        if b.get(at..at + 4) != Some(b"PK\x01\x02") {
            return Err(bad());
        }
        let flags = u16le(b, at + 8).ok_or_else(bad)?;
        let method = u16le(b, at + 10).ok_or_else(bad)?;
        let crc = u32le(b, at + 16).ok_or_else(bad)? as u32;
        let csize = u32le(b, at + 20).ok_or_else(bad)?;
        let usize_ = u32le(b, at + 24).ok_or_else(bad)?;
        let (nl, el, cl) = (u16le(b, at + 28).ok_or_else(bad)?, u16le(b, at + 30).ok_or_else(bad)?, u16le(b, at + 32).ok_or_else(bad)?);
        let local = u32le(b, at + 42).ok_or_else(bad)?;
        let raw_name = b.get(at + 46..at + 46 + nl).ok_or_else(bad)?;
        at += 46 + nl + el + cl;
        // Bit 11: UTF-8 name. Otherwise CP437, which matches ASCII for the names mods use.
        let name = String::from_utf8_lossy(raw_name).into_owned();
        if name.ends_with('/') {
            continue;
        }
        if flags & 1 != 0 {
            return Err(crate::i18n::trf("{0} is encrypted", &[&name]));
        }
        let Some(path) = clean_path(&name) else { return Err(crate::i18n::trf("unsafe path in zip: {0}", &[&name])) };
        if b.get(local..local + 4) != Some(b"PK\x03\x04") {
            return Err(bad());
        }
        let data_at = local + 30 + u16le(b, local + 26).ok_or_else(bad)? + u16le(b, local + 28).ok_or_else(bad)?;
        let raw = b.get(data_at..data_at + csize).ok_or_else(bad)?;
        let data = match method {
            0 => raw.to_vec(),
            8 => {
                let mut v = Vec::with_capacity(usize_);
                flate2::read::DeflateDecoder::new(raw).read_to_end(&mut v).map_err(|e| format!("{name}: {e}"))?;
                v
            }
            m => return Err(crate::i18n::trf("{0}: compression method {1} is not supported", &[&name, &m])),
        };
        let mut h = flate2::Crc::new();
        h.update(&data);
        if data.len() != usize_ || h.sum() != crc {
            return Err(crate::i18n::trf("{0} is damaged (checksum)", &[&name]));
        }
        out.push(File { path, data });
    }
    Ok(out)
}

fn octal(field: &[u8]) -> usize {
    field.iter().skip_while(|c| **c == b' ').take_while(|c| (b'0'..=b'7').contains(c)).fold(0, |n, c| n * 8 + (c - b'0') as usize)
}

fn cstr(field: &[u8]) -> String {
    let end = field.iter().position(|&c| c == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

pub fn untar(b: &[u8]) -> Result<Vec<File>, String> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut long_name: Option<String> = None;
    while at + 512 <= b.len() {
        let h = &b[at..at + 512];
        if h.iter().all(|&c| c == 0) {
            break;
        }
        let size = octal(&h[124..136]);
        let kind = h[156];
        let data = b.get(at + 512..at + 512 + size).ok_or(crate::i18n::tr("truncated tar"))?;
        at += 512 + size.div_ceil(512) * 512;
        let mut name = cstr(&h[0..100]);
        if &h[257..262] == b"ustar" {
            let prefix = cstr(&h[345..500]);
            if !prefix.is_empty() {
                name = format!("{prefix}/{name}");
            }
        }
        match kind {
            b'L' => long_name = Some(cstr(data)),
            b'x' => {
                // PAX record "len path=...\n": only the path matters here.
                for rec in String::from_utf8_lossy(data).lines() {
                    if let Some((_, kv)) = rec.split_once(' ') {
                        if let Some(p) = kv.strip_prefix("path=") {
                            long_name = Some(p.to_string());
                        }
                    }
                }
            }
            b'0' | 0 | b'7' => {
                let name = long_name.take().unwrap_or(name);
                let Some(path) = clean_path(&name) else { return Err(crate::i18n::trf("unsafe path in tar: {0}", &[&name])) };
                out.push(File { path, data: data.to_vec() });
            }
            _ => long_name = None, // directories, links, global headers
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(clean_path("src/system/./d3d9.dll").as_deref(), Some("src/system/d3d9.dll"));
        assert_eq!(clean_path("a\\b.ini").as_deref(), Some("a/b.ini"));
        assert!(clean_path("../evil.dll").is_none());
        assert!(clean_path("C:/Windows/x.dll").is_none());
        assert!(clean_path("/").is_none());
        for bad in ["CON", "scripts/NUL.asi", "scripts/x.asi.", "a/ /b", "...", "a\0b", "com1.txt", "a/b?.ini"] {
            assert!(clean_path(bad).is_none(), "{bad:?}");
        }
        assert_eq!(clean_path("scripts/console.ini").as_deref(), Some("scripts/console.ini"));
    }

    #[test]
    fn stored_zip() {
        // Built by hand: one stored file "a/b.txt" = "hi".
        let mut crc = flate2::Crc::new();
        crc.update(b"hi");
        let crc = crc.sum().to_le_bytes();
        let name = b"a/b.txt";
        let mut z = Vec::new();
        z.extend_from_slice(b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0");
        z.extend_from_slice(&crc);
        z.extend_from_slice(&2u32.to_le_bytes());
        z.extend_from_slice(&2u32.to_le_bytes());
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z.extend_from_slice(name);
        z.extend_from_slice(b"hi");
        let cd = z.len();
        z.extend_from_slice(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\0\0");
        z.extend_from_slice(&crc);
        z.extend_from_slice(&2u32.to_le_bytes());
        z.extend_from_slice(&2u32.to_le_bytes());
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&[0u8; 12]);
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(name);
        let cd_len = z.len() - cd;
        z.extend_from_slice(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
        z.extend_from_slice(&(cd_len as u32).to_le_bytes());
        z.extend_from_slice(&(cd as u32).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        let files = unzip(&z).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "a/b.txt");
        assert_eq!(files[0].data, b"hi");
    }

    #[test]
    fn tar_file() {
        let mut t = vec![0u8; 512];
        t[..9].copy_from_slice(b"x32/a.dll");
        t[124..135].copy_from_slice(b"00000000003");
        t[156] = b'0';
        t.extend_from_slice(b"abc");
        t.resize(1024 + 1024, 0);
        let f = untar(&t).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].path, "x32/a.dll");
        assert_eq!(f[0].data, b"abc");
    }
}
