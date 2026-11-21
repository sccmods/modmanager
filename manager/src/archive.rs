//! Reading the archives mods ship in: `.zip` (stored or deflate) and `.tar.gz`. Only regular files
//! are returned, with `/` separators; paths that could escape the install folder are rejected.
//! Small on purpose: flate2 is already in the dependency tree, so this costs a few KB.

use std::io::Read;

/// Most an archive may unpack to; packages are a few tens of MB at most.
pub const MAX_UNPACKED: usize = 256 << 20;
/// Most reserved up front for one entry, whatever its header claims.
const MAX_RESERVE: usize = 64 << 20;

fn too_big() -> String {
    crate::i18n::trf("archive unpacks to over {0} MB", &[&(MAX_UNPACKED >> 20)])
}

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
    const DEVICES: [&str; 25] = [
        "con", "prn", "aux", "nul", "conin$", "conout$", "clock$", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1",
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
        untar(flate2::read::MultiGzDecoder::new(bytes))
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
    // The whole directory is checked (sizes, overlaps) before anything is inflated.
    let mut entries = Vec::new();
    let mut total = 0usize;
    // Local header start -> data end of each entry so far.
    let mut spans = std::collections::BTreeMap::new();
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
        // Entries sharing bytes (a zip bomb trick) are refused.
        let end = data_at + csize;
        if spans.range(..end).next_back().is_some_and(|(_, &e)| e > local) {
            return Err(crate::i18n::tr("overlapping zip entries").into());
        }
        spans.insert(local, end);
        total = total.saturating_add(usize_);
        if total > MAX_UNPACKED {
            return Err(too_big());
        }
        if !matches!(method, 0 | 8) {
            return Err(crate::i18n::trf("{0}: compression method {1} is not supported", &[&name, &method]));
        }
        entries.push((name, path, method, crc, usize_, raw));
    }
    let mut out = Vec::new();
    for (name, path, method, crc, usize_, raw) in entries {
        let data = match method {
            0 => raw.to_vec(),
            8 => {
                let mut v = Vec::with_capacity(usize_.min(MAX_RESERVE));
                // One byte past the claimed size is enough to tell it lied.
                flate2::read::DeflateDecoder::new(raw).take(usize_ as u64 + 1).read_to_end(&mut v).map_err(|e| format!("{name}: {e}"))?;
                v
            }
            _ => unreachable!(),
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

/// Reads a tar stream entry by entry, so a `.tar.gz` is never unpacked whole in memory.
pub fn untar(mut r: impl Read) -> Result<Vec<File>, String> {
    let io = |e: std::io::Error| crate::i18n::trf("bad gzip: {0}", &[&e]);
    let mut out = Vec::new();
    let mut total = 0usize;
    let mut long_name: Option<String> = None;
    loop {
        let mut h = Vec::with_capacity(512);
        (&mut r).take(512).read_to_end(&mut h).map_err(io)?;
        if h.len() < 512 || h.iter().all(|&c| c == 0) {
            break;
        }
        let size = octal(&h[124..136]);
        let kind = h[156];
        total = total.saturating_add(size);
        if total > MAX_UNPACKED {
            return Err(too_big());
        }
        let mut data = Vec::with_capacity(size.min(MAX_RESERVE));
        (&mut r).take(size as u64).read_to_end(&mut data).map_err(io)?;
        if data.len() < size {
            return Err(crate::i18n::tr("truncated tar").into());
        }
        let pad = size.div_ceil(512) * 512 - size;
        std::io::copy(&mut (&mut r).take(pad as u64), &mut std::io::sink()).map_err(io)?;
        let mut name = cstr(&h[0..100]);
        if &h[257..262] == b"ustar" {
            let prefix = cstr(&h[345..500]);
            if !prefix.is_empty() {
                name = format!("{prefix}/{name}");
            }
        }
        match kind {
            b'L' => long_name = Some(cstr(&data)),
            b'x' => {
                // PAX record "len path=...\n": only the path matters here.
                for rec in String::from_utf8_lossy(&data).lines() {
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
                out.push(File { path, data });
            }
            _ => long_name = None, // directories, links, global headers
        }
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn crc(d: &[u8]) -> u32 {
        let mut c = flate2::Crc::new();
        c.update(d);
        c.sum()
    }

    /// A zip of (name, payload as stored, method, crc, unpacked size) entries.
    pub(crate) fn zip_raw(entries: &[(&str, &[u8], u16, u32, u32)]) -> Vec<u8> {
        let (mut z, mut cd) = (Vec::new(), Vec::new());
        for &(name, payload, method, crc, size) in entries {
            let local = z.len() as u32;
            let mut common = vec![0x14, 0, 0, 0];
            common.extend_from_slice(&method.to_le_bytes());
            common.extend_from_slice(&[0; 4]);
            common.extend_from_slice(&crc.to_le_bytes());
            common.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            common.extend_from_slice(&size.to_le_bytes());
            common.extend_from_slice(&(name.len() as u16).to_le_bytes());
            common.extend_from_slice(&0u16.to_le_bytes());
            z.extend_from_slice(b"PK\x03\x04");
            z.extend_from_slice(&common);
            z.extend_from_slice(name.as_bytes());
            z.extend_from_slice(payload);
            cd.extend_from_slice(b"PK\x01\x02\x14\0");
            cd.extend_from_slice(&common);
            cd.extend_from_slice(&[0; 10]);
            cd.extend_from_slice(&local.to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let at = z.len() as u32;
        z.extend_from_slice(&cd);
        z.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        z.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        z.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        z.extend_from_slice(&(cd.len() as u32).to_le_bytes());
        z.extend_from_slice(&at.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z
    }

    /// A zip of stored files.
    pub(crate) fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let e: Vec<_> = entries.iter().map(|&(n, d)| (n, d, 0, crc(d), d.len() as u32)).collect();
        zip_raw(&e)
    }

    fn deflate(d: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        e.write_all(d).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn bombs() {
        // Sizes claimed in headers are not reserved, and their sum is capped before inflating.
        let claim = (u32::MAX >> 1) + 1;
        assert_eq!(unzip(&zip_raw(&[("x.bin", &deflate(b"hi"), 8, crc(b"hi"), claim)])).err(), Some(too_big()));
        let tiny = deflate(b"hi");
        let many: Vec<_> = (0..3).map(|_| ("x.bin", &tiny[..], 8, crc(b"hi"), 100 << 20)).collect();
        assert_eq!(unzip(&zip_raw(&many)).err(), Some(too_big()));
        // A stream that inflates past its claimed size stops one byte past it.
        let big = vec![0u8; 1 << 20];
        assert!(unzip(&zip_raw(&[("x.bin", &deflate(&big), 8, crc(&big), 10)])).err().unwrap().contains("damaged"));
        assert_eq!(unzip(&zip_raw(&[("x.bin", &deflate(&big), 8, crc(&big), 1 << 20)])).unwrap()[0].data.len(), 1 << 20);
        // Two directory entries sharing one local entry.
        let mut z = zip(&[("a.bin", b"data")]);
        let eocd = z.len() - 22;
        let cd_at = u32::from_le_bytes(z[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
        let mut cd = z[cd_at..eocd].to_vec();
        cd.extend_from_slice(&cd.clone());
        z.truncate(cd_at);
        z.extend_from_slice(&cd);
        z.extend_from_slice(b"PK\x05\x06\0\0\0\0\x02\0\x02\0");
        z.extend_from_slice(&(cd.len() as u32).to_le_bytes());
        z.extend_from_slice(&(cd_at as u32).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        assert_eq!(unzip(&z).err().as_deref(), Some("overlapping zip entries"));
        assert_eq!(unzip(&zip(&[("a.bin", b"1"), ("b.bin", b"")])).unwrap().len(), 2);
        // tar.gz: a header claiming more than the cap stops before reading it.
        let mut t = vec![0u8; 512];
        t[..5].copy_from_slice(b"a.dll");
        t[124..136].copy_from_slice(format!("{:011o}\0", MAX_UNPACKED + 1).as_bytes());
        t[156] = b'0';
        t.resize(4096, 0);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &t).unwrap();
        assert_eq!(read("x.tar.gz", &gz.finish().unwrap()).err(), Some(too_big()));
    }

    #[test]
    fn paths() {
        assert_eq!(clean_path("src/system/./d3d9.dll").as_deref(), Some("src/system/d3d9.dll"));
        assert_eq!(clean_path("a\\b.ini").as_deref(), Some("a/b.ini"));
        assert!(clean_path("../evil.dll").is_none());
        assert!(clean_path("C:/Windows/x.dll").is_none());
        assert!(clean_path("/").is_none());
        for bad in ["CON", "scripts/NUL.asi", "scripts/x.asi.", "a/ /b", "...", "a\0b", "com1.txt", "a/b?.ini", "CONIN$", "conout$.ini", "scripts/Clock$"] {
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
        let f = untar(&t[..]).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].path, "x32/a.dll");
        assert_eq!(f[0].data, b"abc");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &t).unwrap();
        let f = read("dxvk.tar.gz", &gz.finish().unwrap()).unwrap();
        assert_eq!((f[0].path.as_str(), &f[0].data[..]), ("x32/a.dll", &b"abc"[..]));
        assert_eq!(untar(&t[..514]).err().as_deref(), Some("truncated tar"));
    }
}
