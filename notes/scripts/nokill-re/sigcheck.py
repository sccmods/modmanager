import sys, re as R; sys.path.insert(0, sys.argv[1])
from pe import *
src=open(sys.argv[2]).read()
for name,slot,fn,sig in R.findall(r'\{"(\w+)", (0x[0-9A-F]+), (0x[0-9A-F]+), "([0-9A-F ]+)"', src):
    fn=int(fn,16); slot=int(slot,16); b=bytes.fromhex(sig)
    print(name, 'sig', img[fn-BASE:fn-BASE+len(b)]==b, 'slot', u32(0x10A9A9C+slot)==fn)
