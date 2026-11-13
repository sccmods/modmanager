from pe import *
import re
v=int(sys.argv[2],16); lo=int(sys.argv[3],16); hi=int(sys.argv[4],16)
t=img[T0-BASE:T1-BASE]
pat=bytes([0x6a,v]) if v<0x80 else b'\x68'+struct.pack('<I',v)
n=0
for m in re.finditer(re.escape(pat),t):
    a=T0+m.start()
    seg=img[a-BASE:a-BASE+20]
    for k in range(len(pat),14):
        if seg[k]==0xE8:
            tgt=(a+k+5+struct.unpack_from('<i',seg,k+1)[0])&0xffffffff
            if lo<=tgt<=hi:
                f=containing(a); print(hex(a),'->',hex(tgt),'func',hex(f) if f else None); n+=1
            break
print(n,'hits')
