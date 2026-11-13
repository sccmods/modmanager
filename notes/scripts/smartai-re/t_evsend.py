from pe import *
import re
# find "mov dword [x], IMM" with IMM = event id, followed within 120 bytes by a call to PostEvent 0x5121E3
ev=int(sys.argv[2],16)
imm=struct.pack('<I',ev)
t=img[T0-BASE:T1-BASE]
for m in re.finditer(re.escape(imm),t):
    a=T0+m.start()
    # instruction must end with the imm: look back up to 8 bytes for a valid mov
    for k in range(2,9):
        s=a-k
        ins=list(md.disasm(bytes(img[s-BASE:s-BASE+16]),s,count=1))
        if ins and ins[0].address+ins[0].size==a+4 and ins[0].mnemonic in('mov','push'):
            code=bytes(img[a+4-BASE:a+4-BASE+400])
            for j in md.disasm(code,a+4):
                if j.mnemonic=='call' and j.op_str.startswith('0x'):
                    if int(j.op_str,16)==0x5121e3:
                        print(hex(s),ins[0].mnemonic,ins[0].op_str,'-> PostEvent at',hex(j.address))
                        break
            break
