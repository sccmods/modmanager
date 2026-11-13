from pe import *
want=set(int(x,16) for x in sys.argv[2].split(','))
for tgt in (0x7646bd,0x7645a5,0x7645e7,0x764631,0x76467b,0x7646ff):
    for c in calls_to(tgt):
        ins=list(md.disasm(bytes(img[c-0x30-BASE:c-BASE+5]),c-0x30))
        # resync: take instructions ending exactly at c
        pre=[i for i in ins if i.address<c]
        if not pre or pre[-1].address+pre[-1].size!=c: 
            # try other alignments
            for k in range(1,0x30):
                ins=list(md.disasm(bytes(img[c-k-BASE:c-BASE]),c-k))
                if ins and ins[-1].address+ins[-1].size==c and sum(i.size for i in ins)==k: pre=ins;break
        pushes=[i for i in pre if i.mnemonic=='push'][-2:]
        idx=pushes[-1].op_str if pushes else '?'
        try: v=int(idx,16)
        except: v=None
        if v in want:
            f=containing(c)
            print(hex(tgt),hex(c),'func',hex(f) if f else None,'var',idx,'val',pushes[0].op_str if len(pushes)>1 else '?')
