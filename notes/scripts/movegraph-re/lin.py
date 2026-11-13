import re,sys,struct
d=open(r"C:\Games\Splinter Cell Conviction\data\Animations\MoveMgrNamed.bin","rb").read()
H=b'\x3a\xde\x68\xb1'
lo=int(sys.argv[1],16); hi=int(sys.argv[2],16)
def lstr(o):
    n=struct.unpack_from('>I',d,o)[0]
    if n>200: return None,o
    return d[o+4:o+4+n].rstrip(b'\0').decode('latin1'),o+4+n
def var_after(o):
    m=re.compile(re.escape(H)+b'\x00\x00\x00\x01(.)\x00\x00\x00(.)',re.S).search(d,o,o+64)
    if not m: return None
    vid=m.group(1)[0]; s,_=lstr(m.start()+9)
    return vid,s,m.start()
pat=re.compile(rb'(MvGr|SyDe|MCEE|CENE|McIF|McIA|McII|MvDf|MvST|MStR)'+re.escape(H))
anim=re.compile(rb'\x00\x00\x00([\x08-\x60])((?:sam|npc|Sam|NPC)_[A-Za-z0-9_]+)')
ev=[]
for m in pat.finditer(d,lo,hi):
    t=m.group(1).decode(); o=m.end()
    if t in('MvGr','SyDe','MvDf','MvST','MStR'):
        # find name: first len-prefixed printable string within 40 bytes
        mm=re.compile(rb'\x00\x00\x00([\x02-\x60])([A-Za-z0-9_ .]+)').search(d,o,o+48)
        ev.append((m.start(),t,mm.group(2).decode() if mm else '?'))
    else:
        v=var_after(o)
        if t in('MCEE','CENE'):
            val=struct.unpack_from('>I',d,o+4)[0]
            ev.append((m.start(),t,f'{v[1] if v else "?"} {"==" if t=="MCEE" else "!="} {val}'))
        elif t=='McIF':
            a,b=struct.unpack_from('>ff',d,o+4)
            ev.append((m.start(),t,f'{v[1] if v else "?"} in [{a:g},{b:g}]'))
        else:
            a,b=struct.unpack_from('>ii',d,o+4)
            ev.append((m.start(),t,f'{v[1] if v else "?"} in [{a},{b}] (int?)'))
for m in anim.finditer(d,lo,hi):
    if len(m.group(2))==m.group(1)[0] or len(m.group(2))+1==m.group(1)[0]:
        ev.append((m.start(),'anim',m.group(2).decode()))
for o,t,s in sorted(ev):
    print(f'{o:08x} {t:5} {s}')
