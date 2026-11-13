import pefile,sys
pe=pefile.PE(sys.argv[1]); 
want={int(x,16) for x in sys.argv[2:]}
for e in pe.DIRECTORY_ENTRY_IMPORT:
    for i in e.imports:
        if i.address in want or not want and False: print(hex(i.address), e.dll.decode(), i.name.decode() if i.name else i.ordinal)
