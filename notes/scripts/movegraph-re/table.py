import re,struct,sys,json
d=open(r"C:\Games\Splinter Cell Conviction\data\Animations\MoveMgrNamed.bin","rb").read()
LV={'OnGround':0,'InStairs':0,'FromAnticipation':1,'FromHS':1,'Lethal':2,'NonLethal':2,
    'TwoHanded':3,'OneHanded':3,'Unarmed':3,'Enemy2H':4,'EnemyOther':4,'Enemy1H':4,'2BulletsAndOver':5,'0Bullet':5}
ev=[]
for line in open('lin_all.txt',encoding='latin1'):
    p=line.rstrip('\n').split(None,2)
    if len(p)<3: continue
    ev.append((int(p[0],16),p[1],p[2]))
path=[]; leaves=[]; cur=None
for o,t,s in ev:
    if o>0x9fc6c0: break
    if t=='MvGr':
        if s not in LV: print('unknown group',hex(o),s); continue
        L=LV[s]; path=path[:L]+[None]*(L-len(path))+[s]; path=path[:L+1]
        cur=None
    elif t=='SyDe':
        cur={'off':o,'name':s.strip(),'path':'/'.join(x or '-' for x in path),'mcif':None,'rng':(0,100),'sam':None}
        leaves.append(cur)
    elif t=='McIF' and cur and 'RandomPercentage' in s and cur['mcif'] is None and cur['sam'] is None:
        a,b=struct.unpack_from('>ff',d,o+12); cur['mcif']=o; cur['rng']=(a,b)
    elif t=='anim' and cur and cur['sam'] is None and s.lower().startswith('sam_'):
        cur['sam']=s
for l in leaves:
    n=l['sam'] or ''
    l['kind']='KO' if ('nonlethal' in n or 'nokill' in n) else 'KILL' if 'kill' in n else '?'
    m=re.search(r'Kill(\d)',l['name']); l['dir']=m.group(1) if m else '?'
grp={}
for l in leaves: grp.setdefault((l['path'],l['dir']),[]).append(l)
for (p,dr),ls in grp.items():
    want='KO' if '/NonLethal' in p else 'KILL' if '/Lethal' in p else None
    kinds={l['kind'] for l in ls}
    flag='' if want is None or kinds=={want} else ('MIXED' if want in kinds else 'NONE-OF-WANTED')
    print(f'{p:55} dir{dr} {flag}')
    for l in ls: print(f'      {l["rng"][0]:5g}-{l["rng"][1]:<5g} {l["kind"]:4} {l["sam"]}  mcif@{l["mcif"] and hex(l["mcif"])}')
json.dump(leaves,open('leaves.json','w'),indent=0)
