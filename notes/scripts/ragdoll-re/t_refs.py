from pe import *
for a in sys.argv[2:]:
    v=int(a,16)
    r=refs(v, code_only=False)
    print(hex(v), [hex(x)+('@'+hex(containing(x)) if T0<=x<T1 else '') for x in r][:20])
