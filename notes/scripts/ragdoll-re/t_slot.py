from pe import *
slot=int(sys.argv[2],16)
for a in sys.argv[3:]:
    vt=int(a,16); print(hex(vt), '+',hex(slot), '=', hex(u32(vt+slot)))
