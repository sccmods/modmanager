import sys, os; sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'smartai-re'))
from pe import *
a=int(sys.argv[1],16); n=int(sys.argv[2],16)
for j in md.disasm(bytes(img[a-BASE:a-BASE+n]),a): print(hex(j.address),j.mnemonic,j.op_str)
