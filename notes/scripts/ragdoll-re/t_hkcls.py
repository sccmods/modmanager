from pe import *
# find hkClassMember rows (stride 20) whose name == arg, print the whole contiguous table with offsets
def nm(a):
    if not (BASE<=a<BASE+len(img)-1): return None
    try: s=cstr(a,60)
    except: return None
    return s if re.fullmatch(r'[A-Za-z_][A-Za-z0-9_]*',s) else None
for want in sys.argv[2:]:
    for m in re.finditer(re.escape(want.encode())+b'\0', img):
        if img[m.start()-1]!=0: continue
        s=m.start()+BASE
        for r in refs(s, code_only=False):
            if T0<=r<T1: continue
            st=r
            while nm(u32(st-20)): st-=20
            rows=[]; e=st
            while nm(u32(e)):
                rows.append(f"{nm(u32(e))}:t{img[e-BASE+12]}@{struct.unpack_from('<H',img,e-BASE+18)[0]:#x}"); e+=20
            if any(x.split(':')[0]==want for x in rows) and len(rows)<40 and not all(x.endswith('@0x0') for x in rows[1:]):
                print(want, hex(st), rows)
