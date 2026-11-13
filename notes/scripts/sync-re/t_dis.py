from pe import *
a=int(sys.argv[2],16); n=int(sys.argv[3]) if len(sys.argv)>3 else 40
for i in md.disasm(bytes(img[a-BASE:a-BASE+n*8]),a):
    print(hex(i.address),i.mnemonic,i.op_str); n-=1
    if n<=0: break
