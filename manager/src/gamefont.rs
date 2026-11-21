//! The game's own menu font, read from the player's install: `loc-*.umd` carries a Scaleform movie
//! (DynamicFonts) with the DefineFont3 outlines of Zekton Rg / Bd. They are turned into TrueType
//! fonts in memory for the UI; nothing is written to disk and no font file ships with the manager.

use std::io::Read;
use std::path::Path;

/// TrueType files (regular, bold) for family "Zekton", or None if no archive has them.
pub fn load(system: &Path) -> Option<Vec<Vec<u8>>> {
    let mut names = vec!["loc-int.umd".to_string()];
    if let Ok(rd) = std::fs::read_dir(system) {
        let mut more: Vec<String> = rd
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| {
                let l = n.to_ascii_lowercase();
                l.starts_with("loc-") && l.ends_with(".umd") && l != "loc-int.umd"
            })
            .collect();
        more.sort();
        names.extend(more);
    }
    names.push("dynamicxbox.umd".into());
    for n in names {
        let Ok(raw) = std::fs::read(system.join(&n)) else { continue };
        let Some(data) = unpack(&raw) else { continue };
        let fonts = find_fonts(&data);
        if fonts.is_empty() {
            continue;
        }
        let out: Vec<Vec<u8>> = fonts.iter().filter_map(|(name, tag)| Font3::parse(tag).map(|f| f.to_ttf(name.ends_with("Bd")))).collect();
        if !out.is_empty() {
            return Some(out);
        }
    }
    None
}

// ---- EPCK archive: 128 KB pages, page table possibly zlib, pages stored or XMem LZX -------------

struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.p)?;
        self.p += 1;
        Some(v)
    }
    fn u16(&mut self) -> Option<u16> {
        let v = u16::from_le_bytes(self.b.get(self.p..self.p + 2)?.try_into().ok()?);
        self.p += 2;
        Some(v)
    }
    fn u32(&mut self) -> Option<u32> {
        let v = u32::from_le_bytes(self.b.get(self.p..self.p + 4)?.try_into().ok()?);
        self.p += 4;
        Some(v)
    }
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let v = self.b.get(self.p..self.p.checked_add(n)?)?;
        self.p += n;
        Some(v)
    }
    /// Unreal compact index.
    fn cidx(&mut self) -> Option<i64> {
        let b0 = self.u8()?;
        let mut v = (b0 & 0x3F) as i64;
        if b0 & 0x40 != 0 {
            let mut sh = 6;
            loop {
                let b = self.u8()?;
                v |= ((b & 0x7F) as i64) << sh;
                sh += 7;
                if b & 0x80 == 0 || sh > 34 {
                    break;
                }
            }
        }
        Some(if b0 & 0x80 != 0 { -v } else { v })
    }
}

