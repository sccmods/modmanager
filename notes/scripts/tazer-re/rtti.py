# usage: rtti.py ClassA [ClassB] -> vtable, base chain; with two classes, slots that differ (first 0x700 bytes)
import struct,sys
exe=open(r"C:/Games/Splinter Cell Conviction/src/system/Conviction_game.exe","rb").read()
pe=struct.unpack_from("<I",exe,0x3c)[0]; ns=struct.unpack_from("<H",exe,pe+6)[0]; osz=struct.unpack_from("<H",exe,pe+20)[0]
secs=[struct.unpack_from("<IIII",exe,pe+24+osz+i*40+8) for i in range(ns)]
def f2v(o):
    for vs,va,rs,ro in secs:
        if ro<=o<ro+rs: return 0x400000+va+o-ro
def v2f(v):
    for vs,va,rs,ro in secs:
        if 0x400000+va<=v<0x400000+va+rs: return v-0x400000-va+ro
def info(cls):
    td=exe.find(b".?AV"+cls.encode()+b"@@\0")-8; tdv=f2v(td); p=-1
    while True:
        p=exe.find(struct.pack("<I",tdv),p+1)
        sig,off,cd=struct.unpack_from("<III",exe,p-12)
        if sig==0 and off==0: break
    col=p-12; colv=f2v(col); vt=f2v(exe.find(struct.pack("<I",colv)))+4
    chd=struct.unpack_from("<I",exe,col+16)[0]; nb,bca=struct.unpack_from("<II",exe,v2f(chd)+8)
    bases=[]
    for i in range(nb):
        bcd=struct.unpack_from("<I",exe,v2f(bca)+i*4)[0]; t=struct.unpack_from("<I",exe,v2f(bcd))[0]
        bases.append(exe[v2f(t)+12:v2f(t)+80].split(b"@@")[0].decode())
    return vt,bases
a=sys.argv[1]; va,ba=info(a); print(a,hex(va)," < ".join(ba[1:]))
if len(sys.argv)>2:
    b=sys.argv[2]; vb,bb=info(b); print(b,hex(vb)," < ".join(bb[1:]))
    for i in range(0x700//4):
        x=struct.unpack_from("<I",exe,v2f(va)+i*4)[0]; y=struct.unpack_from("<I",exe,v2f(vb)+i*4)[0]
        if x!=y: print(f"  +{i*4:#x}: {x:#x}  vs {y:#x}")
