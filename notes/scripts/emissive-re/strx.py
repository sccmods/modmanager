import pefile,sys,struct,re
pe=pefile.PE(sys.argv[1]);base=pe.OPTIONAL_HEADER.ImageBase
img=pe.get_memory_mapped_image()
for s in sys.argv[2:]:
    for m in re.finditer(re.escape(s.encode())+b'\0',img):
        va=base+m.start()
        if img[m.start()-1]!=0: continue
        refs=[base+i.start() for i in re.finditer(re.escape(struct.pack('<I',va)),img)]
        print(s,hex(va-base),'refs:',[hex(r-base) for r in refs][:12])
