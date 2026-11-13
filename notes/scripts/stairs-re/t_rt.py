from pe import *
for nm,l in rtti_vtables(sys.argv[2]).items():
    for vt,off in l: print(nm,hex(vt),'off',off)
