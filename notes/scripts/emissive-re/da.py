import pefile,sys,capstone
pe=pefile.PE(sys.argv[1],fast_load=True);base=pe.OPTIONAL_HEADER.ImageBase
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_32)
rva=int(sys.argv[2],16);n=int(sys.argv[3],0) if len(sys.argv)>3 else 200
data=pe.get_data(rva,n)
for i in md.disasm(data,base+rva):
    print(f"{i.address-base:#07x} {i.bytes.hex():<20} {i.mnemonic} {i.op_str}")
