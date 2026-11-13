r"""Generates src/x87_sites.h: the x87 transcendental instructions in Conviction_game.exe that
ConvictionDesyncFix redirects to deterministic software math.

Each patch is a window of whole instructions (>= 5 bytes, so a JMP rel32 fits) that contains one or
more trig instructions. At runtime the window is copied to a trampoline: trig instructions become
CALLs to the software handlers, relative CALL/JMP/Jcc are re-encoded as rel32 to the same absolute
target, everything else is copied verbatim, and a JMP returns to the end of the window.

A site is rejected when its window
  - has a branch target strictly inside it (direct branch targets from a full .text sweep, 4-byte
    aligned code pointers stored anywhere in the image, function starts),
  - contains LOOP/JECXZ (no rel32 form),
  - or (fsin/fcos/fsincos/fptan) is followed within 4 instructions by FNSTSW, i.e. the code reads C2.
Every site must decode at the same address from the function start and from several earlier offsets.

Usage: py -3.14 gen_x87_sites.py   (writes ..\src\x87_sites.h and x87_sites_report.txt)
"""
import os, re, struct, sys, collections
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "notes", "scripts", "nokill-re"))
import pe, capstone
from capstone import x86 as X

HERE = os.path.dirname(os.path.abspath(__file__))
OPS = {b"\xD9\xFE": ("fsin", 0), b"\xD9\xFF": ("fcos", 1), b"\xD9\xFB": ("fsincos", 2),
       b"\xD9\xF2": ("fptan", 3), b"\xD9\xF3": ("fpatan", 4), b"\xD9\xF1": ("fyl2x", 5),
       b"\xD9\xF0": ("f2xm1", 6)}
OPNAMES = {v[1]: v[0] for v in OPS.values()}
# instruction kinds in the table
K_RAW, K_TRIG, K_CALL, K_JMP, K_JCC = 0, 1, 2, 3, 4

md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
md.detail = True
img, BASE, T0, T1 = pe.img, pe.BASE, pe.T0, pe.T1
code = img[T0 - BASE:T1 - BASE]
JCC = {"jo": 0, "jno": 1, "jb": 2, "jae": 3, "je": 4, "jne": 5, "jbe": 6, "ja": 7,
       "js": 8, "jns": 9, "jp": 10, "jnp": 11, "jl": 12, "jge": 13, "jle": 14, "jg": 15}


def direct_target(ins):
    if ins.mnemonic.startswith("loop") or ins.mnemonic in ("jecxz", "jcxz") or \
            ins.mnemonic == "call" or ins.mnemonic == "jmp" or ins.mnemonic in JCC:
        if ins.operands and ins.operands[0].type == X.X86_OP_IMM:
            return ins.operands[0].imm & 0xFFFFFFFF
    return None


def classify(ins):
    """-> (kind, target, cc) for a window instruction, or None if it can't be relocated."""
    b = bytes(ins.bytes)
    if b in OPS:
        return (K_TRIG, OPS[b][1], 0)
    t = direct_target(ins)
    if t is None:
        if ins.mnemonic in ("int3", "hlt", "ud2"):
            return None
        return (K_RAW, 0, 0)
    if ins.mnemonic == "call":
        return (K_CALL, t, 0)
    if ins.mnemonic == "jmp":
        return (K_JMP, t, 0)
    if ins.mnemonic in JCC:
        return (K_JCC, t, JCC[ins.mnemonic])
    return None  # loop / jecxz


def sweep():
    off = 0
    while off < len(code):
        last = None
        for ins in md.disasm(code[off:off + 0x10000], T0 + off):
            yield ins
            last = ins.address + ins.size
        off = (last - T0) if last else off + 1


print("sweeping .text...", flush=True)
targets = set()
sites = []
for ins in sweep():
    t = direct_target(ins)
    if t is not None:
        targets.add(t)
    if bytes(ins.bytes) in OPS:
        sites.append(ins.address)
for sec in pe.pe.sections:
    a = BASE + sec.VirtualAddress
    d = img[a - BASE:a - BASE + sec.Misc_VirtualSize]
    for i in range((-a) & 3, len(d) - 3, 4):
        p = struct.unpack_from("<I", d, i)[0]
        if T0 <= p < T1:
            targets.add(p)
targets.update(pe.func_starts())
sites = sorted(set(sites))
print(len(sites), "trig instructions", flush=True)

def decode(start, end):
    return list(md.disasm(img[start - BASE:end - BASE], start))


