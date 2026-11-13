from pe import *
vt=int(sys.argv[2],16); n=int(sys.argv[3])
for i in range(n):
    print(hex(4*i), hex(u32(vt+4*i)))
