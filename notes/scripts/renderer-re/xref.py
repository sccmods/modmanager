import pefile, sys, struct, re
path=sys.argv[1]; pe=pefile.PE(path, fast_load=True)
base=pe.OPTIONAL_HEADER.ImageBase
data=pe.__data__
def off2va(o):
    for s in pe.sections:
        if s.PointerToRawData<=o<s.PointerToRawData+s.SizeOfRawData: return base+s.VirtualAddress+o-s.PointerToRawData
def va2off(v):
    return pe.get_offset_from_rva(v-base)
for name in sys.argv[2:]:
    for enc in ('ascii','utf-16le'):
        pat=name.encode(enc)+ (b'\0' if enc=='ascii' else b'\0\0')
        for m in re.finditer(re.escape(pat), data):
            # require preceding nul
            o=m.start()
            va=off2va(o)
            refs=[off2va(r.start()) for r in re.finditer(re.escape(struct.pack('<I',va)), data)]
            print(name,enc,hex(va),'refs',[hex(r) for r in refs if r])