def aligned_stream(s):
    """Instructions around s from an aligned decode, or None if decodes disagree about s."""
    fs = pe.containing(s)
    starts = [x for x in ([fs] if fs and s - fs < 0x4000 else []) + [s - 0x40, s - 0x31, s - 0x22]]
    hits = []
    for st in starts:
        lst = decode(st, s + 0x50)
        hits.append(lst if any(x.address == s for x in lst) else None)
    have_fs = bool(fs and s - fs < 0x4000)
    if have_fs:
        ok = (hits[0] is not None and sum(h is not None for h in hits[1:]) >= 1) or              all(h is not None for h in hits[1:])
    else:
        ok = sum(h is not None for h in hits) >= 2
    return next(h for h in hits if h is not None) if ok else None


# int3 padding runs (>= 5 bytes) that follow a ret/jmp and contain no branch target
caves = []
for m in re.finditer(bytes([0xCC]) + rb"{5,}", code):
    a = T0 + m.start()
    prev = decode(a - 16, a)
    ends = [x for x in prev if x.address + x.size == a]
    if not ends or ends[-1].mnemonic not in ("ret", "jmp", "int3"):
        continue
    if any(x in targets for x in range(a, a + 5)):
        continue
    caves.append(a)
used_caves = set()
print(len(caves), "int3 caves", flush=True)


def find_cave(s):
    for c in caves:
        if c not in used_caves and -128 <= c - (s + 2) <= 127:
            return c
    return None


report, good, leftover = [], [], []
reasons = collections.Counter()
covered_until = 0

for s in sites:
    if s < covered_until:
        report.append(f"{s:08X} covered by previous window")
        continue
    lst = aligned_stream(s)
    if lst is None:
        reasons["decode disagreement"] += 1
        report.append(f"{s:08X} SKIP decode disagreement")
        continue
    idx = next(i for i, x in enumerate(lst) if x.address == s)
    name = OPS[bytes(lst[idx].bytes)][0]
    if name in ("fsin", "fcos", "fsincos", "fptan") and \
            any(x.mnemonic in ("fnstsw", "fstsw") for x in lst[idx + 1: idx + 5]):
        reasons["fnstsw after"] += 1
        report.append(f"{s:08X} {name} SKIP fnstsw follows")
        continue

    def check(win):
        lo, hi = win[0].address, win[-1].address + win[-1].size
        if lo < covered_until:
            return "overlaps previous window"
        for ins in win:
            if classify(ins) is None:
                return f"unrelocatable {ins.mnemonic}"
            t = direct_target(ins)
            if t is not None and lo < t < hi:
                return "branch into own window"
        for a in range(lo + 1, hi):
            if a in targets:
                return f"branch target {a:08X} inside window"
        return None

    chosen, whys = None, []
    # forward window starting at the trig instruction
    win, j = [], idx
    while j < len(lst) and sum(x.size for x in win) < 5:
        win.append(lst[j]); j += 1
    w = check(win)
    if w is None:
        chosen = win
    else:
        whys.append("fwd: " + w)
        # backward windows ending at, then just past, the trig instruction
        for extra in (0, 1, 2):
            if idx + 1 + extra > len(lst):
                break
            win = lst[idx: idx + 1 + extra]
            j = idx
            while sum(x.size for x in win) < 5 and j > 0:
                j -= 1; win.insert(0, lst[j])
            w = check(win)
            if w is None:
                chosen = win
                break
            whys.append(f"back{extra}: " + w)
    if chosen is None:
        cave = find_cave(s)
        if cave is not None:
            used_caves.add(cave)
            good.append((s, bytes(lst[idx].bytes), [(0, 2, K_TRIG, OPS[bytes(lst[idx].bytes)][1], 0)],
                         pe.containing(s) or 0, cave))
            covered_until = s + 2
            report.append(f"{s:08X} {name} OK via cave {cave:08X} ({' | '.join(whys)})")
            continue
    if chosen is None:
        leftover.append((s, name, lst, idx, whys))
        covered_until = s + 2
        continue
    lo = chosen[0].address
    raw = b"".join(bytes(x.bytes) for x in chosen)
    assert len(raw) <= 24 and len(chosen) <= 6, hex(s)
    insl = []
    for ins in chosen:
        k, arg, cc = classify(ins)
        insl.append((ins.address - lo, ins.size, k, arg, cc))
    good.append((lo, raw, insl, pe.containing(s) or 0, 0))
    covered_until = lo + len(raw)
    report.append(f"{s:08X} {name} OK {lo:08X}+{len(raw)}: " +
                  " ; ".join(f"{x.mnemonic} {x.op_str}" for x in chosen))

