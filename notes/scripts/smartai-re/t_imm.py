from pe import *
import re, sys
ev=int(sys.argv[2],16)
t=img[T0-BASE:T1-BASE]
hits=[]
for pat in [b'\x68'+struct.pack('<I',ev)]:
    for m in re.finditer(re.escape(pat),t):
        hits.append(T0+m.start())
# mov r32, imm  (B8+r)
for r in range(8):
    for m in re.finditer(re.escape(bytes([0xB8+r])+struct.pack('<I',ev)),t):
        hits.append(T0+m.start())
# mov dword [..], imm : C7 xx .. imm
for m in re.finditer(re.escape(struct.pack('<I',ev)),t):
    a=T0+m.start()
    for k in range(3,8):
        s=a-k
        ins=list(md.disasm(bytes(img[s-BASE:s-BASE+16]),s,count=1))
        if ins and ins[0].address+ins[0].size==a+4 and ins[0].mnemonic=='mov' and 'ptr' in ins[0].op_str:
            hits.append(s);break
for h in sorted(set(hits)):
    ins=list(md.disasm(bytes(img[h-BASE:h-BASE+64]),h,count=6))
    calls=[i for i in md.disasm(bytes(img[h-BASE:h-BASE+80]),h) if i.mnemonic=='call'][:2]
    print(hex(h), ins[0].mnemonic, ins[0].op_str, '| calls:', ', '.join(i.op_str for i in calls))
