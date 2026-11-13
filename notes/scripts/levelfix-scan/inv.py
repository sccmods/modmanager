"""Spawner starting inventories: resolve m_arrStartingInventory and show where each template sits.
usage: python -I inv.py <map.json>"""
import os, sys, json
sys.path.insert(0, os.environ['SCC_TOOLS'])  # folder with banya_map.py / umd.py
from umd import Reader

d = json.load(open(sys.argv[1], encoding='utf-8'))
by_idx = {a['index']: a for a in d['actors']}

def arr(h):
    r = Reader(bytes.fromhex(h)); n = r.count()
    return [r.index() for _ in range(n)]

for a in d['actors']:
    p = a['props']
    if 'm_arrStartingInventory' not in p or not isinstance(p['m_arrStartingInventory'], str):
        continue
    av = ''.join(k[1] for k, v in (p.get('Availability') or {}).items() if v)
    sl = p.get('Location', [0, 0, 0])
    print(f"{a['cls']} {a['name']} bb={p.get('m_iOriginalBlackBoxID')} av={av} at {[round(v) for v in sl]}")
    for i in arr(p['m_arrStartingInventory']):
        t = by_idx.get(i)
        if not t:
            print('    ?', i); continue
        tp = t['props']; tl = tp.get('Location', [0, 0, 0])
        dz = tl[2] - sl[2]
        flag = '  <-- off spawner z' if abs(dz) > 1 else ''
        print(f"    {t['name']:28} hid={int(bool(tp.get('bHidden')))} loc={[round(v) for v in tl]} dz={dz:.0f}{flag}")
