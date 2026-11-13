from pe import *
vt=int(sys.argv[2],16); tgt=int(sys.argv[3],16)
for i in range(0,0x1000,4):
    if u32(vt+i)==tgt: print('slot',hex(i))
