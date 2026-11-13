import sys
x=open(sys.argv[1],'rb').read()               # plaintext Uncompressed.umd
y=bytes(c^0xB7 for c in open(sys.argv[2],'rb').read())
print(len(x),len(y))
n=min(len(x),len(y)); i=0; out=[]
while i<n:
    if x[i]!=y[i]:
        j=i
        while j<n and any(x[k]!=y[k] for k in range(j,min(n,j+48))): j+=1
        ls=x.rfind(b'\n',0,i)+1; le=x.find(b'\n',j)
        out.append((i,x[ls:le].decode('latin1'),y[ls:le].decode('latin1'))); i=le if le>j else j
    else: i+=1
for o,a,b in out:
    al=a.splitlines(); bl=b.splitlines()
    print(f'--- @{o}')
    for l in al:
        if l not in bl: print('  -',l[:200])
    for l in bl:
        if l not in al: print('  +',l[:200])
print(len(out),'regions')
