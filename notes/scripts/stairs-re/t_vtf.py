from pe import *
import pickle
m=pickle.load(open('../nokill-re/vtmap.pkl','rb'))
fs=set(int(a,16) for a in sys.argv[2:])
for vt,n,nm,off in m:
    for i in range(n):
        if u32(vt+4*i) in fs: print(nm,hex(vt),'slot',hex(4*i),hex(u32(vt+4*i)))
