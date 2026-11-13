"""Extract embedded bitmaps (and export names) from Scaleform GFX/SWF movies.
usage: python -I gfx_bitmaps.py <out_dir> <file.gfx>..."""
import sys, os, struct, zlib, io
from PIL import Image

out_dir = sys.argv[1]
os.makedirs(out_dir, exist_ok=True)


def tags(data):
    sig = data[:3]
    body = data[8:]
    if sig in (b"CFX", b"CWS"):
        body = zlib.decompress(body)
    # RECT: nbits in top 5 bits
    nbits = body[0] >> 3
    rect_bytes = (5 + 4 * nbits + 7) // 8
    p = rect_bytes + 4  # frame rate + frame count
    while p + 2 <= len(body):
        code_len = struct.unpack_from("<H", body, p)[0]; p += 2
        code, ln = code_len >> 6, code_len & 0x3F
        if ln == 0x3F:
            ln = struct.unpack_from("<I", body, p)[0]; p += 4
        yield code, body[p:p + ln]
        p += ln
        if code == 0:
            break


def lossless(t, alpha):
    cid, fmt, w, h = struct.unpack_from("<HBHH", t, 0)
    p = 7
    if fmt == 3:
        ncol = t[p] + 1; p += 1
        raw = zlib.decompress(t[p:])
        cs = 4 if alpha else 3
        pal = raw[:ncol * cs]
        pitch = (w + 3) & ~3
        idx = raw[ncol * cs:]
        img = Image.new("RGBA", (w, h))
        px = img.load()
        for y in range(h):
            for x in range(w):
                i = idx[y * pitch + x]
                c = pal[i * cs:(i + 1) * cs]
                px[x, y] = (c[0], c[1], c[2], c[3] if alpha else 255)
        return cid, img
    if fmt == 5:
        raw = zlib.decompress(t[p:])
        img = Image.frombuffer("RGBA", (w, h), raw, "raw", "ARGB", 0, 1)
        if alpha:  # premultiplied ARGB
            r, g, b, a = img.split()
            img = Image.merge("RGBA", (r, g, b, a))
        else:
            img = img.convert("RGB").convert("RGBA")
        return cid, img
    return cid, None


for path in sys.argv[2:]:
    data = open(path, "rb").read()
    base = os.path.splitext(os.path.basename(path))[0]
    exports, bitmaps, imports = {}, {}, []
    for code, t in tags(data):
        if code in (20, 36):
            cid, img = lossless(t, code == 36)
            if img is not None:
                bitmaps[cid] = img
        elif code in (21, 35, 6):
            cid = struct.unpack_from("<H", t, 0)[0]
            jpg = t[2:] if code != 35 else t[6:6 + struct.unpack_from("<I", t, 2)[0]]
            try:
                bitmaps[cid] = Image.open(io.BytesIO(jpg.replace(b"\xff\xd9\xff\xd8", b""))).convert("RGBA")
            except Exception:
                pass
        elif code == 56:  # ExportAssets
            n = struct.unpack_from("<H", t, 0)[0]; p = 2
            for _ in range(n):
                cid = struct.unpack_from("<H", t, p)[0]; p += 2
                e = t.index(b"\0", p); exports[cid] = t[p:e].decode("latin1"); p = e + 1
        elif code in (57, 71):  # ImportAssets
            imports.append(t[:80])
        elif code == 1009:  # Scaleform DefineExternalImage
            imports.append(t[:80])
    print(f"{base}: {len(bitmaps)} embedded bitmaps, exports: {len(exports)}")
    for cid, img in bitmaps.items():
        name = exports.get(cid, f"id{cid}")
        fn = os.path.join(out_dir, f"{base}__{name}.png".replace("/", "_"))
        img.save(fn)
        print(f"   {cid:5d} {img.size[0]}x{img.size[1]}  {name}")
    for cid, n in exports.items():
        if cid not in bitmaps and any(k in n.lower() for k in ("diff", "normal", "realistic", "splinter", "rookie", "icon")):
            print(f"   export (non-bitmap) {cid}: {n}")
