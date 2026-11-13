from pe import *
off=int(sys.argv[2],16)
ob=struct.pack('<I',off)
t=img[T0-BASE:T1-BASE]
for m in re.finditer(rb'\xff[\x90-\x93\x95-\x97]'+re.escape(ob), t):
    c=T0+m.start()
    ins=list(md.disasm(bytes(img[c-BASE-0x20:c-BASE+6]),c-0x20))
    if not ins or ins[-1].address!=c: 
        ins=list(md.disasm(bytes(img[c-BASE-0x1f:c-BASE+6]),c-0x1f))
    s=' | '.join(f'{i.mnemonic} {i.op_str}' for i in ins[-5:])
    print(hex(c), '@', hex(containing(c) or 0), ':', s)
