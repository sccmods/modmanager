from pe import *
import pickle
m=pickle.load(open('../nokill-re/vtmap.pkl','rb'))
for vt,n,nm,off in m:
    if any(s in nm for s in sys.argv[2:]): print(nm,hex(vt),n,off)
