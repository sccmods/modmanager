from pe import *
import sys
for s in sys.argv[2:]:
    for enc in (s.encode(), s.encode('utf-16-le')):
        for a in find_bytes(enc): print(repr(s), 'wide' if len(enc)>len(s) else 'ascii', hex(a))
