import pefile,ctypes,re,struct,sys
pe=pefile.PE(sys.argv[1],fast_load=True); d=bytes(pe.__data__)
comp=ctypes.WinDLL('d3dcompiler_47.dll')
D=comp.D3DDisassemble; D.argtypes=[ctypes.c_void_p,ctypes.c_size_t,ctypes.c_uint,ctypes.c_char_p,ctypes.POINTER(ctypes.c_void_p)]
want=sys.argv[2].encode(); count=0; maxn=int(sys.argv[3])
for m in re.finditer(b'\x00\x03\xff\xff\xfe\xff..CTAB',d,re.S):
    o=m.start()
    # end token
    e=o
    while True:
        e=d.find(b'\xff\xff\x00\x00',e+4)
        if (e-o)%4==0: break
    blob=d[o:e+4]
    if want not in blob: continue
    buf=ctypes.create_string_buffer(blob,len(blob)); out=ctypes.c_void_p()
    hr=D(buf,len(blob),0,None,ctypes.byref(out))
    if hr!=0: print('hr',hex(hr&0xffffffff)); continue
    vt=ctypes.cast(ctypes.cast(out,ctypes.POINTER(ctypes.c_void_p))[0],ctypes.POINTER(ctypes.c_void_p))
    getptr=ctypes.WINFUNCTYPE(ctypes.c_void_p,ctypes.c_void_p)(vt[3]); getsz=ctypes.WINFUNCTYPE(ctypes.c_size_t,ctypes.c_void_p)(vt[4])
    txt=ctypes.string_at(getptr(out),getsz(out)).decode('latin1')
    print('#### shader @file',hex(o)); print(txt); count+=1
    if count>=maxn: break
