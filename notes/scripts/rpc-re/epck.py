"""Inflate an EPCK container (Conviction .ass / loc-*.umd) by walking its zlib streams.
usage: python -I epck.py <in> <out.bin>"""
import sys, zlib

src, dst = sys.argv[1], sys.argv[2]
d = memoryview(open(src, "rb").read())
raw = bytes(d)
out = bytearray()
pos, n = 0, 0
WIN = 1 << 20
while True:
    i = raw.find(b"\x78\x9c", pos)
    if i < 0:
        break
    z = zlib.decompressobj()
    chunk = bytearray()
    j = i
    try:
        while not z.eof and j < len(d):
            chunk += z.decompress(d[j:j + WIN])
            j += WIN
    except zlib.error:
        pos = i + 1
        continue
    if not z.eof or len(chunk) < 16:
        pos = i + 1
        continue
    end = j - len(z.unused_data)  # absolute end of this stream
    out += chunk
    n += 1
    pos = end
open(dst, "wb").write(out)
print(f"{n} streams, {len(out)} bytes")