fn unpack(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.get(..4)? != b"EPCK" {
        return None;
    }
    let mut r = Rd { b: raw, p: 4 };
    let (block, size, dir) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
    let flags = r.u8()?;
    let start = r.p;
    let table: Vec<u8>;
    let mut off;
    let mut t = if flags & 0x80 != 0 {
        let (skip, ts, cs) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
        let src = r.bytes(if cs != 0 { cs } else { ts })?;
        table = if cs != 0 {
            let mut v = Vec::with_capacity(ts);
            flate2::read::ZlibDecoder::new(src).read_to_end(&mut v).ok()?;
            v
        } else {
            src.to_vec()
        };
        off = start + skip + 12;
        Rd { b: &table, p: 0 }
    } else {
        off = start;
        Rd { b: raw, p: dir.checked_sub(4)? }
    };
    if block == 0 || block > 1 << 20 || size > 1 << 30 {
        return None;
    }
    let n = t.cidx()?;
    if n < 0 || n as usize > size / block + 1 {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    for i in 0..n as usize {
        let mut stored = t.cidx()? as usize;
        let pf = t.u8()?;
        if flags & 0x30 != 0 {
            t.u32()?;
            t.u32()?;
        }
        let expect = block.min(size.checked_sub(i * block)?);
        if stored == 0 {
            stored = expect;
        }
        let src = raw.get(off..off.checked_add(stored)?)?;
        match pf & 3 {
            0 => out.extend_from_slice(src.get(..expect)?),
            2 => xmem_page(src, expect, &mut out)?,
            _ => return None,
        }
        off += stored;
    }
    Some(out)
}

/// One page: frames `FF <u16 BE out> <u16 BE in>` or `<u16 BE in>` (32 KB out); LZX state carries
/// across the frames of a page and starts fresh on each page.
fn xmem_page(src: &[u8], expect: usize, out: &mut Vec<u8>) -> Option<()> {
    let mut lz = lzxd::Lzxd::new(lzxd::WindowSize::KB128);
    let (mut p, mut done) = (0usize, 0usize);
    while done < expect && p < src.len() {
        let (olen, ilen);
        if src[p] == 0xFF {
            let h = src.get(p + 1..p + 5)?;
            olen = u16::from_be_bytes([h[0], h[1]]) as usize;
            ilen = u16::from_be_bytes([h[2], h[3]]) as usize;
            p += 5;
        } else {
            let h = src.get(p..p + 2)?;
            olen = 32768;
            ilen = u16::from_be_bytes([h[0], h[1]]) as usize;
            p += 2;
        }
        if olen == 0 || olen > expect - done {
            return None;
        }
        let chunk = src.get(p..p + ilen)?;
        out.extend_from_slice(lz.decompress_next(chunk, olen).ok()?);
        p += ilen;
        done += olen;
    }
    (done == expect).then_some(())
}

// ---- SWF / GFX movies ---------------------------------------------------------------------------

/// DefineFont3 tag bodies named "Zekton ..." in any GFX/FWS movie inside `data`.
fn find_fonts(data: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    for sig in [b"GFX", b"FWS"] {
        let mut from = 0;
        while let Some(i) = find(&data[from..], sig).map(|i| i + from) {
            from = i + 1;
            let Some(h) = data.get(i..i + 8) else { break };
            let len = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize;
            if !(6..=12).contains(&h[3]) || !(32..=64 << 20).contains(&len) {
                continue;
            }
            let Some(movie) = data.get(i..i + len) else { continue };
            for (code, body) in swf_tags(movie) {
                if code == 75 {
                    if let Some(name) = font3_name(body) {
                        if name.starts_with("Zekton") && !found.iter().any(|(n, _)| n == &name) {
                            found.push((name, body.to_vec()));
                        }
                    }
                }
            }
            if found.len() >= 2 {
                return found;
            }
        }
    }
    found
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

fn swf_tags(movie: &[u8]) -> Vec<(u16, &[u8])> {
    let mut tags = Vec::new();
    let Some(&b0) = movie.get(8) else { return tags };
    let nbits = (b0 >> 3) as usize;
    let mut p = 8 + (5 + nbits * 4 + 7) / 8 + 4;
    while p + 2 <= movie.len() {
        let h = u16::from_le_bytes([movie[p], movie[p + 1]]);
        p += 2;
        let (code, mut len) = (h >> 6, (h & 63) as usize);
        if len == 63 {
            let Some(l) = movie.get(p..p + 4) else { break };
            len = u32::from_le_bytes(l.try_into().unwrap()) as usize;
            p += 4;
        }
        let Some(body) = movie.get(p..p.saturating_add(len)) else { break };
        tags.push((code, body));
        p += len;
        if code == 0 {
            break;
        }
    }
    tags
}

fn font3_name(t: &[u8]) -> Option<String> {
    let n = *t.get(4)? as usize;
    let s = t.get(5..5 + n)?;
    Some(String::from_utf8_lossy(s.split(|&c| c == 0).next()?).into_owned())
}

struct Bits<'a> {
    b: &'a [u8],
    p: usize, // bit position
}

impl Bits<'_> {
    fn ub(&mut self, n: u32) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = *self.b.get(self.p >> 3)?;
            v = (v << 1) | ((byte >> (7 - (self.p & 7))) & 1) as u32;
            self.p += 1;
        }
        Some(v)
    }
    fn sb(&mut self, n: u32) -> Option<i32> {
        let v = self.ub(n)?;
        Some(if n > 0 && v & (1 << (n - 1)) != 0 { (v as i64 - (1i64 << n)) as i32 } else { v as i32 })
    }
}

