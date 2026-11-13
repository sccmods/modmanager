"""vtmap.py: map every RTTI vtable to its class (cached), and find which vtable slots hold a given function.

usage: python vtmap.py <func VA> [...]      -> class+slot for each vtable that contains it
       python vtmap.py -c <class substr>     -> vtables of matching classes
"""
import os, pickle, struct, sys, re
from pe import *

CACHE = os.path.join(os.path.dirname(__file__), "vtmap.pkl")


def build():
    if os.path.exists(CACHE):
        return pickle.load(open(CACHE, "rb"))
    # type descriptor name -> td VA
    tds = {}
    for m in re.finditer(rb"\.\?AV[^\0]{1,200}\0", img):
        tds[BASE + m.start() - 8] = m.group()[:-1].decode("latin1")
    # COLs: sig 0, offset, cdOffset, pTD, pCHD -- scan rdata dwords
    cols = {}
    for sec in pe.sections:
        if sec.Name.startswith(b".text"):
            continue
        a = BASE + sec.VirtualAddress
        d = img[a - BASE:a - BASE + sec.Misc_VirtualSize]
        for i in range(0, len(d) - 20, 4):
            if struct.unpack_from("<I", d, i)[0] != 0:
                continue
            td = struct.unpack_from("<I", d, i + 12)[0]
            if td in tds:
                cols[a + i] = (tds[td], struct.unpack_from("<I", d, i + 4)[0])
    vts = []
    for sec in pe.sections:
        if sec.Name.startswith(b".text"):
            continue
        a = BASE + sec.VirtualAddress
        d = img[a - BASE:a - BASE + sec.Misc_VirtualSize]
        for i in range(0, len(d) - 4, 4):
            p = struct.unpack_from("<I", d, i)[0]
            if p in cols:
                vt = a + i + 4
                n = 0
                while T0 <= u32(vt + 4 * n) < T1:
                    n += 1
                if n:
                    vts.append((vt, n, cols[p][0], cols[p][1]))
    pickle.dump(vts, open(CACHE, "wb"))
    return vts


def find(fn):
    out = []
    for vt, n, name, off in build():
        for k in range(n):
            if u32(vt + 4 * k) == fn:
                out.append((name, off, vt, k * 4))
    return out


if __name__ == "__main__":
    vts = build()
    if sys.argv[1] == "-c":
        for vt, n, name, off in vts:
            if sys.argv[2] in name:
                print(f"{name} off={off:x} vt={vt:08X} slots={n}")
    else:
        for a in sys.argv[1:]:
            fn = int(a, 16)
            for name, off, vt, slot in find(fn):
                print(f"{fn:08X}: {name} (off {off:x}) vt {vt:08X} +{slot:X}")
