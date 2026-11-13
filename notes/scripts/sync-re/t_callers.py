from pe import *
for a in sys.argv[2:]:
    t=int(a,16); cs=calls_to(t)
    print(len(cs),'callers of',hex(t))
    for c in cs:
        f=containing(c); print('  ',hex(c),'in',hex(f) if f else None)
    for r in refs(t,False): print('  ptr at',hex(r))
