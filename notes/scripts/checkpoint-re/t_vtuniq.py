from pe import *
import pickle, collections
m=pickle.load(open('../nokill-re/vtmap.pkl','rb'))
cnt=collections.Counter()
for vt,n,nm,off in m:
    for i in range(n): cnt[u32(vt+4*i)]+=1
vt=int(sys.argv[2],16); n=int(sys.argv[3])
for i in range(n):
    f=u32(vt+4*i)
    if cnt[f]<=int(sys.argv[4]) : print(hex(4*i),hex(f),cnt[f])
