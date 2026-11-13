# decode property-table builder: push <str>; lea ecx,[ebp-8]; call esi; push <off>; ...; call <typefn>
import pefile,sys,capstone
pe=pefile.PE(sys.argv[1]);base=pe.OPTIONAL_HEADER.ImageBase;img=pe.get_memory_mapped_image()
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_32)
rva=int(sys.argv[2],16);n=int(sys.argv[3],16)
def s(va):
    o=va-base
    if 0<=o<len(img):
        e=img.find(b'\0',o); return img[o:e].decode('latin1')
name=None;off=None
for i in md.disasm(img[rva:rva+n],base+rva):
    if i.mnemonic=='push' and i.op_str.startswith('0x'):
        v=int(i.op_str,16)
        if v>base: name=s(v)
        else: off=v
    if i.mnemonic=='call' and i.op_str.startswith('0x') and name is not None:
        print(f"{i.address-base:#07x} off={off:#x} type={int(i.op_str,16)-base:#x} {name}" if off is not None else f"{name}")
        name=None;off=None
    if i.mnemonic=='ret': break
