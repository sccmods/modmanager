"""Tiny RE helper for Conviction_game.exe: find strings, their code xrefs, and disassemble around them."""
import sys, struct, re
import pefile, capstone

EXE = r"C:\Games\Splinter Cell Conviction\src\system\Conviction_game.exe"
pe = pefile.PE(EXE, fast_load=True)
BASE = pe.OPTIONAL_HEADER.ImageBase
data = pe.get_memory_mapped_image()
md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
md.detail = False

text = next(s for s in pe.sections if s.Name.startswith(b".text"))
T0, T1 = text.VirtualAddress, text.VirtualAddress + text.Misc_VirtualSize


def find_str(s: bytes):
    out = []
    for m in re.finditer(re.escape(s), data):
        # require NUL before (start of string) and NUL after
        if m.start() > 0 and data[m.start() - 1] != 0:
            continue
        out.append(BASE + m.start())
    return out


def xrefs(va):
    needle = struct.pack("<I", va)
    res = []
    for m in re.finditer(re.escape(needle), data[T0:T1]):
        res.append(BASE + T0 + m.start())
    return res


def dis(va, before=0x60, after=0x80):
    start = va - before - BASE
    code = data[start:start + before + after]
    for ins in md.disasm(code, BASE + start):
        mark = ">>" if ins.address <= va < ins.address + ins.size else "  "
        print(f"{mark} {ins.address:08X}: {ins.mnemonic} {ins.op_str}")


if __name__ == "__main__":
    mode = sys.argv[1]
    if mode == "str":
        for s in sys.argv[2:]:
            for va in find_str(s.encode()):
                print(f"{s!r} @ {va:08X}: xrefs", " ".join(f"{x:08X}" for x in xrefs(va)))
    elif mode == "wstr":
        for s in sys.argv[2:]:
            for va in find_str(s.encode("utf-16-le")):
                print(f"W{s!r} @ {va:08X}: xrefs", " ".join(f"{x:08X}" for x in xrefs(va)))
    elif mode == "dis":
        va = int(sys.argv[2], 16)
        b = int(sys.argv[3], 16) if len(sys.argv) > 3 else 0x60
        a = int(sys.argv[4], 16) if len(sys.argv) > 4 else 0x80
        dis(va, b, a)
    elif mode == "ref":  # xrefs to an arbitrary VA (data or code as imm32)
        for s in sys.argv[2:]:
            va = int(s, 16)
            print(f"{va:08X}:", " ".join(f"{x:08X}" for x in xrefs(va)))
