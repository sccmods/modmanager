from pe import *
for a in sys.argv[2:]:
    tg=int(a,16); cs=calls_to(tg)
    print(hex(tg),len(cs),' '.join(hex(c) for c in cs))
