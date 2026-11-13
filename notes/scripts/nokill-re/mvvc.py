"""Parse the MvVC (variable collection) block at the start of MoveMgrNamed.bin (big-endian, length-prefixed strings)."""
import struct, sys

F = r"C:\Games\Splinter Cell Conviction\data\Animations\MoveMgrNamed.bin"
d = open(F, "rb").read()
o = d.index(b"MvVC") + 4
u = lambda: struct.unpack_from(">I", d, o)[0]


def rd():
    global o
    v = struct.unpack_from(">I", d, o)[0]
    o += 4
    return v


def rs():
    global o
    n = rd()
    s = d[o:o + n].decode("latin1")
    o += n
    return s


h = rd(); a = rd(); n = rd()
print(f"hash {h:08X} a={a} count={n} at {o:x}")
for i in range(n):
    start = o
    name = rs()
    x = rd(); y = rd()
    vals = [rs() for _ in range(y)] if y < 400 else []
    print(f"{i:3d} (0x{i:02X}) @{start:x} {name} x={x} y={y}: {', '.join(vals)[:160]}")
print(f"end {o:x}: {d[o:o+64].hex(' ')}")
