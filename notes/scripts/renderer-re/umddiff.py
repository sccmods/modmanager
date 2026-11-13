import sys
a=open(sys.argv[1],'rb').read(); b=open(sys.argv[2],'rb').read()
assert len(a)==len(b)
x=bytes(c^0xB7 for c in a); y=bytes(c^0xB7 for c in b)
i=0; n=len(x); regions=[]
while i<n:
    if x[i]!=y[i]:
        j=i
        while j<n and (x[j]!=y[j] or any(x[k]!=y[k] for k in range(j,min(n,j+64)))): j+=1
        regions.append((i,j)); i=j
    else: i+=1
for s,e in regions[:40]:
    ls=x.rfind(b'\n',0,s)+1; le=x.find(b'\n',e)
    print(f"--- @{s}"); print(" OLD:",x[ls:le].decode('latin1')[:600]); print(" NEW:",y[ls:le].decode('latin1')[:600])
print(len(regions),"regions")
