from pe import *
for a in sys.argv[2:]:
    va,n=a.split(':'); va=int(va,16); n=int(n)
    print(hex(va), ' '.join('%02X'%b for b in img[va-BASE:va-BASE+n]))
