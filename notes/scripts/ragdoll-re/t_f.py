from pe import *
for a in sys.argv[2:]:
    v=int(a,16); print(hex(v), struct.unpack_from('<f',img,v-BASE)[0], hex(u32(v)))
