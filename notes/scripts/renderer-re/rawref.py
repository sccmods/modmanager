import pefile,sys,struct,re
pe=pefile.PE(sys.argv[1],fast_load=True); base=pe.OPTIONAL_HEADER.ImageBase; d=pe.__data__
def off2va(o):
    for s in pe.sections:
        if s.PointerToRawData<=o<s.PointerToRawData+s.SizeOfRawData: return base+s.VirtualAddress+o-s.PointerToRawData
for a in sys.argv[2:]:
    v=int(a,16); print(a,[hex(off2va(m.start())) for m in re.finditer(re.escape(struct.pack('<I',v)),d)][:40])
