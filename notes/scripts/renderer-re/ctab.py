import pefile,struct,sys,re
pe=pefile.PE(sys.argv[1],fast_load=True); d=pe.__data__
# find CTAB chunks
for m in re.finditer(b'CTAB',d):
    o=m.start()+4
    try:
        size,creator,ver,nconst,cinfo,flags,target=struct.unpack_from('<7I',d,o)
        if nconst>200: continue
        names=[]
        for k in range(nconst):
            nm,regset,regidx,regcnt,res,tinfo,dflt=struct.unpack_from('<IHHHHII',d,o+cinfo+k*20)
            n=d[o+nm:d.index(b'\0',o+nm)].decode('latin1')
            names.append((n,regset,regidx,regcnt))
        tg=d[o+target:d.index(b'\0',o+target)].decode('latin1')
        if any(sys.argv[2] in n for n,*_ in names): print(hex(m.start()),tg,names)
    except Exception as e: pass
