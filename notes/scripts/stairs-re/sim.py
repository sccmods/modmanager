# Offline check of the ConvictionStairs v3 ramp: synthetic stairs, cylinder base = highest step under
# the footprint, vanilla spring for the game offset; prints frame jumps and offsets.
import math, sys

R = 35.0; h = 17.0; d = 20.0; nsteps = 30; x0 = 200.0
speed = float(sys.argv[1]) if len(sys.argv) > 1 else 100.0
direction = sys.argv[2] if len(sys.argv) > 2 else 'up'
fps = 60.0; dt = 1 / fps
cfg = dict(window=80.0, follow=48.0, settle=0.5, bias=0.8, stair=0.2, flat=0.06, blend=3.0, limit=64.0)


def floor_at(u):  # stairs from x0 to x0 + nsteps*d
    if u < x0: return 0.0
    k = min(int((u - x0) // d) + 1, nsteps)
    return k * h


def base(x):  # highest floor under [x-R, x+R]
    return max(floor_at(x - R + i * (2 * R) / 40) for i in range(41))


class S: pass
s = S(); s.bins = []; s.cur = [0, 0]; s.H = None; s.w = 0.0; s.slope = 0.0; s.ss = 0.0
SMOOTH = float(sys.argv[3]) if len(sys.argv) > 3 else 32.0
sp = [None, 0.0]  # vanilla spring value, vel
k = 300.0; c = 1.4 * math.sqrt(k)

def vanilla(target):
    if sp[0] is None: sp[0] = target
    sub = 1 / 120.0; left = dt
    while left > 1e-9:
        hh = min(sub, left)
        sp[1] += ((target - sp[0]) * k - sp[1] * c) * hh
        sp[0] += sp[1] * hh; left -= hh
    return sp[0] - target

def slope_update(ds, dz):
    s.cur[0] += ds; s.cur[1] += dz
    if s.cur[0] >= 4:
        s.bins.append(tuple(s.cur)); s.cur = [0, 0]
        while len(s.bins) > 1 and sum(b[0] for b in s.bins[1:]) >= cfg['window']: s.bins.pop(0)
    tds = sum(b[0] for b in s.bins) + s.cur[0]; tdz = sum(b[1] for b in s.bins) + s.cur[1]
    s.slope = tdz / max(tds, cfg['window'])

xs = [i * speed * dt for i in range(int((x0 + nsteps * d + 300) / (speed * dt)))]
if direction == 'down': xs = xs[::-1]
prev = None; prevvis = None; maxj = 0; maxjv = 0; prevvan = None; rows = []
for x in xs:
    T = base(x)
    g = vanilla(T)
    if prev is None:
        s.H = T; ds = dz = 0
    else:
        ds = abs(x - prev[0]); dz = T - prev[1]
        if ds > 0.001: slope_update(ds, dz)
    prev = (x, T)
    s.ss += (s.slope - s.ss) * min(ds / SMOOTH, 1) if SMOOTH > 0 else (s.slope - s.ss)
    s.H += s.ss * ds
    a = 1 - (1 - min(ds / cfg['follow'], 1)) * (1 - min(dt / cfg['settle'], 1))
    s.H += (T - s.H) * a
    s.H = max(T - cfg['limit'], min(T + cfg['limit'], s.H))
    a_s = abs(s.ss)
    ramp = max(-cfg['limit'], min(cfg['limit'], s.H - cfg['bias'] * a_s * R - T))
    wt = max(0, min(1, (a_s - cfg['flat']) / (cfg['stair'] - cfg['flat']))); wt = wt * wt * (3 - 2 * wt)
    st = cfg['blend'] * dt
    s.w = min(wt, s.w + st) if s.w < wt else max(wt, s.w - st)
    out = g + (ramp - g) * s.w
    vis = T + out; van = T + g
    centre = floor_at(x)
    if prevvis is not None:
        maxj = max(maxj, abs(vis - prevvis)); maxjv = max(maxjv, abs(van - prevvan))
    prevvis = vis; prevvan = van
    rows.append((x, T, centre, van, vis, s.slope, s.w))

print(f"{direction} at {speed}/s: biggest frame jump mod {maxj:.2f}, vanilla {maxjv:.2f} (speed*slope/fps = {speed*h/d/fps:.2f})")
mid = [r for r in rows if x0 + 3 * d < r[0] < x0 + (nsteps - 3) * d]
err_m = [r[4] - r[2] for r in mid]; err_v = [r[3] - r[2] for r in mid]
print(f"  mid-stairs body minus floor-under-centre: mod {min(err_m):+.1f}..{max(err_m):+.1f} avg {sum(err_m)/len(err_m):+.1f}; "
      f"vanilla {min(err_v):+.1f}..{max(err_v):+.1f} avg {sum(err_v)/len(err_v):+.1f}")
# per-frame vertical velocity profile smoothness: max change of velocity between frames
vel = [(rows[i + 1][4] - rows[i][4]) for i in range(len(rows) - 1)]
acc = max(abs(vel[i + 1] - vel[i]) for i in range(len(vel) - 1))
print(f"  max frame-to-frame change of vertical step: {acc:.2f}")
for r in []:
    print('   x %.0f T %.1f floor %.1f vis %.1f slope %+.2f' % (r[0], r[1], r[2], r[4], r[5]))
st = [r for r in rows if x0 + 10 * d < r[0] < x0 + 20 * d]
em = [r[4] - r[2] for r in st]; ev = [r[3] - r[2] for r in st]
jm = max(abs(st[i+1][4]-st[i][4]) for i in range(len(st)-1)); jv = max(abs(st[i+1][3]-st[i][3]) for i in range(len(st)-1))
print(f"  steady: body-floor mod {min(em):+.1f}..{max(em):+.1f} avg {sum(em)/len(em):+.1f} | vanilla {min(ev):+.1f}..{max(ev):+.1f} avg {sum(ev)/len(ev):+.1f} | max jump mod {jm:.2f} vanilla {jv:.2f}")
