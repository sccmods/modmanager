import sys; sys.path.insert(0,'.')
from pe import *
import re, collections
# find "mov reg,[reg+0x29c]" then a vcall within next 40 bytes: record vtable offsets
t=img[T0-BASE:T1-BASE]
res=collections.defaultdict(list)
for m in re.finditer(rb"\x8b[\x80-\xbf]\x9c\x02\x00\x00",t):
    va=T0+m.start()
    code=img[va-BASE:va-BASE+48]
    n=0
    for ins in md.disasm(code,va):
        n+=1
        if n>10: break
        if ins.mnemonic=="call" and "dword ptr [e" in ins.op_str and "+ 0x" in ins.op_str:
            off=int(ins.op_str.split("+ 0x")[1].rstrip("]"),16)
            res[off].append(ins.address)
            break
        if ins.mnemonic in("ret","jmp"): break
for off in sorted(res):
    print(hex(off), len(res[off]), " ".join(hex(x) for x in res[off][:12]))
