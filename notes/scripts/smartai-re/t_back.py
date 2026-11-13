from pe import *
import sys
# find an aligned start before target by trying offsets so that disasm lands exactly on target
tgt=int(sys.argv[2],16); back=int(sys.argv[3])
for off in range(back, back+40):
    s=tgt-off
    ins=list(md.disasm(bytes(img[s-BASE:s-BASE+off+16]),s))
    if any(i.address==tgt for i in ins):
        for i in ins:
            if i.address>tgt: break
            print(hex(i.address), i.mnemonic, i.op_str)
        break
