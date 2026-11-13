from pe import *
src=open(sys.argv[2],encoding='utf-8').read()
consts=dict((k,int(v,16)) for k,v in re.findall(r"constexpr DWORD (\w+) = (0x[0-9A-Fa-f]+);",src))
n=bad=0
for va,hx,what in re.findall(r'\{(\w+), "([0-9A-F? ]+)", "([^"]+)"\}',src):
    a=consts.get(va, None) or int(va,16); n+=1
    ok=all(t in('?','??') or img[a-BASE+i]==int(t,16) for i,t in enumerate(hx.split()))
    bad+=not ok; print('OK ' if ok else 'BAD', hex(a), what)
print(n,'sigs,',bad,'bad')
