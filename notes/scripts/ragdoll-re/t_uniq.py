import sys; sys.argv=[sys.argv[0]]+sys.argv[1:]
exec(open('vtmap.py').read().split('if __name__')[0])
vts=build()
from collections import Counter
cnt=Counter()
for vt,n,name,off in vts:
    for k in range(n): cnt[u32(vt+4*k)]+=1
for a in sys.argv[1:]:
    vt=int(a,16)
    n=next(x[1] for x in vts if x[0]==vt)
    print('vt',a)
    for k in range(n):
        f=u32(vt+4*k)
        if cnt[f]<=3: print(f'  +{k*4:X} {f:08X} shared={cnt[f]}')
