"""bench.py <file>: find zlib streams (78 9C/DA/01/5E), inflate each, report count/bytes/time."""
import sys, zlib, time, re
raw = open(sys.argv[1], "rb").read()
pos = n = outb = inb = 0; t = 0.0
hdr = re.compile(rb"\x78[\x01\x5e\x9c\xda]")
while True:
    m = hdr.search(raw, pos)
    if not m: break
    i = m.start()
    z = zlib.decompressobj()
    t0 = time.perf_counter()
    try:
        out = z.decompress(raw[i:i + (1 << 25)])
    except zlib.error:
        pos = i + 1; continue
    dt = time.perf_counter() - t0
    if not z.eof or len(out) < 16:
        pos = i + 1; continue
    used = (1 << 25) - len(z.unused_data) if len(raw) - i >= (1 << 25) else len(raw) - i - len(z.unused_data)
    n += 1; outb += len(out); inb += used; t += dt; pos = i + used
print(f"{sys.argv[1]}: {len(raw)/1e6:.1f} MB file, {n} streams, {inb/1e6:.1f} MB in -> {outb/1e6:.1f} MB out, inflate {t*1000:.0f} ms ({outb/1e6/t:.0f} MB/s)")
