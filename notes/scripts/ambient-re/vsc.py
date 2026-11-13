import pefile,sys,capstone
pe=pefile.PE(sys.argv[1],fast_load=True);base=pe.OPTIONAL_HEADER.ImageBase
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_32); md.skipdata=True
for s in pe.sections:
    if not s.Characteristics & 0x20000000: continue
    lo=base+s.VirtualAddress; code=s.get_data()
    hist=[]
    for i in md.disasm(code,lo):
        hist.append(i); hist=hist[-10:]
        if i.mnemonic=='call' and ('+ 0x178]' in i.op_str or '+ 0x1b4]' in i.op_str):
            kind='VSF' if '0x178' in i.op_str else 'PSF'
            pushes=[h.op_str for h in hist[:-1] if h.mnemonic=='push']
            print(f"{i.address-base:#07x} {kind} pushes={pushes[-4:]}")
