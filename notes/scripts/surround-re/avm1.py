# minimal AVM1 disassembler for (uncompressed) GFX/SWF
import zlib,sys,struct
d=open(sys.argv[1],'rb').read()
if d[:3] in (b'CFX',b'CWS'): d=d[:8]+zlib.decompress(d[8:])
nb=d[8]>>3; rb=(5+nb*4+7)//8
pos=8+rb+4
NAMES={0x04:'NextFrame',0x07:'Stop',0x0a:'Add',0x0b:'Subtract',0x0c:'Multiply',0x0d:'Divide',0x0e:'Equals',0x0f:'Less',0x10:'And',0x11:'Or',0x12:'Not',0x17:'Pop',0x18:'ToInteger',0x1c:'GetVariable',0x1d:'SetVariable',0x20:'SetTarget2',0x21:'StringAdd',0x26:'Trace',0x34:'GetTime',0x3a:'Delete',0x3b:'Delete2',0x3c:'DefineLocal',0x3d:'CallFunction',0x3e:'Return',0x3f:'Modulo',0x40:'NewObject',0x41:'DefineLocal2',0x42:'InitArray',0x43:'InitObject',0x44:'TypeOf',0x47:'Add2',0x48:'Less2',0x49:'Equals2',0x4a:'ToNumber',0x4b:'ToString',0x4c:'PushDuplicate',0x4d:'StackSwap',0x4e:'GetMember',0x4f:'SetMember',0x50:'Increment',0x51:'Decrement',0x52:'CallMethod',0x53:'NewMethod',0x54:'InstanceOf',0x55:'Enumerate2',0x60:'BitAnd',0x61:'BitOr',0x62:'BitXor',0x63:'BitLShift',0x64:'BitRShift',0x65:'BitURShift',0x66:'StrictEquals',0x67:'Greater',0x68:'StringGreater',0x69:'Extends',
0x81:'GotoFrame',0x83:'GetURL',0x87:'StoreRegister',0x88:'ConstantPool',0x8a:'WaitForFrame',0x8b:'SetTarget',0x8c:'GoToLabel',0x94:'With',0x96:'Push',0x99:'Jump',0x9a:'GetURL2',0x9b:'DefineFunction',0x9d:'If',0x9e:'Call',0x9f:'GotoFrame2',0x8e:'DefineFunction2',0x8f:'Try'}
def cs(b,o):
    e=b.index(b'\0',o); return b[o:e].decode('latin1'),e+1
def dis(b,base,out,pool):
    o=0
    while o<len(b):
        op=b[o]; a=o; o+=1; ln=0; arg=b''
        if op>=0x80:
            ln=struct.unpack_from('<H',b,o)[0]; o+=2; arg=b[o:o+ln]; o+=ln
        n=NAMES.get(op,'op%02x'%op); s=''
        if op==0x88:
            c=struct.unpack_from('<H',arg,0)[0]; p=2; pool[:]=[]
            for i in range(c):
                t,p=cs(arg,p); pool.append(t)
            s='%d entries'%c
        elif op==0x96:
            p=0; items=[]
            while p<len(arg):
                t=arg[p]; p+=1
                if t==0: v,p=cs(arg,p); items.append(repr(v))
                elif t==1: items.append(str(struct.unpack_from('<f',arg,p)[0])); p+=4
                elif t==2: items.append('null')
                elif t==3: items.append('undef')
                elif t==4: items.append('r%d'%arg[p]); p+=1
                elif t==5: items.append(str(bool(arg[p]))); p+=1
                elif t==6: items.append(str(struct.unpack_from('<d',arg[p+4:p+8]+arg[p:p+4],0)[0])); p+=8
                elif t==7: items.append(str(struct.unpack_from('<i',arg,p)[0])); p+=4
                elif t==8: i=arg[p]; items.append(repr(pool[i]) if i<len(pool) else 'c%d'%i); p+=1
                elif t==9: i=struct.unpack_from('<H',arg,p)[0]; items.append(repr(pool[i]) if i<len(pool) else 'c%d'%i); p+=2
            s=', '.join(items)
        elif op in(0x99,0x9d): s='-> %x'%(base+o+struct.unpack_from('<h',arg,0)[0])
        elif op==0x87: s='r%d'%arg[0]
        elif op==0x9b or op==0x8e:
            nm,p=cs(arg,0); s='function %s'%nm
        elif op==0x83:
            u,p=cs(arg,0); t,p=cs(arg,p); s=repr(u)+' '+repr(t)
        out.append('%06x %s %s'%(base+a,n,s))
        if op==0: break
def tags(start,end,out,depth=0):
    p=start
    while p<end:
        h=struct.unpack_from('<H',d,p)[0]; code=h>>6; ln=h&63; p+=2
        if ln==63: ln=struct.unpack_from('<I',d,p)[0]; p+=4
        body=p; p+=ln
        if code==12: out.append('== DoAction @%x'%body); dis(d[body:body+ln],body,out,[])
        elif code==59: out.append('== DoInitAction sprite %d @%x'%(struct.unpack_from('<H',d,body)[0],body)); dis(d[body+2:body+ln],body+2,out,[])
        elif code==39: out.append('== Sprite %d'%struct.unpack_from('<H',d,body)[0]); tags(body+4,body+ln,out,depth+1)
        if code==0 and depth: break
out=[]; tags(pos,len(d),out)
open(sys.argv[2],'w').write('\n'.join(out))
