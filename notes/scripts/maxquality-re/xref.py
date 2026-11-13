# usage: python xref.py <exe> <string> [before] [after]  - disassembles around every push/mov of the string's VA
import sys, pefile, capstone, struct
pe = pefile.PE(sys.argv[1]); data = pe.get_memory_mapped_image(); base = pe.OPTIONAL_HEADER.ImageBase
s = sys.argv[2].encode() + b'\0'
before = int(sys.argv[3], 0) if len(sys.argv) > 3 else 0x60
after = int(sys.argv[4], 0) if len(sys.argv) > 4 else 0x80
md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
i = data.find(s)
while i >= 0:
    va = base + i
    if data[i-1:i] == b'\0':
        print(f"== string {sys.argv[2]} at {va:#x}")
        imm = struct.pack('<I', va)
        j = data.find(imm)
        while j >= 0:
            print(f"-- ref at {base+j:#x}")
            st = j - before
            for ins in md.disasm(data[st:j+after], base+st):
                if ins.address >= base + j - before + 8:
                    print(f"  {ins.address:#x}: {ins.mnemonic} {ins.op_str}")
            j = data.find(imm, j+1)
    i = data.find(s, i+1)
