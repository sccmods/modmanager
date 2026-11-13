from pe import *
for a in sys.argv[2:]:
    v=int(a,16)
    try: print(hex(v), 'W:',wstr(v,100))
    except Exception as e: print(hex(v),e)
    try: print(hex(v), 'A:',cstr(v,100))
    except Exception as e: pass
