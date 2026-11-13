from pe import *
for a in sys.argv[2:]:
    s=int(a,16); n=0
    for i in md.disasm(bytes(img[s-BASE:s-BASE+0x1200]),s):
        if i.mnemonic=='ret': print(hex(s), 'ret', i.op_str, '@', hex(i.address)); break
