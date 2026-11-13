import pefile,sys,re
pe=pefile.PE(sys.argv[1]); pat=re.compile(sys.argv[2],re.I)
for e in pe.DIRECTORY_ENTRY_EXPORT.symbols:
    n=(e.name or b'').decode()
    if pat.search(n): print(hex(pe.OPTIONAL_HEADER.ImageBase+e.address), n)
