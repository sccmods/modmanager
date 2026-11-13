from pe import *
import re
tgt=0x581e2f
t=img[T0-BASE:T1-BASE]
for m in re.finditer(b'\xe8',t):
    a=T0+m.start()
    if a+5+struct.unpack_from('<i',t,m.start()+1)[0]==tgt:
        ins=list(md.disasm(bytes(img[a-BASE:a-BASE+60]),a,count=8))
        print(hex(a),' | '.join(f'{i.mnemonic} {i.op_str}' for i in ins[1:6]))
