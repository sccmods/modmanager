"""Query a dump. usage: python -I q.py <map.json> classes | grep <regex> [fields] | cls <regex>"""
import sys, json, re
from collections import Counter
d = json.load(open(sys.argv[1], encoding='utf-8'))
A = d['actors']
cmd = sys.argv[2]
def short(a, full=False):
    p = a['props']
    av = p.get('Availability')
    avs = ''.join(k[1] for k, v in av.items() if v) if isinstance(av, dict) else ''
    loc = p.get('Location')
    locs = ','.join(f'{v:.0f}' for v in loc) if isinstance(loc, list) else ''
    s = f"{a['index']:6} {a['cls']:32} {a['name']:40} bb={p.get('m_iOriginalBlackBoxID','-')} av={avs:8} hid={int(bool(p.get('bHidden')))} loc={locs}"
    if full:
        s += '\n      ' + json.dumps({k: v for k, v in p.items() if k not in ('Location',)})[:1500]
    return s
if cmd == 'classes':
    for c, n in Counter(a['cls'] for a in A).most_common():
        print(f'{n:6} {c}')
elif cmd == 'cls':
    r = re.compile(sys.argv[3], re.I)
    for a in A:
        if r.search(a['cls']):
            print(short(a, len(sys.argv) > 4))
elif cmd == 'grep':
    r = re.compile(sys.argv[3], re.I)
    for a in A:
        if r.search(a['name']) or r.search(a['cls']) or r.search(json.dumps(a['props'])):
            print(short(a, len(sys.argv) > 4))
elif cmd == 'idx':
    for a in A:
        if a['index'] in map(int, sys.argv[3:]):
            print(short(a, True))
