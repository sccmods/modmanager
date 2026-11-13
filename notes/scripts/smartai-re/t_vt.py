from pe import *
vt=int(sys.argv[2],16)
for s in sys.argv[3:]:
    s=int(s,16); print(hex(s), hex(u32(vt+s)))