# ---- leftovers: lengthen a nearby window until >= 5 dead bytes follow its JMP; use them as the cave
def window_free(lo, hi, me):
    for g in good:
        if g is not me and g[0] < hi and lo < g[0] + len(g[1]):
            return False
    for x in leftover:
        if lo < x[0] + 2 and x[0] < hi:
            return False
    if any(a in targets for a in range(lo + 1, hi)):
        return False
    return True


for (s, name, lst, idx, whys) in leftover:
    done = False
    for gi, g in enumerate(good):
        lo, raw, insl, fs, cave = g
        if cave or not (-128 <= (lo + 5) - (s + 2) <= 127):
            continue
        win, n = [], 0
        for ins in decode(lo, lo + 0x30):
            win.append(ins); n += ins.size
            if n >= 10:
                break
        if n < 10 or n > 24 or len(win) > 6:
            continue
        if [x.address for x in win][:len(insl)] != [lo + i[0] for i in insl]:
            continue
        if any(classify(x) is None for x in win):
            continue
        if any(lo < (direct_target(x) or 0) < lo + n for x in win):
            continue
        if not window_free(lo, lo + n, g):
            continue
        newins = [(x.address - lo, x.size) + classify(x) for x in win]
        newins = [(o, sz, k, a, cc) for o, sz, k, a, cc in newins]
        good[gi] = (lo, b"".join(bytes(x.bytes) for x in win), newins, fs, 0)
        good.append((s, bytes(lst[idx].bytes), [(0, 2, K_TRIG, OPS[bytes(lst[idx].bytes)][1], 0)],
                     pe.containing(s) or 0, lo + 5))
        report.append(f"{s:08X} {name} OK via dead bytes of window {lo:08X} (now +{n})")
        done = True
        break
    if not done:
        reasons[whys[-1].split(": ", 1)[1].split(" 0")[0]] += 1
        report.append(f"{s:08X} {name} SKIP " + " | ".join(whys))

good.sort(key=lambda g: g[0])
for a, b in zip(good, good[1:]):
    assert a[0] + len(a[1]) <= b[0], (hex(a[0]), hex(b[0]))
for g in good:
    if g[4]:
        host = [h for h in good if h[0] <= g[4] < h[0] + len(h[1])]
        if host:
            assert len(host) == 1 and g[4] >= host[0][0] + 5 and \
                g[4] + 5 <= host[0][0] + len(host[0][1]), hex(g[0])
        else:
            assert g[4] in used_caves, hex(g[0])
        assert -128 <= g[4] - (g[0] + 2) <= 127

out = os.path.join(HERE, "..", "src", "x87_sites.h")
with open(out, "w") as f:
    f.write("// Generated by tools/gen_x87_sites.py from Conviction_game.exe - do not edit.\n")
    f.write("#pragma once\n#include <stdint.h>\n\n")
    f.write("// kind: 0 copy, 1 trig (arg = op), 2 call rel32 (arg = target), 3 jmp (arg = target),\n")
    f.write("//       4 jcc (arg = target, cc = condition)\n")
    f.write("struct X87Ins { uint8_t off, len, kind, cc; uint32_t arg; };\n")
    f.write("// cave != 0: the window is only the 2-byte trig instruction, patched with JMP short to cave,\n")
    f.write("//            which gets the JMP rel32 to the trampoline (cave = dead bytes after another\n")
    f.write("//            window's JMP, or int3 padding)\n")
    f.write("struct X87Site { uint32_t va; uint8_t len, nins; X87Ins ins[6]; uint8_t bytes[24]; uint32_t cave; };\n\n")
    f.write("static const X87Site kX87Sites[] = {\n")
    for lo, raw, insl, fs, cave in good:
        ins_s = ", ".join(f"{{{o},{n},{k},{cc},0x{a:X}}}" for o, n, k, a, cc in insl)
        ops = "+".join(OPNAMES[a] for o, n, k, a, cc in insl if k == K_TRIG)
        bs = ",".join(f"0x{b:02X}" for b in raw)
        f.write(f"    {{0x{lo:08X}, {len(raw)}, {len(insl)}, {{{ins_s}}}, {{{bs}}}, 0x{cave:X}}}, // {ops} in {fs:08X}\n")
    f.write("};\n")
    f.write(f"static const int kX87SiteCount = {len(good)};\n")
    f.write(f"static const int kX87TrigTotal = {len(sites)};\n")

with open(os.path.join(HERE, "x87_sites_report.txt"), "w") as f:
    f.write("\n".join(report) + "\n")
n_trig = sum(1 for g in good for i in g[2] if i[2] == K_TRIG)
print(f"windows {len(good)}, trig instructions covered {n_trig} of {len(sites)}")
print("skipped:", dict(reasons))
