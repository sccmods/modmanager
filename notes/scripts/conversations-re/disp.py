import sys, re
from pe import *
# find instructions with displacement in argv (hex) in .text; prints containing function
disps = [int(x,16) for x in sys.argv[1:]]
t = img[T0-BASE:T1-BASE]
seen = {}
for d in disps:
    pat = struct.pack('<I', d)
    for m in re.finditer(re.escape(pat), t):
        a = T0 + m.start()
        for back in range(2, 8):
            s = a - back
            try: i = next(md.disasm(bytes(img[s-BASE:s-BASE+15]), s))
            except StopIteration: continue
            if i.address + i.size > a and ('+ 0x%x]' % d) in i.op_str:
                f = containing(s)
                seen.setdefault((d, f), []).append(f"{s:#x} {i.mnemonic} {i.op_str}")
                break
for (d, f), v in sorted(seen.items()):
    print(f"disp {d:#x} fn {f:#x}: {len(v)}  e.g. {v[0]}")
