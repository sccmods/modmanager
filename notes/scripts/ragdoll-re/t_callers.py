from pe import *
for a in sys.argv[2:]:
    t=int(a,16); cs=calls_to(t)
    print(hex(t), len(cs), [hex(c)+'@'+hex(containing(c) or 0) for c in cs][:30])
