from pe import *
# vtable -> class name via COL at vt-4
for a in sys.argv[2:]:
    vt=int(a,16); col=u32(vt-4)
    try: td=u32(col+12); print(hex(vt), cstr(td+8))
    except Exception as e: print(hex(vt),'?',e)
