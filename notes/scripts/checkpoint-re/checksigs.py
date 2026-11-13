"""Check every {va, "hex"} signature in the mod source against the installed exe."""
import re, sys
sys.path.insert(0, '.')
from pe import img, BASE
src = open(sys.argv[1]).read()
consts = dict((k, int(v, 16)) for k, v in re.findall(r"constexpr DWORD (\w+) = (0x[0-9A-Fa-f]+);", src))
bad = 0
for va, hx, what in re.findall(r'\{(\w+), "([0-9A-F? ]+)", "([^"]+)"\}', src):
    a = consts[va] if va in consts else int(va, 16)
    ok = all(t in ("?", "??") or img[a - BASE + i] == int(t, 16) for i, t in enumerate(hx.split()))
    bad += not ok
    print("OK  " if ok else "BAD ", hex(a), what)
print("all good" if not bad else f"{bad} mismatches")
