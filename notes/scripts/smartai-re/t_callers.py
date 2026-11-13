from pe import *
import json
names={int(k):v for k,v in json.load(open('evnames.json')).items()}
tg=int(sys.argv[2],16)
cs=calls_to(tg)
print(len(cs),'callers of',hex(tg))
for c in cs:
    # scan back 0x120 bytes for 'mov dword ptr [ebp/esp - x], imm' with small imm
    ins=list(md.disasm(bytes(img[c-BASE-0x100:c-BASE+5]),c-0x100))
    cand=[]
    for i in ins:
        if i.mnemonic=='mov' and i.op_str.startswith('dword ptr [') and ', 0x' in i.op_str:
            v=int(i.op_str.split(', ')[-1],16)
            if 5<=v<=0xfc and v in names: cand.append(f"{names[v]}")
    print(hex(c), cand[-3:])
