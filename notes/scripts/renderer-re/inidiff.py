import sys,os,re
a_dir,b_dir=sys.argv[1],sys.argv[2]
def kv(path):
    out=[]; sec=''
    for raw in open(path,'rb').read().decode('latin1').splitlines():
        l=raw.split('//')[0].strip() if not raw.strip().startswith('[') else raw.strip()
        if not l or l.startswith(';'): continue
        if l.startswith('['): sec=l.split(']')[0]+']'; continue
        out.append(sec+' '+re.sub(r'\s+',' ',l))
    return out
for root,_,files in os.walk(b_dir):
    for f in files:
        if not f.lower().endswith('.ini'): continue
        rel=os.path.relpath(os.path.join(root,f),b_dir)
        ap=None
        for r2,_,f2 in os.walk(a_dir):
            for g in f2:
                if g.lower()==f.lower(): ap=os.path.join(r2,g)
        if not ap: continue
        A=kv(ap); B=kv(os.path.join(root,f))
        import collections
        ca=collections.Counter(A); cb=collections.Counter(B)
        rem=list((ca-cb).elements()); add=list((cb-ca).elements())
        if rem or add:
            print('=====',rel)
            for x in rem: print('  -',x[:220])
            for x in add: print('  +',x[:220])
