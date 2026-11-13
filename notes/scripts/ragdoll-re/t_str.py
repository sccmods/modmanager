from pe import *
import re
seen=set()
pats=sys.argv[2:]
for p in pats:
    for m in re.finditer(rb'[ -~]*'+p.encode()+rb'[ -~]*', img, re.I):
        s=m.group()
        if s in seen: continue
        seen.add(s); print(hex(BASE+m.start()), s[:100])
    w=b''.join(bytes([c])+b'\0' for c in p.encode())
    for m in re.finditer(rb'(?:[ -~]\x00){0,50}'+re.escape(w)+rb'(?:[ -~]\x00){0,50}', img, re.I):
        print('W',hex(BASE+m.start()), m.group().decode('utf-16le'))
