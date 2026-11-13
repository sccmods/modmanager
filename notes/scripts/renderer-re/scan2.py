import pefile,sys,capstone,re
pe=pefile.PE(sys.argv[1],fast_load=True); base=pe.OPTIONAL_HEADER.ImageBase
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_32); md.skipdata=True
pat=re.compile(sys.argv[2])
for s in pe.sections:
    if not s.Characteristics & 0x20000000: continue
    for i in md.disasm(s.get_data(),base+s.VirtualAddress):
        t=f'{i.mnemonic} {i.op_str}'
        if pat.search(t): print(f'{i.address:#x}: {t}')
