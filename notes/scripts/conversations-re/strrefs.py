import sys
from pe import *
for s in sys.argv[1:]:
    for enc in (s.encode(), s.encode('utf-16-le')):
        for va in find_bytes(enc):
            # back up to string start
            o = va - BASE
            w = enc != s.encode()
            st = va
            if not w:
                while img[st-BASE-1] != 0: st -= 1
            else:
                while struct.unpack_from('<H', img, st-BASE-2)[0] != 0: st -= 2
            full = wstr(st) if w else cstr(st)
            rs = refs(st)
            print(f"{st:#x} {'W' if w else 'A'} {full[:90]!r}")
            for r in rs:
                print(f"     ref {r:#x} in fn {containing(r):#x}")
