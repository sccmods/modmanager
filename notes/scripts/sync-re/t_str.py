from pe import *
import re
pat=sys.argv[2].encode()
for m in re.finditer(pat, img, re.I):
    a=BASE+m.start()
    # ascii string start
    s=a
    while s>BASE and 32<=img[s-1-BASE]<127: s-=1
    print('A',hex(s),cstr(s,120), len(refs(s)),'refs')
wp=b''.join(bytes([c,0]) for c in pat)
for m in re.finditer(re.escape(wp), img, re.I):
    a=BASE+m.start()
    s=a
    while s>BASE+1 and 32<=img[s-2-BASE]<127 and img[s-1-BASE]==0: s-=2
    print('W',hex(s),wstr(s,120), len(refs(s)),'refs')
