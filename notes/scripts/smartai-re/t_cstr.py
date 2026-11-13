from pe import *
for a in sys.argv[2:]:
    a=int(a,16); o=a-BASE; e=img.index(b'\0',o); print(hex(a), img[o:e].decode('latin1'), [hex(x) for x in refs(a,code_only=False)][:8])
