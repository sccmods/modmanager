import pefile,ctypes,re,struct,sys,os
pe=pefile.PE(sys.argv[1],fast_load=True); d=bytes(pe.__data__)
outdir=sys.argv[2]; os.makedirs(outdir,exist_ok=True)
comp=ctypes.WinDLL('d3dcompiler_47.dll')
D=comp.D3DDisassemble; D.argtypes=[ctypes.c_void_p,ctypes.c_size_t,ctypes.c_uint,ctypes.c_char_p,ctypes.POINTER(ctypes.c_void_p)]
n=0
for m in re.finditer(b'\x00\x03[\xfe\xff]\xff\xfe\xff..CTAB',d,re.S):
    o=m.start(); e=o
    while True:
        e=d.find(b'\xff\xff\x00\x00',e+4)
        if (e-o)%4==0: break
    blob=d[o:e+4]
    buf=ctypes.create_string_buffer(blob,len(blob)); out=ctypes.c_void_p()
    if D(buf,len(blob),0,None,ctypes.byref(out))!=0: continue
    vt=ctypes.cast(ctypes.cast(out,ctypes.POINTER(ctypes.c_void_p))[0],ctypes.POINTER(ctypes.c_void_p))
    gp=ctypes.WINFUNCTYPE(ctypes.c_void_p,ctypes.c_void_p)(vt[3]); gs=ctypes.WINFUNCTYPE(ctypes.c_size_t,ctypes.c_void_p)(vt[4])
    txt=ctypes.string_at(gp(out),gs(out)).decode('latin1')
    kind='ps' if blob[2]==0xff else 'vs'
    open(f'{outdir}/{kind}_{o:06x}.txt','w').write(txt); n+=1
print(n)
