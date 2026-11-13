from pe import *
for a in sys.argv[2:]:
    a,n=a.split(':') if ':' in a else (a,'16')
    a=int(a,16); print(hex(a), ' '.join(f'{b:02X}' for b in img[a-BASE:a-BASE+int(n)]))
