from pe import *
off=0xc02be0
for s in pe.sections:
    if s.PointerToRawData<=off<s.PointerToRawData+s.SizeOfRawData:
        va=BASE+s.VirtualAddress+off-s.PointerToRawData
o=va-BASE
while img[o-1]!=0: o-=1
st=BASE+o; print(hex(st), cstr(st))
r=refs(st,code_only=False); print([hex(x) for x in r][:5])
