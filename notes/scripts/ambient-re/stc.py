import pefile,sys,capstone
pe=pefile.PE(sys.argv[1],fast_load=True);base=pe.OPTIONAL_HEADER.ImageBase
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_32); md.skipdata=True
want=sys.argv[2]
for s in pe.sections:
    if not s.Characteristics & 0x20000000: continue
    hist=[]
    for i in md.disasm(s.get_data(),base+s.VirtualAddress):
        hist.append(i); hist=hist[-8:]
        if i.mnemonic=='call' and f'+ {want}]' in i.op_str:
            pushes=[h.op_str for h in hist[:-1] if h.mnemonic=='push']
            print(f"{i.address-base:#07x} pushes={pushes[-3:]}")
