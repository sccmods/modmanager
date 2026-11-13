from pe import *
import pickle
m=pickle.load(open('../nokill-re/vtmap.pkl','rb'))
sub=sys.argv[2]; slot=int(sys.argv[3],16)
for vt,n,nm,off in m:
    if sub.lower() in nm.lower() and off==0 and n*4>slot:
        print(nm, hex(vt), n, hex(u32(vt+slot)))
