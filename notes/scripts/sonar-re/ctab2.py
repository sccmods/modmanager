import pefile,sys,re,struct
pe=pefile.PE(sys.argv[1],fast_load=True);d=bytes(pe.__data__);base=pe.OPTIONAL_HEADER.ImageBase
want=sys.argv[2]
for m in re.finditer(b'CTAB',d):
    o=m.start()+4
    try:
        size,creator,ver,nconst,cinfo,flags,target=struct.unpack_from('<7I',d,o)
        if nconst>300: continue
        names=[]
        for k in range(nconst):
            nm,regset,regidx,regcnt,res,tinfo,dflt=struct.unpack_from('<IHHHHII',d,o+cinfo+k*20)
            n=d[o+nm:d.index(b'\0',o+nm)].decode('latin1')
            names.append(f"{n}:{'bif s'[regset] if regset<5 else regset}{regidx}" + (f"x{regcnt}" if regcnt>1 else ''))
        if any(want==x.split(':')[0] for x in names):
            # shader start: version token before CTAB comment: search back for ffff0x00/fffe0x00
            print(hex(m.start()), ' '.join(names))
    except Exception as e: print('err',hex(m.start()),e)
