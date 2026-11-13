import sys,struct,pickle; sys.path.insert(0,'.')
from mem import *
p=P()
def find_engine():
    for a,v in p.scan({struct.pack('<I',0x10B7FEC)}):
        x=p.u32(a+0x19c)
        if x and p.u32(x+0x254): return a
eng=find_engine(); vp=p.u32(eng+0x19c); pc=p.u32(vp+0x254); pawn=p.u32(pc+0x388)
print('engine',hex(eng),'ctrl',hex(pc),'pawn',hex(pawn),'vt',hex(p.u32(pawn)), 'flags64',hex(p.u32(pawn+0x64)),'A3C',hex(p.u32(pawn+0xA3C)))
pickle.dump({'eng':eng,'pc':pc,'pawn':pawn},open('player.pkl','wb'))
