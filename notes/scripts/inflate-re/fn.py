"""fn.py start <va>...  -> function start (after CC/90 padding); calls <va>... -> E8/E9 callers"""
import sys, struct, re
from xref import data, BASE, T0, T1, md, dis
def start(va):
    o = va - BASE
    while o > T0:
        if data[o-1] == 0xCC and data[o-2] == 0xCC: return BASE + o
        o -= 1
def calls(va):
    out = []
    t = data[T0:T1]
    for m in re.finditer(rb"[\xE8\xE9]", t):
        i = m.start()
        if i + 5 > len(t): break
        rel = struct.unpack_from("<i", t, i + 1)[0]
        src = BASE + T0 + i
        if src + 5 + rel == va: out.append((src, "call" if t[i]==0xE8 else "jmp"))
    return out
if __name__ == "__main__":
    m = sys.argv[1]
    for s in sys.argv[2:]:
        v = int(s, 16)
        if m == "start": print(f"{v:08X} -> {start(v):08X}")
        elif m == "calls": print(f"{v:08X}:", " ".join(f"{a:08X}{'' if k=='call' else '(j)'}" for a,k in calls(v)))
