"""Oddity scan of the Deniable Ops maps (dump.py output). usage: python -I scan.py <dump dir> [maps]"""
import os, sys, json, re
from pathlib import Path
from collections import Counter
sys.path.insert(0, os.environ['SCC_TOOLS'])  # folder with banya_map.py / umd.py
from umd import Reader

out = Path(sys.argv[1])
maps = sys.argv[2:] or [p.stem for p in sorted(out.glob('*.json'))]
DO = set('PLHF')
STORYISH = re.compile(r'prostitut|junkie|women|woman|girl|cough|moan|cry|scream|sob|victor|grim|kobin|lambert|sam_|vic_|archer|kestrel|civil|story|cine|cutscene|tortur|interrog|hostage|prisoner|baby|child', re.I)

def av(a):
    v = a['props'].get('Availability')
    return ''.join(k[1] for k, x in v.items() if x) if isinstance(v, dict) else None

def loc(a):
    l = a['props'].get('Location')
    return l if isinstance(l, list) and len(l) == 3 else None

def refs(v):
    if isinstance(v, str) and v.startswith('@'):
        yield v[1:]
    elif isinstance(v, dict):
        for x in v.values(): yield from refs(x)
    elif isinstance(v, list):
        for x in v: yield from refs(x)

for m in maps:
    d = json.load(open(out / f'{m}.json', encoding='utf-8'))
    A = d['actors']
    by_name = {a['name']: a for a in A}
    by_idx = {a['index']: a for a in A}
    print(f'\n######## {m}')
    actors = [a for a in A if loc(a) is not None and av(a) is not None]
    in_do = lambda a: bool(set(av(a) or 'SPLHCF') & DO)
    story_only = lambda a: av(a) is not None and not (set(av(a)) & DO)

    # 1. spawner templates outside their spawner's z layer
    print('-- spawner templates off z layer')
    for a in A:
        p = a['props']
        if not isinstance(p.get('m_arrStartingInventory'), str): continue
        if not in_do(a): continue
        r = Reader(bytes.fromhex(p['m_arrStartingInventory'])); n = r.count()
        tz = Counter(); items = []
        for _ in range(n):
            t = by_idx.get(r.index())
            if t and loc(t): items.append(t); tz[round(loc(t)[2])] += 1
        if len(tz) > 1 or (tz and abs(next(iter(tz)) - round(loc(a)[2])) > 1):
            main = tz.most_common(1)[0][0]
            odd = [t for t in items if round(loc(t)[2]) != main]
            print(f"  {a['name']} bb={p.get('m_iOriginalBlackBoxID')} av={av(a)} z={loc(a)[2]:.0f} templates z={dict(tz)}")
            for t in odd:
                print(f"     {t['name']} {[round(v) for v in loc(t)]} zoneVis={t['props'].get('currentZoneVis')}")

    # 2. ambient sounds on actors available in DO
    print('-- ambient sounds available in DO')
    story_sounds = set()
    for a in A:
        s = a['props'].get('AmbientPlaySound')
        if isinstance(s, str) and story_only(a): story_sounds.add(s)
    for a in actors:
        s = a['props'].get('AmbientPlaySound')
        if not isinstance(s, str) or not in_do(a): continue
        why = []
        if s in story_sounds: why.append('also on story-only actors')
        if STORYISH.search(s): why.append('story-ish name')
        if why:
            print(f"  {a['cls']} {a['name']} bb={a['props'].get('m_iOriginalBlackBoxID')} av={av(a)} {[round(v) for v in loc(a)]} {s} ({', '.join(why)})")

    # 3. DO-available actors pointing at story-only actors
    print('-- DO actors referencing story-only actors')
    for a in actors:
        if not in_do(a) or a['cls'].startswith(('EZoneInfo', 'EVolume')): continue
        for k, v in a['props'].items():
            if k.startswith('currentZone') or k in ('Level', 'PhysicsVolume', 'Region'): continue
            for r in refs(v):
                t = by_name.get(r.split('.')[-1])
                if t and story_only(t) and t is not a:
                    print(f"  {a['cls']} {a['name']} av={av(a)} .{k} -> {t['cls']} {t['name']} av={av(t)}")

    # 4. story-ish named actors / classes available in DO
    print('-- story-ish actors available in DO')
    for a in actors:
        if not in_do(a): continue
        txt = a['name'] + ' ' + a['cls'] + ' ' + str(a['props'].get('Tag', ''))
        if re.search(r'civil|prostitut|junkie|women|woman|hostage|prisoner|victim|corpse|dead_?body|cine|story', txt, re.I):
            print(f"  {a['cls']} {a['name']} tag={a['props'].get('Tag')} bb={a['props'].get('m_iOriginalBlackBoxID')} av={av(a)} {[round(v) for v in loc(a)]}")

    # 5. pickups available in DO that are not spawner templates and sit in the world
    templ = set()
    for a in A:
        p = a['props']
        if isinstance(p.get('m_arrStartingInventory'), str):
            r = Reader(bytes.fromhex(p['m_arrStartingInventory']))
            for _ in range(r.count()): templ.add(r.index())
    print('-- loose pickups available in DO, not templates')
    for a in actors:
        if not a['cls'].startswith(('GI_Grenade', 'GI_Gun', 'GI_Proximity', 'GI_Sticky', 'GI_Electronic_Remote')): continue
        if a['index'] in templ or not in_do(a): continue
        if a['props'].get('bHidden') or a['props'].get('Base'): continue
        print(f"  {a['cls']} {a['name']} bb={a['props'].get('m_iOriginalBlackBoxID')} av={av(a)} hid={int(bool(a['props'].get('bHidden')))} {[round(v) for v in loc(a)]} base={a['props'].get('Base')}")

    # 6. DO spawner templates inside the map (a vis or out-of-bounds zone): may show in the world
    print('-- DO spawner templates inside a zone')
    for a in A:
        p = a['props']
        if not isinstance(p.get('m_arrStartingInventory'), str) or not in_do(a): continue
        r = Reader(bytes.fromhex(p['m_arrStartingInventory']))
        for _ in range(r.count()):
            t = by_idx.get(r.index())
            if not t or not loc(t): continue
            vis, oob = t['props'].get('currentZoneVis'), t['props'].get('currentZoneOoB')
            if vis not in (None, '@LevelInfo0') or oob not in (None, '@LevelInfo0'):
                print(f"  {a['name']} bb={p.get('m_iOriginalBlackBoxID')} {t['name']} {[round(v) for v in loc(t)]} vis={vis} oob={oob}")
