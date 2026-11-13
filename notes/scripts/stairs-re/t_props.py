from pe import *
# Walk a serializer function: print each "push <string>" with the nearest preceding "lea reg,[esi+off]"
a=int(sys.argv[2],16); end=int(sys.argv[3],16)
last_lea=None; lastsz=None
for i in md.disasm(bytes(img[a-BASE:end-BASE]),a):
    if i.mnemonic=='lea' and '[' in i.op_str:
        last_lea=i.op_str.split(',',1)[1].strip()
    if i.mnemonic=='push' and i.op_str.startswith('0x'):
        v=int(i.op_str,16)
        if v<0x100: lastsz=v; continue
        try:
            s=cstr(v,80)
            if s and all(32<=ord(c)<127 for c in s) and len(s)>2:
                print(hex(i.address), last_lea, 'sz',lastsz, s)
        except Exception: pass
    if i.mnemonic=='call':
        pass
