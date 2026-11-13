from pe import *
pe.parse_data_directories()
for d in pe.DIRECTORY_ENTRY_IMPORT:
    n=d.dll.decode().lower()
    if any(s in n for s in sys.argv[2:]):
        print(n, [(i.name.decode() if i.name else 'ord%d'%i.ordinal, hex(i.address)) for i in d.imports])