/// One contour: (x, y, on-curve) in font units, y up.
type Contour = Vec<(i16, i16, bool)>;

struct Glyph {
    code: u16,
    advance: i16,
    contours: Vec<Contour>,
}

struct Font3 {
    ascent: i16,
    descent: i16,
    leading: i16,
    glyphs: Vec<Glyph>,
    kerning: Vec<(u16, u16, i16)>,
}

/// DefineFont3 coordinates are twips on a 1024 em; the TrueType font uses a 1024 em.
fn unit(v: i32) -> i16 {
    ((v as f32) / 20.0).round().clamp(-32768.0, 32767.0) as i16
}

impl Font3 {
    fn parse(t: &[u8]) -> Option<Font3> {
        let mut r = Rd { b: t, p: 2 };
        let flags = r.u8()?;
        r.u8()?;
        let nl = r.u8()? as usize;
        r.bytes(nl)?;
        let n = r.u16()? as usize;
        let (wide_off, wide_code, layout) = (flags & 0x08 != 0, flags & 0x04 != 0, flags & 0x80 != 0);
        let base = r.p;
        let mut offs = Vec::with_capacity(n + 1);
        for _ in 0..=n {
            offs.push(base + if wide_off { r.u32()? as usize } else { r.u16()? as usize });
        }
        // offs[n] is the code table offset
        let mut glyphs = Vec::with_capacity(n);
        for i in 0..n {
            let shape = t.get(offs[i]..offs[i + 1])?;
            glyphs.push(Glyph { code: 0, advance: 0, contours: shape_contours(shape).unwrap_or_default() });
        }
        let mut r = Rd { b: t, p: offs[n] };
        for g in &mut glyphs {
            g.code = if wide_code { r.u16()? } else { r.u8()? as u16 };
        }
        let (mut ascent, mut descent, mut leading, mut kerning) = (800, 200, 0, Vec::new());
        if layout {
            ascent = unit(r.u16()? as i32);
            descent = unit(r.u16()? as i32);
            leading = unit(r.u16()? as i16 as i32);
            for g in &mut glyphs {
                g.advance = unit(r.u16()? as i16 as i32);
            }
            for _ in 0..n {
                // RECT: 5-bit size, then 4 signed fields, byte aligned
                let nb = (*t.get(r.p)? >> 3) as usize;
                r.p += (5 + nb * 4 + 7) / 8;
            }
            let k = r.u16()? as usize;
            for _ in 0..k {
                let (a, b) = if wide_code { (r.u16()?, r.u16()?) } else { (r.u8()? as u16, r.u8()? as u16) };
                kerning.push((a, b, unit(r.u16()? as i16 as i32)));
            }
        }
        Some(Font3 { ascent, descent, leading, glyphs, kerning })
    }

    fn to_ttf(&self, bold: bool) -> Vec<u8> {
        build_ttf(self, bold)
    }
}

