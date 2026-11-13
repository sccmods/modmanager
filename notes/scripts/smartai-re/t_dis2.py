from pe import *
import sys
a=int(sys.argv[2],16); n=int(sys.argv[3]) if len(sys.argv)>3 else 40
for i in md.disasm(bytes(img[a-BASE:a-BASE+n*8]),a,count=n):
    print(hex(i.address), i.mnemonic, i.op_str)
