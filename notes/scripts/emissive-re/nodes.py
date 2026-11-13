import sys,struct,pickle; sys.path.insert(0,'.')
from mem import *; from rtti import *
p=P(); pl=pickle.load(open('player.pkl','rb')); pawn=pl['pawn']
GN=0x1003f75c
nodes=[a for a,v in p.scan({struct.pack('<I',GN)}) if p.u32(a+0xc)==0x13dba0f0 or True]
print('geomnodes',len(nodes))
rows=[]
for g in nodes:
    act=p.u32(g+0x10)
    if not act: continue
    vt=p.u32(act); 
    if not vt: continue
    cn=rtti_name(p,vt) or '?'
    d=p.read(act,0x800) or b''
    offs=[i for i in range(0,len(d),4) if struct.unpack_from('<I',d,i)[0]==pawn]
    mats=[]
    arr=p.u32(g+0x100); cnt=p.u32(g+0x104) or 0
    if arr and cnt<64:
        for i in range(cnt):
            m=p.u32(arr+i*4)
            if m: mats.append(rtti_name(p,p.u32(m)) or '?')
    e154=p.f32(g+0x154)
    rows.append((g,act,cn,offs,mats,e154))
    if act==pawn or offs:
        print(hex(g),hex(act),cn,[hex(o) for o in offs],'e154=%.3g'%e154,[m.replace('.?AU','').replace('MaterialProps@l3d@@','') for m in mats])
pickle.dump(rows,open('nodes.pkl','wb'))