/// Glyph SHAPE: fill/line bit counts, then shape records. Moves are absolute; edges relative.
fn shape_contours(s: &[u8]) -> Option<Vec<Contour>> {
    let fill_bits = (*s.first()? >> 4) as u32;
    let line_bits = (s[0] & 15) as u32;
    let mut b = Bits { b: s, p: 8 };
    let (mut x, mut y) = (0i32, 0i32);
    let mut out: Vec<Contour> = Vec::new();
    let mut cur: Contour = Vec::new();
    let pt = |x: i32, y: i32, on: bool| (unit(x), unit(y.saturating_neg()), on);
    loop {
        if b.ub(1)? == 0 {
            let f = b.ub(5)?;
            if f == 0 {
                break;
            }
            if f & 1 != 0 {
                let nb = b.ub(5)?;
                x = b.sb(nb)?;
                y = b.sb(nb)?;
                close(&mut cur, &mut out);
                cur.push(pt(x, y, true));
            }
            if f & 2 != 0 {
                b.ub(fill_bits)?;
            }
            if f & 4 != 0 {
                b.ub(fill_bits)?;
            }
            if f & 8 != 0 {
                b.ub(line_bits)?;
            }
            if f & 16 != 0 {
                return None; // new styles: not used in font glyphs
            }
        } else {
            if cur.is_empty() {
                cur.push(pt(x, y, true));
            }
            let straight = b.ub(1)? == 1;
            let nb = b.ub(4)? + 2;
            if straight {
                if b.ub(1)? == 1 {
                    x = x.saturating_add(b.sb(nb)?);
                    y = y.saturating_add(b.sb(nb)?);
                } else if b.ub(1)? == 1 {
                    y = y.saturating_add(b.sb(nb)?);
                } else {
                    x = x.saturating_add(b.sb(nb)?);
                }
                cur.push(pt(x, y, true));
            } else {
                let (cx, cy) = (x.saturating_add(b.sb(nb)?), y.saturating_add(b.sb(nb)?));
                x = cx.saturating_add(b.sb(nb)?);
                y = cy.saturating_add(b.sb(nb)?);
                cur.push(pt(cx, cy, false));
                cur.push(pt(x, y, true));
            }
        }
    }
    close(&mut cur, &mut out);
    Some(out)
}

fn close(cur: &mut Contour, out: &mut Vec<Contour>) {
    let mut c = std::mem::take(cur);
    c.dedup();
    if c.len() > 1 && c.first() == c.last() {
        c.pop();
    }
    if c.len() >= 3 {
        out.push(c);
    }
}

// ---- TrueType writer ----------------------------------------------------------------------------

fn be16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_be_bytes());
}
fn be32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_be_bytes());
}

