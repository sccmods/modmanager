import sys,struct; sys.path.insert(0,'.')
from mem import *; from rtti import *
def desc(p,v):
    if not (0x10000<v<0x7fff0000): return ''
    vv=p.u32(v); n=''
    if vv: n=rtti_name(p,vv) or ''
    if not n:
        n2=rtti_name(p,v)
        if n2: return '(vtable '+n2+')'
    return n
def dump(p,a,n,step=4):
    d=p.read(a,n)
    for i in range(0,n,4):
        v=struct.unpack_from('<I',d,i)[0]; f=struct.unpack_from('<f',d,i)[0]
        print(f"+{i:03x} {v:08x} {f:.4g} {desc(p,v)}")
