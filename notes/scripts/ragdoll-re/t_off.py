from pe import *
off=int(sys.argv[2],16)
ob=struct.pack('<I',off)
t=img[T0-BASE:T1-BASE]
seen=set()
for m in re.finditer(re.escape(ob), t):
    c=T0+m.start()
    for back in range(2,8):
        s=c-back
        try: i=next(md.disasm(bytes(img[s-BASE:s-BASE+15]),s))
        except StopIteration: continue
        if i.address+i.size>c+3 and hex(off) in i.op_str and s not in seen:
            seen.add(s); print(hex(s),'@',hex(containing(s) or 0), i.mnemonic, i.op_str); break