fn build_ttf(f: &Font3, bold: bool) -> Vec<u8> {
    // Glyph 0 = .notdef (empty). Only glyphs with outlines get a code point, plus spaces, so
    // characters the game's subset lacks fall back to another font instead of drawing blank.
    let is_space = |c: u16| matches!(c, 0x20 | 0xA0 | 0x2000..=0x200B | 0x3000);
    let mut map: Vec<(u16, u16)> = Vec::new();
    let mut glyf = Vec::new();
    let mut loca = vec![0u32];
    let mut hmtx = Vec::new();
    let (mut bx0, mut by0, mut bx1, mut by1) = (i16::MAX, i16::MAX, i16::MIN, i16::MIN);
    let (mut max_pts, mut max_cont, mut adv_max, mut min_lsb, mut min_rsb, mut max_ext) = (0usize, 0usize, 0u16, i16::MAX, i16::MAX, i16::MIN);
    be16(&mut hmtx, f.glyphs.iter().map(|g| g.advance.max(0) as u16).max().unwrap_or(500) / 2);
    be16(&mut hmtx, 0);
    let mut kept: Vec<&Glyph> = Vec::new();
    for g in &f.glyphs {
        if g.contours.is_empty() && !is_space(g.code) {
            continue;
        }
        if map.iter().any(|&(c, _)| c == g.code) {
            continue;
        }
        kept.push(g);
        map.push((g.code, kept.len() as u16));
    }
    for g in &kept {
        let adv = g.advance.max(0) as u16;
        adv_max = adv_max.max(adv);
        if g.contours.is_empty() {
            loca.push(glyf.len() as u32);
            be16(&mut hmtx, adv);
            be16(&mut hmtx, 0);
            continue;
        }
        let pts: Vec<&(i16, i16, bool)> = g.contours.iter().flatten().collect();
        let (x0, y0) = (pts.iter().map(|p| p.0).min().unwrap(), pts.iter().map(|p| p.1).min().unwrap());
        let (x1, y1) = (pts.iter().map(|p| p.0).max().unwrap(), pts.iter().map(|p| p.1).max().unwrap());
        (bx0, by0, bx1, by1) = (bx0.min(x0), by0.min(y0), bx1.max(x1), by1.max(y1));
        max_pts = max_pts.max(pts.len());
        max_cont = max_cont.max(g.contours.len());
        min_lsb = min_lsb.min(x0);
        min_rsb = min_rsb.min((adv as i16).saturating_sub(x1));
        max_ext = max_ext.max(x1);
        be16(&mut glyf, g.contours.len() as u16);
        for v in [x0, y0, x1, y1] {
            be16(&mut glyf, v as u16);
        }
        let mut end = 0usize;
        for c in &g.contours {
            end += c.len();
            be16(&mut glyf, (end - 1) as u16);
        }
        be16(&mut glyf, 0); // no instructions
        for p in &pts {
            glyf.push(p.2 as u8);
        }
        let (mut px, mut py) = (0i16, 0i16);
        for p in &pts {
            be16(&mut glyf, p.0.wrapping_sub(px) as u16);
            px = p.0;
        }
        for p in &pts {
            be16(&mut glyf, p.1.wrapping_sub(py) as u16);
            py = p.1;
        }
        while glyf.len() % 4 != 0 {
            glyf.push(0);
        }
        loca.push(glyf.len() as u32);
        be16(&mut hmtx, adv);
        be16(&mut hmtx, x0 as u16);
    }
    // .notdef is glyph 0: its loca entry is loca[0]..loca[1], so prepend an empty one.
    loca.insert(0, 0);
    let num = (kept.len() + 1) as u16;
    if bx0 > bx1 {
        (bx0, by0, bx1, by1) = (0, 0, 0, 0);
    }
    map.sort();

    let mut tables: Vec<(&[u8; 4], Vec<u8>)> = Vec::new();

    // cmap: format 4, one segment per run of consecutive codes with consecutive glyph ids.
    let mut segs: Vec<(u16, u16, u16)> = Vec::new(); // start, end, first gid
    for &(c, g) in &map {
        match segs.last_mut() {
            Some(s) if s.1 != 0xFFFF && c == s.1 + 1 && g == s.2 + (c - s.0) => s.1 = c,
            _ => segs.push((c, c, g)),
        }
    }
    if segs.last().map(|s| s.1) != Some(0xFFFF) {
        segs.push((0xFFFF, 0xFFFF, 1));
    }
    let sc = segs.len() as u16;
    let mut sub = Vec::new();
    let pow = 1u16 << (15 - sc.leading_zeros());
    be16(&mut sub, 4);
    be16(&mut sub, 16 + sc * 8);
    be16(&mut sub, 0);
    be16(&mut sub, sc * 2);
    be16(&mut sub, pow * 2);
    be16(&mut sub, pow.trailing_zeros() as u16);
    be16(&mut sub, sc * 2 - pow * 2);
    for s in &segs {
        be16(&mut sub, s.1);
    }
    be16(&mut sub, 0);
    for s in &segs {
        be16(&mut sub, s.0);
    }
    for s in &segs {
        be16(&mut sub, if s.0 == 0xFFFF { 1 } else { s.2.wrapping_sub(s.0) });
    }
    for _ in &segs {
        be16(&mut sub, 0);
    }
    let mut cmap = Vec::new();
    be16(&mut cmap, 0);
    be16(&mut cmap, 1);
    be16(&mut cmap, 3);
    be16(&mut cmap, 1);
    be32(&mut cmap, 12);
    cmap.extend(sub);
    tables.push((b"cmap", cmap));

    tables.push((b"glyf", glyf));

    let mut head = Vec::new();
    be32(&mut head, 0x0001_0000);
    be32(&mut head, 0x0001_0000);
    be32(&mut head, 0); // checkSumAdjustment, patched below
    be32(&mut head, 0x5F0F_3CF5);
    be16(&mut head, 0x0009);
    be16(&mut head, 1024);
    head.extend_from_slice(&[0; 16]);
    for v in [bx0, by0, bx1, by1] {
        be16(&mut head, v as u16);
    }
    be16(&mut head, bold as u16);
    be16(&mut head, 8);
    be16(&mut head, 2);
    be16(&mut head, 1); // long loca
    be16(&mut head, 0);
    tables.push((b"head", head));

    let mut hhea = Vec::new();
    be32(&mut hhea, 0x0001_0000);
    be16(&mut hhea, f.ascent as u16);
    be16(&mut hhea, f.descent.saturating_neg() as u16);
    be16(&mut hhea, f.leading as u16);
    be16(&mut hhea, adv_max);
    be16(&mut hhea, if min_lsb == i16::MAX { 0 } else { min_lsb } as u16);
    be16(&mut hhea, if min_rsb == i16::MAX { 0 } else { min_rsb } as u16);
    be16(&mut hhea, if max_ext == i16::MIN { 0 } else { max_ext } as u16);
    be16(&mut hhea, 1);
    be16(&mut hhea, 0);
    hhea.extend_from_slice(&[0; 10]);
    be16(&mut hhea, 0);
    be16(&mut hhea, num);
    tables.push((b"hhea", hhea));

    tables.push((b"hmtx", hmtx));

    let mut kern = Vec::new();
    let gid = |c: u16| map.binary_search_by_key(&c, |m| m.0).ok().map(|i| map[i].1);
    let mut pairs: Vec<(u16, u16, i16)> = f.kerning.iter().filter_map(|&(a, b, v)| Some((gid(a)?, gid(b)?, v))).filter(|p| p.2 != 0).collect();
    pairs.sort();
    pairs.dedup_by_key(|p| (p.0, p.1));
    if !pairs.is_empty() {
        let np = pairs.len().min(10920) as u16;
        let pow = 1u16 << (15 - np.leading_zeros());
        be16(&mut kern, 0);
        be16(&mut kern, 1);
        be16(&mut kern, 0);
        be16(&mut kern, 14 + np * 6);
        be16(&mut kern, 1);
        be16(&mut kern, np);
        be16(&mut kern, pow * 6);
        be16(&mut kern, pow.trailing_zeros() as u16);
        be16(&mut kern, (np - pow) * 6);
        for p in &pairs[..np as usize] {
            be16(&mut kern, p.0);
            be16(&mut kern, p.1);
            be16(&mut kern, p.2 as u16);
        }
        tables.push((b"kern", kern));
    }

    let mut lo = Vec::new();
    for v in &loca {
        be32(&mut lo, *v);
    }
    tables.push((b"loca", lo));

    let mut maxp = Vec::new();
    be32(&mut maxp, 0x0001_0000);
    be16(&mut maxp, num);
    be16(&mut maxp, max_pts as u16);
    be16(&mut maxp, max_cont as u16);
    be16(&mut maxp, 0);
    be16(&mut maxp, 0);
    be16(&mut maxp, 2);
    maxp.extend_from_slice(&[0; 16]);
    tables.push((b"maxp", maxp));

    let style = if bold { "Bold" } else { "Regular" };
    let full = if bold { "Zekton Bold" } else { "Zekton" };
    let ps = format!("Zekton-{style}");
    let recs: [(u16, &str); 5] = [(1, "Zekton"), (2, style), (3, &ps), (4, full), (6, &ps)];
    let mut name = Vec::new();
    let mut strs = Vec::new();
    be16(&mut name, 0);
    be16(&mut name, recs.len() as u16);
    be16(&mut name, 6 + 12 * recs.len() as u16);
    for (id, s) in recs {
        let u: Vec<u8> = s.encode_utf16().flat_map(|c| c.to_be_bytes()).collect();
        for v in [3u16, 1, 0x409, id, u.len() as u16, strs.len() as u16] {
            be16(&mut name, v);
        }
        strs.extend(u);
    }
    name.extend(strs);
    tables.push((b"name", name));

    let mut os2 = Vec::new();
    let avg = (kept.iter().map(|g| g.advance.max(0) as u32).sum::<u32>() / kept.len().max(1) as u32) as u16;
    let (first, last) = (map.first().map_or(0x20, |m| m.0), map.iter().rev().find(|m| m.0 != 0xFFFF).map_or(0x7E, |m| m.0));
    be16(&mut os2, 4);
    be16(&mut os2, avg);
    be16(&mut os2, if bold { 700 } else { 400 });
    be16(&mut os2, 5);
    be16(&mut os2, 0); // fsType
    for v in [650u16, 600, 0, 75, 650, 600, 0, 350, 50, 260] {
        be16(&mut os2, v);
    }
    be16(&mut os2, 0); // sFamilyClass
    os2.extend_from_slice(&[0; 10]); // panose
    be32(&mut os2, 0x0000_0003); // Basic Latin + Latin-1
    os2.extend_from_slice(&[0; 12]);
    os2.extend_from_slice(b"SCCM");
    be16(&mut os2, if bold { 0x20 } else { 0x40 });
    be16(&mut os2, first);
    be16(&mut os2, last);
    be16(&mut os2, f.ascent as u16);
    be16(&mut os2, f.descent.saturating_neg() as u16);
    be16(&mut os2, f.leading as u16);
    be16(&mut os2, f.ascent.max(by1) as u16);
    be16(&mut os2, f.descent.max(by0.saturating_neg()) as u16);
    be32(&mut os2, 1); // Latin 1 code page
    be32(&mut os2, 0);
    be16(&mut os2, (f.ascent as i32 * 7 / 10) as u16);
    be16(&mut os2, f.ascent as u16);
    be16(&mut os2, 0);
    be16(&mut os2, 0x20);
    be16(&mut os2, 2);
    tables.push((b"OS/2", os2));

    let mut post = Vec::new();
    be32(&mut post, 0x0003_0000);
    be32(&mut post, 0);
    be16(&mut post, (-100i16) as u16);
    be16(&mut post, 50);
    post.extend_from_slice(&[0; 20]);
    tables.push((b"post", post));

    tables.sort_by(|a, b| a.0.cmp(b.0));
    sfnt(tables)
}

