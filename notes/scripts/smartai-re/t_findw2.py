from pe import *
import re
off=int(sys.argv[2],16)
t=img[T0-BASE:T1-BASE]
ob=struct.pack('<I',off)
for m in re.finditer(re.escape(ob),t):
    a=T0+m.start()
    for back in range(2,4):
        s=a-back
        try: i=next(md.disasm(bytes(img[s-BASE:s-BASE+12]),s))
        except StopIteration: continue
        if i.address+i.size>a and hex(off)+']' in i.op_str and i.op_str.startswith('dword ptr [') and i.mnemonic in('mov','and','or','inc','dec','add','sub'):
            print(hex(s),i.mnemonic,i.op_str); break
