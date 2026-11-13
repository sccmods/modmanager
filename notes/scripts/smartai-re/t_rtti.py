from pe import *
r=rtti_vtables(sys.argv[2])
for k,v in sorted(r.items()): print(k,[(hex(a),o) for a,o in v])
