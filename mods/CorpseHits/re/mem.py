"""Read-only access to the running Conviction_game.exe."""
import ctypes, ctypes.wintypes as W, struct, subprocess
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
PROCESS_VM_READ = 0x10; PROCESS_QUERY_INFORMATION = 0x400
class MBI(ctypes.Structure):
    _fields_ = [("BaseAddress", ctypes.c_uint64), ("AllocationBase", ctypes.c_uint64), ("AllocationProtect", W.DWORD),
                ("__a", W.DWORD), ("RegionSize", ctypes.c_uint64), ("State", W.DWORD), ("Protect", W.DWORD), ("Type", W.DWORD), ("__b", W.DWORD)]
def pid():
    out = subprocess.check_output(["tasklist", "/FI", "IMAGENAME eq Conviction_game.exe", "/FO", "CSV", "/NH"]).decode()
    return int(out.split(",")[1].strip('"'))
h = k32.OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, False, pid())
assert h, ctypes.get_last_error()
def read(addr, n):
    buf = ctypes.create_string_buffer(n); got = ctypes.c_size_t()
    if not k32.ReadProcessMemory(h, ctypes.c_void_p(addr), buf, n, ctypes.byref(got)): return None
    return buf.raw[:got.value]
def u32(a):
    b = read(a, 4); return struct.unpack("<I", b)[0] if b else None
def f32(a):
    b = read(a, 4); return struct.unpack("<f", b)[0] if b else None
def regions():
    a = 0; m = MBI()
    while a < 0x80000000:
        if not k32.VirtualQueryEx(h, ctypes.c_void_p(a), ctypes.byref(m), ctypes.sizeof(m)): break
        if m.State == 0x1000 and (m.Protect & 0xEE) and not (m.Protect & 0x100):
            yield m.BaseAddress, m.RegionSize
        a = m.BaseAddress + m.RegionSize
def scan_dwords(values):
    vals = {struct.pack("<I", v): v for v in values}; res = {v: [] for v in values}
    for base, size in regions():
        if base < 0x01600000 and base >= 0x400000 and base < 0x1400000: continue  # skip exe image
        for off in range(0, size, 0x400000):
            n = min(0x400000, size - off); d = read(base + off, n)
            if not d: continue
            for pat, v in vals.items():
                i = d.find(pat)
                while i != -1:
                    if i % 4 == 0: res[v].append(base + off + i)
                    i = d.find(pat, i + 4)
    return res
