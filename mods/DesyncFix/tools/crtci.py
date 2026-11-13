import os
import sys, re, struct
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "notes", "scripts", "nokill-re"))
import pe
img=pe.img
code = img[pe.T0-pe.BASE:pe.T1-pe.BASE]
core = rb"\x0F\xAE\x5C\x24\x04\x8B\x44\x24\x04\x25\x80\x1F\x00\x00\x3D\x80\x1F\x00\x00\x75(.)\xD9\x3C\x24\x66\x8B\x04\x24\x66\x83\xE0\x7F\x66\x83\xF8\x7F\x8D\x64\x24\x08(\x75.|\x0F\x85....)"
n=0; forms={}
out=[]
for m in re.finditer(core, code, re.S):
    a = pe.T0 + m.start()
    j = m.start(2); jb = m.group(2)
    jva = pe.T0 + j
    if jb[0]==0x75: tgt = jva+2+struct.unpack('<b',jb[1:2])[0]
    else: tgt = jva+6+struct.unpack('<i',jb[2:6])[0]
    after = jva+len(jb)
    nxt = pe.dis(after, 8).split('\n')[0]
    # preceding: cmp [use_sse2],0 ; je
    pre = pe.dis(a-0x10, 0x10)
    out.append((a, jva, jb.hex(), tgt, nxt))
    forms[len(jb)]=forms.get(len(jb),0)+1
print(len(out), forms)
for a,jva,jb,tgt,nxt in out: print(hex(a), 'jne@', hex(jva), jb, '->x87', hex(tgt), '| then', nxt)
