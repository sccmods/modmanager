import re,sys,struct
d=open(r"C:\Games\Splinter Cell Conviction\data\Animations\MoveMgrNamed.bin","rb").read()
pat=sys.argv[1].encode(); ctx=int(sys.argv[2]) if len(sys.argv)>2 else 96
hits=[m.start() for m in re.finditer(re.escape(pat),d)]
print(len(hits),'hits')
for h in hits[:int(sys.argv[3]) if len(sys.argv)>3 else 6]:
    s=max(0,h-ctx); e=h+len(pat)+ctx
    seg=d[s:e]
    out=[]
    for i in range(0,len(seg),16):
        b=seg[i:i+16]
        out.append(f'{s+i:08x} '+b.hex(' ')+'  '+''.join(chr(c) if 32<=c<127 else '.' for c in b))
    print('\n'.join(out)); print('--')
