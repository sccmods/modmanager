from pe import *
# guess function start: walk back for ret/int3 padding followed by a prologue
for a in sys.argv[2:]:
    v=int(a,16); best=[]
    for s in range(v, v-0x3000, -1):
        o=s-BASE
        b=img[o:o+3]
        prev=img[o-1]
        if prev in (0xCC,0xC3) or img[o-3]==0xC2:
            if b[:1]==b'\x55' or b[:2] in (b'\x83\xec',b'\x81\xec',b'\x8b\xff') or b[:1] in (b'\x53',b'\x56',b'\x57',b'\x6a',b'\x51'):
                best.append(s)
                if len(best)>=3: break
    print(a, [hex(x) for x in best])
    r=[x for x in best]
    for x in best[:3]:
        print('  callers', hex(x), len(calls_to(x)), [hex(p) for p in refs(x,False)][:4])
