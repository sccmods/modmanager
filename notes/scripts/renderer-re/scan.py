import pefile,sys,capstone,re
path=sys.argv[1]; impaddrs=[int(x,16) for x in sys.argv[2].split(',')]; offs=sys.argv[3].split(',')
pe=pefile.PE(path,fast_load=True); base=pe.OPTIONAL_HEADER.ImageBase
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_32); md.skipdata=True
for s in pe.sections:
    if not s.Characteristics & 0x20000000: continue
    code=s.get_data(); va=base+s.VirtualAddress
    insns=list(md.disasm(code,va))
    lastcall=-999
    for k,i in enumerate(insns):
        if i.mnemonic=='call' and any(f'{a:#x}' in i.op_str for a in impaddrs): lastcall=k; continue
        if k-lastcall<40:
            for o in offs:
                if re.search(r'\+ '+o+r'\]', i.op_str):
                    print(f'{i.address:#x}: {i.mnemonic} {i.op_str}   (after GetOptions @ {insns[lastcall].address:#x})')
