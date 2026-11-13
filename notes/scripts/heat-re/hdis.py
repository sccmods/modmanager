# dis.py <dll> <startRVA> <endRVA> : linear capstone disassembly of LeadD3DRender RVAs
import pefile,sys,capstone
pe=pefile.PE(sys.argv[1],fast_load=True);base=pe.OPTIONAL_HEADER.ImageBase
lo,hi=int(sys.argv[2],16),int(sys.argv[3],16)
code=pe.get_data(lo,hi-lo)
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_32)
strs={}
for i in md.disasm(code,lo):
    s=f"{i.address:#07x}  {i.mnemonic} {i.op_str}"
    if i.mnemonic=='push' and i.op_str.startswith('0x1004'):
        v=int(i.op_str,16)-base
        try:
            b=pe.get_data(v,48); s+='   ; "'+b.split(b'\0')[0].decode('latin1')+'"'
        except Exception: pass
    if i.mnemonic=='call' and i.op_str.startswith('0x'):
        s+=f"   ; ->{int(i.op_str,16)-base:#x}" if int(i.op_str,16)>=base else ''
    print(s)
