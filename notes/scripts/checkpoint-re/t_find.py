from pe import *
import struct
for a in sys.argv[2:]:
    v=int(a,16); b=struct.pack('<I',v); i=img.find(b)
    while i>=0:
        print(hex(v),'at',hex(BASE+i)); i=img.find(b,i+1)
