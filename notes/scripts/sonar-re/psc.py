import pefile,sys,capstone
pe=pefile.PE(sys.argv[1],fast_load=True);base=pe.OPTIONAL_HEADER.ImageBase
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_32)
lo,hi=int(sys.argv[2],16),int(sys.argv[3],16)
code=pe.get_data(lo-base,hi-lo)
hist=[]
for i in md.disasm(code,lo):
    hist.append(i); hist=hist[-8:]
    if i.mnemonic=='call' and ('0x1b4]' in i.op_str or '0x1c4]' in i.op_str or '0x1bc]' in i.op_str):
        kind={'0x1b4':'PSF','0x1c4':'PSB','0x1bc':'PSI'}[i.op_str.split('+ ')[1][:5]]
        pushes=[h.op_str for h in hist[:-1] if h.mnemonic=='push']
        print(f"{i.address-base:#07x} {kind} pushes={pushes[-4:]}")
