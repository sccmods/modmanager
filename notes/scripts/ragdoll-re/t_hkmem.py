from pe import *
# hkClassMember (Havok 4.x): name, class, enum, u8 type, u8 subtype, u16 carray, u16 flags, u16 offset  => 20 bytes
def safe(a):
    try: return cstr(a,60) if BASE<=a<BASE+len(img) else '?'
    except: return '?'
for nm in sys.argv[2:]:
    sv=[m.start()+BASE for m in re.finditer(re.escape(nm.encode())+b'\0', img) if img[m.start()-1]==0]
    for s in sv:
        for r in refs(s, code_only=False):
            if T0<=r<T1: continue
            print('==',nm,'ref',hex(r))
            for stride in (20,24):
                # walk back to table start
                a=r
                rows=[]
                for k in range(-12,13):
                    e=a+k*stride
                    n=u32(e)
                    nmx=safe(n)
                    if nmx=='?' or not re.fullmatch(r'[A-Za-z_][A-Za-z0-9_]*',nmx or ''): continue
                    t=img[e-BASE+12]; off=struct.unpack_from('<H',img,e-BASE+18)[0]
                    rows.append(f'{nmx}:type{t}@{off:#x}')
                print(' stride',stride,rows)
