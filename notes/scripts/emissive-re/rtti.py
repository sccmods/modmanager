import struct
def rtti_name(p,vt):
    if not vt: return None
    col=p.u32(vt-4)
    if not col: return None
    td=p.u32(col+12)
    if not td: return None
    n=p.read(td+8,80)
    if not n or not n.startswith(b'.?A'): return None
    return n.split(b'\0')[0].decode('latin1')
def owner_obj(p,a,back=0x1000):
    d=p.read(a-back,back+4)
    if not d: return None,None
    for off in range(back,-1,-4):
        v=struct.unpack_from('<I',d,off)[0]
        if 0x400000<=v<0x1400000 or 0x10000000<=v<0x10100000 or 0x14000000<=v<0x14200000:
            n=rtti_name(p,v)
            if n: return a-back+off,n
    return None,None
