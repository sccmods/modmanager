import sys, os; sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'smartai-re'))
from pe import *
# all direct calls to 0x586161 and to PostEvent 0x5121e3; show preceding 0x60 bytes of disasm with immediates
targets={0x586161:'broadcast',0x5121e3:'PostEvent'}
t=bytes(img[T0-BASE:T1-BASE])
for i in range(len(t)-5):
    if t[i]==0xE8:
        a=T0+i; d=struct.unpack_from('<i',t,i+1)[0]; tg=(a+5+d)&0xffffffff
        if tg in targets:
            # find imm 0x14 within previous 0x80 bytes
            s=a-0x80
            ins=list(md.disasm(bytes(img[s-BASE:a-BASE]),s))
            imms=[j for j in ins if re.search(r'\b0x14\b',j.op_str) and j.mnemonic in('mov','push') and ('dword' in j.op_str or j.mnemonic=='push')]
            if imms: print(hex(a),targets[tg],[f'{hex(j.address)} {j.mnemonic} {j.op_str}' for j in imms])
