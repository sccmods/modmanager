from pe import *
lo=int(sys.argv[2],16); hi=int(sys.argv[3],16)
for tgt in (0x7646bd,0x7645a5,0x7645e7,0x764631,0x76467b,0x7646ff):
    for c in calls_to(tgt):
        if not (lo<=c<hi): continue
        pre=None
        for k in range(1,0x30):
            ins=list(md.disasm(bytes(img[c-k-BASE:c-BASE]),c-k))
            if ins and ins[-1].address+ins[-1].size==c and sum(i.size for i in ins)==k and k>=12: pre=ins;break
        if not pre: continue
        pushes=[i for i in pre if i.mnemonic=='push'][-2:]
        print(hex(tgt),hex(c),'func',hex(containing(c) or 0),'idx',pushes[-1].op_str if pushes else '?','val',pushes[0].op_str if len(pushes)>1 else '?')
