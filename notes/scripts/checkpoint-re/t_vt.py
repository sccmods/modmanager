from pe import *
vt=int(sys.argv[2],16)
for s in sys.argv[3:]:
    o=int(s,16); print(hex(o), hex(u32(vt+o)))
