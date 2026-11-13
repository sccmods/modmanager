from pe import *
t=img[T0-BASE:T1-BASE]
for m in re.finditer(rb'\xff[\x90-\x97]\x10\x01\x00\x00|\xff\x50\x10', t):
    if m.group()[1:2]==b'\x50': continue
    c=T0+m.start()
    pre=img[c-BASE-0x40:c-BASE]
    if b'\x9c\x02\x00\x00' not in pre: continue
    ins=list(md.disasm(bytes(img[c-BASE-0x28:c-BASE+6]),c-0x28))
    s=' | '.join(f'{i.mnemonic} {i.op_str}' for i in ins[-7:])
    print(hex(c), '@', hex(containing(c)), ':', s)
