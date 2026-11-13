from pe import *
import re
off=int(sys.argv[2],16); lo=int(sys.argv[3],16); hi=int(sys.argv[4],16)
ob=struct.pack('<I',off)
t=img[lo-BASE:hi-BASE]
for m in re.finditer(re.escape(ob),t):
    a=lo+m.start()
    for back in range(1,5):
        s=a-back
        try: i=next(md.disasm(bytes(img[s-BASE:s-BASE+14]),s))
        except StopIteration: continue
        if i.address+i.size>a and hex(off) in i.op_str:
            print(hex(s),i.mnemonic,i.op_str); break
