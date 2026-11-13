import sys; sys.path.insert(0,'.')
from pe import *
import struct
def vtables(cls):
    out=[]
    for tdname in find_bytes(cls.encode()+b"\0"):
        td=tdname-8
        for col_ref in find_bytes(struct.pack("<I",td)):
            col=col_ref-12
            if u32(col)!=0: continue
            for vt_ref in find_bytes(struct.pack("<I",col)):
                out.append(vt_ref+4)
    return out

def hierarchy(cls):
    for tdname in find_bytes(cls.encode()+b"\0"):
        td=tdname-8
        for col_ref in find_bytes(struct.pack("<I",td)):
            col=col_ref-12
            if u32(col)!=0: continue
            chd=u32(col+16)
            n=u32(chd+8); arr=u32(chd+12)
            names=[]
            for i in range(n):
                bcd=u32(arr+4*i)
                names.append(cstr(u32(bcd)+8))
            return names
