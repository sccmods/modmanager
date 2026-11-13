from pe import *
v=int(sys.argv[2],16)
for r in refs(v):
    for back in range(1,8):
        a=r-back
        ins=list(md.disasm(bytes(img[a-BASE:a-BASE+16]),a,1))
        if ins and ins[0].address+ins[0].size>r and ('[0x%x]'%v) in ins[0].op_str:
            print(hex(ins[0].address),ins[0].mnemonic,ins[0].op_str,'func',hex(containing(ins[0].address) or 0)); break
