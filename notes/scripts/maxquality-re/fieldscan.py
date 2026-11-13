# usage: python fieldscan.py <pe> <disp hex> [ctx]  - lists instructions with [reg+disp] in executable sections
import sys, pefile, capstone
pe = pefile.PE(sys.argv[1]); d = pe.get_memory_mapped_image(); b = pe.OPTIONAL_HEADER.ImageBase
disp = int(sys.argv[2], 16); ctx = int(sys.argv[3]) if len(sys.argv) > 3 else 0
tag = f"+ {disp:#x}]"
md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32); md.skipdata = True
for s in pe.sections:
    if not s.Characteristics & 0x20000000: continue
    st = s.VirtualAddress
    ins = list(md.disasm(d[st:st + s.Misc_VirtualSize], b + st))
    for k, i in enumerate(ins):
        if tag in i.op_str:
            for j in range(max(0, k - ctx), min(len(ins), k + ctx + 1)):
                x = ins[j]; print(f"{'>' if j == k else ' '} {x.address - b:#x}: {x.mnemonic} {x.op_str}")
            if ctx: print()
