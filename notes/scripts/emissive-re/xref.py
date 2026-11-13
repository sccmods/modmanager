import pefile,sys,struct
pe=pefile.PE(sys.argv[1],fast_load=True);base=pe.OPTIONAL_HEADER.ImageBase
for s in pe.sections:
    if not s.Characteristics & 0x20000000: continue
    d=s.get_data();lo=base+s.VirtualAddress
    for t in sys.argv[2:]:
        t=int(t,16)
        for i in range(len(d)-5):
            if d[i] in (0xE8,0xE9) and lo+i+5+struct.unpack_from('<i',d,i+1)[0]==t: print(hex(t),'<-',hex(lo+i),'call' if d[i]==0xE8 else 'jmp')
        # also dword refs (vtables)
    pass
for s in pe.sections:
    d=s.get_data();lo=base+s.VirtualAddress
    for t in sys.argv[2:]:
        tb=struct.pack('<I',int(t,16));i=d.find(tb)
        while i>=0:
            print(t,'<- data',hex(lo+i),s.Name.rstrip(b'\0')); i=d.find(tb,i+1)
