import struct,sys
exe=open(r"C:/Games/Splinter Cell Conviction/src/system/Conviction_game.exe","rb").read()
pe=struct.unpack_from("<I",exe,0x3c)[0]; ns=struct.unpack_from("<H",exe,pe+6)[0]; osz=struct.unpack_from("<H",exe,pe+20)[0]
secs=[struct.unpack_from("<IIII",exe,pe+24+osz+i*40+8) for i in range(ns)]
def v2f(v):
    for vs,va,rs,ro in secs:
        if 0x400000+va<=v<0x400000+va+rs: return v-0x400000-va+ro
a=int(sys.argv[1],16); n=int(sys.argv[2]) if len(sys.argv)>2 else 96
b=exe[v2f(a):v2f(a)+n]
for i in range(0,n,16): print(hex(a+i), b[i:i+16].hex(" "))
