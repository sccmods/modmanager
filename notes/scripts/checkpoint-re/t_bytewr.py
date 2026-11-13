from pe import *
import re
D=int(sys.argv[2],16)
ob=struct.pack('<I',D)
t=img[T0-BASE:T1-BASE]
for m in re.finditer(re.escape(ob),t):
    a=T0+m.start()
    for back in (2,3):
        s=a-back
        try: i=next(md.disasm(bytes(img[s-BASE:s-BASE+16]),s))
        except StopIteration: continue
        if i.address+i.size>=a+4 and hex(D) in i.op_str and i.op_str.startswith('byte ptr ['):
            if i.mnemonic in ('mov','or','and','xor','inc','dec','add','sub'):
                f=containing(s); print(hex(s),i.mnemonic,i.op_str,'func',hex(f) if f else None)
            break
