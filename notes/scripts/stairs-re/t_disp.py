from pe import *
# find instructions in .text using memory displacement == value: t_disp.py <hexdisp>...
from capstone import x86
seen=set()
for a in sys.argv[2:]:
    v=int(a,16); needle=struct.pack('<I',v)
    hits=[]
    for o in find_bytes(needle,T0,T1):
        for back in range(1,8):
            s=o-back
            try:
                ins=next(md.disasm(bytes(img[s-BASE:s-BASE+16]),s))
            except StopIteration: continue
            if s+ins.size < o+4: continue
            ok=False
            for op in ins.operands:
                if op.type==x86.X86_OP_MEM and op.mem.disp==v: ok=True
            if ok and s not in seen:
                seen.add(s); f=containing(s)
                hits.append((f,s,ins))
                break
    print('== disp',hex(v),len(hits))
    for f,s,ins in sorted(hits,key=lambda h:(h[0] or 0, h[1])):
        print('  func',hex(f) if f else None, hex(s), ins.mnemonic, ins.op_str)
