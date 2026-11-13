from pe import *
import sys
for s in sys.argv[2:]:
    for a in find_bytes(s.encode())[:12]: print(repr(s), hex(a), repr(bytes(img[a-BASE-24:a-BASE+28])))
