import sys,struct,pickle; sys.path.insert(0,'.')
from mem import *
p=P(); mods=p.modules(); rb=mods['leadd3drender.dll']
import pefile; size=pefile.PE("C:/Games/Splinter Cell Conviction/src/system/LeadD3DRender.dll",fast_load=True).OPTIONAL_HEADER.SizeOfImage
names=[n+s for n in ['Backpack','Emissive','State','Gadget','Skin','Cloth','Hair','Eye','Basic','Simple','Unlit','Highlight','Blend','Glass','LKP','LKPProxy','Override'] for s in ['MaterialProps','Material','MaterialImpl']]
vt,img=vtables(p,rb,size,names)
vals={}
for n,l in vt.items():
    for v in l: vals[struct.pack('<I',v)]=n
print({n:[hex(x-rb) for x in l] for n,l in vt.items()})
hits={}
for a,val in p.scan(set(vals)):
    hits.setdefault(vals[val],[]).append(a)
for n in sorted(hits): print(n,len(hits[n]))
pickle.dump({'rb':rb,'vt':vt,'hits':hits},open('census.pkl','wb'))
