from pe import *
def colname(p):
    try:
        if u32(p)!=0: return None
        td=u32(p+12)
        n=cstr(td+8)
        return n if n.startswith('.?AV') else None
    except Exception: return None
for a in sys.argv[2:]:
    a=int(a,16); x=a
    while x>a-0x2000:
        n=colname(u32(x-4))
        if n: print(hex(a),'in vtable',hex(x),n,'slot',hex(a-x)); break
        x-=4
