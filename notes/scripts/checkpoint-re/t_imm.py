from pe import *
lo=int(sys.argv[2],16); hi=int(sys.argv[3],16); pat=sys.argv[4]
for i in md.disasm(bytes(img[lo-BASE:hi-BASE]),lo):
    if pat in (i.mnemonic+' '+i.op_str): print(hex(i.address),i.mnemonic,i.op_str,'func',hex(containing(i.address) or 0))
