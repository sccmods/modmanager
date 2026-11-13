import pefile, sys, capstone
pe=pefile.PE(sys.argv[1], fast_load=True); base=pe.OPTIONAL_HEADER.ImageBase
md=capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
def rd(va,n): return pe.get_data(va-base,n)
def s(va):
    try:
        b=rd(va,80); b=b[:b.index(0)]
        if len(b)>=3 and all(32<=c<127 for c in b): return b.decode()
    except Exception: pass
for a in sys.argv[2:]:
    st,ln=a.split(':') if ':' in a else (a,'0x80')
    st=int(st,16); ln=int(ln,16)
    print(f"==== {st:#x}")
    for i in md.disasm(rd(st,ln),st):
        ex=''
        for tok in i.op_str.replace('[',' ').replace(']',' ').replace(',',' ').split():
            if tok.startswith('0x') and len(tok)>=8:
                t=s(int(tok,16))
                if t: ex+=f'  ; "{t}"'
        print(f"{i.address:#x}: {i.mnemonic} {i.op_str}{ex}")
