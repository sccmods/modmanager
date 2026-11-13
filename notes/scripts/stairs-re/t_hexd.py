from pe import *
a=int(sys.argv[2],16); n=int(sys.argv[3])
print(hex(a), ' '.join('%02X'%b for b in img[a-BASE:a-BASE+n]))
