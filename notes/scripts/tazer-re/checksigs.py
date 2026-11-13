# usage: checksigs.py <plugin.cpp>  - checks every {0xADDR, "HEX", "what"} signature against the exe on disk
import re,struct,sys
exe=open(r"C:/Games/Splinter Cell Conviction/src/system/Conviction_game.exe","rb").read()
pe=struct.unpack_from("<I",exe,0x3c)[0]; ns=struct.unpack_from("<H",exe,pe+6)[0]; osz=struct.unpack_from("<H",exe,pe+20)[0]
secs=[struct.unpack_from("<IIII",exe,pe+24+osz+i*40+8) for i in range(ns)]
def v2f(v):
    for vs,va,rs,ro in secs:
        if 0x400000+va<=v<0x400000+va+rs: return v-0x400000-va+ro
src=open(sys.argv[1]).read()
consts=dict((k,int(v,16)) for k,v in re.findall(r"constexpr DWORD (\w+) = 0x([0-9A-Fa-f]+);",src))
bad=0
for addr,h1,h2,what in re.findall(r'\{(\w+),\s*"([0-9A-F ]+)"\s*(?:"([0-9A-F ]*)")?,\s*"([^"]*)"\}',src):
    hexs=h1+" "+(h2 or "")
    a=consts[addr] if addr in consts else int(addr,16)
    want=bytes.fromhex(hexs); got=exe[v2f(a):v2f(a)+len(want)]
    ok=got==want; bad+=not ok; print("OK " if ok else "BAD", hex(a), what)
u=lambda v: struct.unpack_from("<I",exe,v2f(v))[0]
for vt in (consts["VT_LightObject"],consts["VT_LightFixture"]):
    ok=u(vt+0x64C)==consts["FN_LightEMP"]; bad+=not ok; print("OK " if ok else "BAD","light vt",hex(vt),"+0x64C")
ok=u(consts["VT_GameEngine"]+0x128)==consts["FN_LocalController"] and u(consts["VT_GameEngine"]+0x5C)==consts["FN_Tick"]; bad+=not ok; print("OK " if ok else "BAD","engine vtable")
s=consts.get("SITE_ShotTrace")
if s is None: print("ALL OK" if not bad else f"{bad} BAD"); raise SystemExit
s=s; t=s+5+struct.unpack_from("<i",exe,v2f(s)+1)[0]
ok=exe[v2f(s)]==0xE8 and t==consts["FN_ShotTrace"]; bad+=not ok; print("OK " if ok else "BAD","trace call site ->",hex(t))
print("ALL OK" if not bad else f"{bad} BAD")
