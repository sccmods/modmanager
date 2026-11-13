from pe import *
names={}
for k in range(0xf8):
    tgt=u32(0x4c780c+k*4)
    b=img[tgt-BASE:tgt-BASE+5]
    if b[0]==0x68:
        names[k+5]=cstr(u32(tgt+1))
    else:
        names[k+5]='?'+hex(tgt)
import json
json.dump(names,open('evnames.json','w'),indent=0)
for k,v in names.items():
    if not v.startswith('?'): print(hex(k),v)
