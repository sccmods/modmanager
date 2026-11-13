from pe import *
# find instructions writing [reg+0x468]
t=img[T0-BASE:T1-BASE]
import re
for m in re.finditer(rb"\x89[\x80-\xbf]\x68\x04\x00\x00",t):
    a=T0+m.start()
    try:
        i=next(md.disasm(bytes(img[a-BASE:a-BASE+8]),a))
    except StopIteration: continue
    if '0x468]' in i.op_str and i.mnemonic=='mov' and i.op_str.startswith('dword ptr ['):
        # show 6 preceding instrs
        ctx=list(md.disasm(bytes(img[a-BASE-30:a-BASE+8]),a-30))
        print(hex(a),i.op_str,' | ',' ; '.join(f"{x.mnemonic} {x.op_str}" for x in ctx[-6:]))
