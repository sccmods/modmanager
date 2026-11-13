import sys; sys.path.insert(0,'.')
from pe import *
import re
seen={}
kws=sys.argv[1:]
for enc in ("ascii","utf-16-le"):
    for kw in kws:
        pat=re.escape(kw.encode(enc))
        for m in re.finditer(pat,img):
            if enc=="ascii":
                s=m.start()
                while s>0 and 32<=img[s-1]<127: s-=1
                e=m.end()
                while e<len(img) and 32<=img[e]<127: e+=1
                st=img[s:e].decode()
            else:
                s=m.start()
                while s>1 and 32<=img[s-2]<127 and img[s-1]==0: s-=2
                e=m.end()
                while e+1<len(img) and 32<=img[e]<127 and img[e+1]==0: e+=2
                st="W:"+img[s:e].decode('utf-16-le')
            seen.setdefault(st,BASE+s)
for st,va in sorted(seen.items(), key=lambda t:t[1]):
    if len(st)<140:
        r=refs(va)
        print(f"{va:08X} {st}   refs={' '.join('%X'%x for x in r[:6])}")