fn checksum(d: &[u8]) -> u32 {
    d.chunks(4).fold(0u32, |s, c| {
        let mut w = [0u8; 4];
        w[..c.len()].copy_from_slice(c);
        s.wrapping_add(u32::from_be_bytes(w))
    })
}

fn sfnt(tables: Vec<(&[u8; 4], Vec<u8>)>) -> Vec<u8> {
    let n = tables.len() as u16;
    let pow = 1u16 << (15 - n.leading_zeros());
    let mut out = Vec::new();
    be32(&mut out, 0x0001_0000);
    be16(&mut out, n);
    be16(&mut out, pow * 16);
    be16(&mut out, pow.trailing_zeros() as u16);
    be16(&mut out, n * 16 - pow * 16);
    let mut off = 12 + 16 * tables.len();
    let mut head_at = 0;
    for (tag, d) in &tables {
        if *tag == b"head" {
            head_at = off;
        }
        out.extend_from_slice(*tag);
        be32(&mut out, checksum(d));
        be32(&mut out, off as u32);
        be32(&mut out, d.len() as u32);
        off += (d.len() + 3) & !3;
    }
    for (_, d) in &tables {
        out.extend_from_slice(d);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    let adj = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
    out[head_at + 8..head_at + 12].copy_from_slice(&adj.to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the installed game (read only). `SCC_SYSTEM_DIR` overrides the default path; the
    /// fonts are written to the temp folder for inspection.
    #[test]
    #[ignore]
    fn from_game() {
        let sys = std::env::var("SCC_SYSTEM_DIR").unwrap_or_else(|_| crate::DEFAULT_SYSTEM_DIR.into());
        let fonts = load(Path::new(&sys)).expect("no Zekton in the game archives");
        assert_eq!(fonts.len(), 2);
        for (i, f) in fonts.iter().enumerate() {
            std::fs::write(std::env::temp_dir().join(format!("sccmm-zekton-{i}.ttf")), f).unwrap();
        }
    }
}
