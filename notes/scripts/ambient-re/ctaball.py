import pefile,sys,re,struct,collections
pe=pefile.PE(sys.argv[1],fast_load=True);d=bytes(pe.__data__)
out=[]
for m in re.finditer(b'CTAB',d):
    o=m.start()+4
    try:
        size,creator,ver,nconst,cinfo,flags,target=struct.unpack_from('<7I',d,o)
        if nconst>400: continue
        names=[]
        for k in range(nconst):
            nm,regset,regidx,regcnt,res,tinfo,dflt=struct.unpack_from('<IHHHHII',d,o+cinfo+k*20)
            n=d[o+nm:d.index(b'\0',o+nm)].decode('latin1')
            names.append((n,'bifs'[regset] if regset<4 else 's',regidx,regcnt))
        # find version token: search back up to 16 bytes for ver
        st=m.start()-8
        tok=struct.unpack_from('<I',d,st)[0]
        kind='ps' if (tok>>16)==0xffff else ('vs' if (tok>>16)==0xfffe else '?')
        out.append((m.start(),hex(ver),names))
    except Exception as e: pass
import pickle;pickle.dump(out,open('ctabs.pkl','wb'))
c=collections.Counter(n for _,_,ns in out for n,*_ in ns)
for n,k in sorted(c.items()):
    if re.search(sys.argv[2] if len(sys.argv)>2 else 'Amb|SH|Light|Env|Omni|Spot|Diff|Shadow',n): print(k,n)
