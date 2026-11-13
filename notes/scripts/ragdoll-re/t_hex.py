from pe import *
for a in sys.argv[2:]:
    v,n=(a.split(':')+['24'])[:2]; v=int(v,16); print(hex(v), ' '.join(f'{b:02X}' for b in img[v-BASE:v-BASE+int(n)]))
