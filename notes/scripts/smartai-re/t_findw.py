from pe import *
import re
off=int(sys.argv[2],16)
pat=re.compile(rb"\x89[\x80-\xbf]"+re.escape(struct.pack('<I',off)))
t=img[T0-BASE:T1-BASE]
for m in pat.finditer(t):
    a=T0+m.start()
    ctx=list(md.disasm(bytes(img[a-BASE-40:a-BASE+6]),a-40))
    ctx=[x for x in ctx if x.address<=a][-7:]
    if ctx and ctx[-1].address==a:
        print(hex(a),' ; '.join(f"{x.mnemonic} {x.op_str}" for x in ctx))
