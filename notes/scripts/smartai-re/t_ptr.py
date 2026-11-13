from pe import *
for a in sys.argv[2:]:
    a=int(a,16); print(hex(a), [hex(x) for x in refs(a,code_only=False)][:12])
