from pe import *
import re
# find instructions referencing displacement D (and optionally imm I) in .text
D=int(sys.argv[2],16); I=int(sys.argv[3],16) if len(sys.argv)>3 else None
ob=struct.pack('<I',D)
t=img[T0-BASE:T1-BASE]
seen=set()
for m in re.finditer(re.escape(ob),t):
    a=T0+m.start()
    for back in range(1,4):
        s=a-back
        try: i=next(md.disasm(bytes(img[s-BASE:s-BASE+16]),s))
        except StopIteration: continue
        if i.address+i.size>a+3 and hex(D) in i.op_str:
            if I is None or hex(I) in i.op_str:
                if s not in seen:
                    seen.add(s); f=containing(s)
                    print(hex(s),i.mnemonic,i.op_str,'func',hex(f) if f else None)
            break
