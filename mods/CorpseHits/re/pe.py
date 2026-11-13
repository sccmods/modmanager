"""Shared PE helpers for Conviction_game.exe (image base 0x400000)."""
import struct, re
import pefile, capstone

EXE = r"C:\Games\Splinter Cell Conviction\src\system\Conviction_game.exe"
pe = pefile.PE(EXE, fast_load=True)
BASE = pe.OPTIONAL_HEADER.ImageBase
img = pe.get_memory_mapped_image()
md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
md.detail = True
text = next(s for s in pe.sections if s.Name.startswith(b".text"))
T0, T1 = BASE + text.VirtualAddress, BASE + text.VirtualAddress + text.Misc_VirtualSize


def u32(va):
    return struct.unpack_from("<I", img, va - BASE)[0]


def cstr(va, n=200):
    o = va - BASE
    e = img.index(b"\0", o)
    return img[o:min(e, o + n)].decode("latin1")


def wstr(va, n=200):
    o = va - BASE
    out = []
    while len(out) < n:
        c = struct.unpack_from("<H", img, o)[0]
        if not c:
            break
        out.append(chr(c))
        o += 2
    return "".join(out)


def find_bytes(b, start=None, end=None):
    s = (start or BASE) - BASE
    e = (end - BASE) if end else len(img)
    return [BASE + m.start() for m in re.finditer(re.escape(b), img[s:e])] if s == 0 else \
        [BASE + s + m.start() for m in re.finditer(re.escape(b), img[s:e])]


def refs(va, code_only=True):
    needle = struct.pack("<I", va)
    if code_only:
        return find_bytes(needle, T0, T1)
    return find_bytes(needle)


def calls_to(target):
    """Find E8 rel32 calls and E9 jmps to target within .text."""
    out = []
    t = img[T0 - BASE:T1 - BASE]
    for m in re.finditer(b"[\xe8\xe9]", t):
        i = m.start()
        if i + 5 > len(t):
            break
        rel = struct.unpack_from("<i", t, i + 1)[0]
        src = T0 + i
        if (src + 5 + rel) & 0xFFFFFFFF == target:
            out.append(src)
    return out


def dis(va, n=0x100, stop_ret=False):
    code = img[va - BASE:va - BASE + n]
    lines = []
    for ins in md.disasm(code, va):
        lines.append(f"{ins.address:08X}: {ins.mnemonic:7} {ins.op_str}")
        if stop_ret and ins.mnemonic in ("ret", "retn"):
            break
    return "\n".join(lines)


def rtti_vtables(name_substr):
    """Return {classname: [vtable VAs]} for MSVC RTTI type descriptors containing name_substr."""
    res = {}
    for tdname in find_bytes(b".?AV"):
        nm = cstr(tdname)
        if name_substr not in nm:
            continue
        td = tdname - 8
        # complete object locators: sig(0), offset, cdOffset, pTypeDescriptor, pClassHierarchy
        for col_ref in find_bytes(struct.pack("<I", td)):
            col = col_ref - 12
            if u32(col) != 0:
                continue
            for vt_ref in find_bytes(struct.pack("<I", col)):
                res.setdefault(nm, []).append((vt_ref + 4, u32(col + 4)))
    return res


def disr(va, before=0x80, after=0x80):
    """Disassemble around va, trying several start offsets so decoding syncs to va."""
    for k in range(0, 16):
        start = va - before - k
        ins_list = list(md.disasm(img[start - BASE:va + after - BASE], start))
        addrs = {i.address for i in ins_list}
        if va in addrs and ins_list and ins_list[-1].address + ins_list[-1].size >= va + after - 16:
            return "\n".join((">> " if i.address == va else "   ") + f"{i.address:08X}: {i.mnemonic:7} {i.op_str}" for i in ins_list)
    return dis(va, after)
