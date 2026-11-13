from pe import *
for a in sys.argv[2:]:
    v=int(a,16)
    for r in refs(v):
        f=containing(r)
        print(hex(v),'ref at',hex(r),'func',hex(f) if f else None)
