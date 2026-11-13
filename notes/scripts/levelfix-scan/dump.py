"""Dump every actor of the Deniable Ops maps: class, name, BB, Availability, location, props.
usage: python -I dump.py <game dir> <out dir>"""
import os, sys, json, struct
from pathlib import Path
from collections import Counter
sys.path.insert(0, os.environ['SCC_TOOLS'])  # folder with banya_map.py / umd.py
from banya_map import Package, recover_archive

MAPS = {
    'C01_MafiaClub': 'maps/_coop/c01_mafiaclub.unr',
    'C02_Embassy': 'maps/_coop/c02_embassy.unr',
    'C03_Bunker': 'maps/_coop/c03_bunker.unr',
    'C04_ResearchBase': 'maps/_coop/c04_researchbase.unr',
    'T05_Docks': None, 'T06_Cemetery': None, 'T07_Jail': None, 'T08_SecretLabs': None,
}

game, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
only = sys.argv[3:]

def jsonable(v):
    if isinstance(v, bytes):
        return v.hex()
    if isinstance(v, dict):
        return {k: jsonable(x) for k, x in v.items()}
    if isinstance(v, list):
        return [jsonable(x) for x in v]
    return v

for m, mp in MAPS.items():
    if only and m not in only:
        continue
    members, src = recover_archive(game / 'src/system/UMDS' / f'{m}.umd')
    if mp is None:
        cands = [k for k in members if k.endswith('.unr') and m.lower() in k]
        print(m, 'unr candidates', cands)
        mp = cands[0]
    data, missing = members[mp]
    pkg = Package(data, missing)
    actors, fails = [], Counter()
    for e in pkg.exports:
        try:
            props, _ = pkg.properties(e)
        except Exception as ex:
            fails[e['class_name']] += 1
            continue
        vals = {}
        for p in props:
            k = p['name'] if 'array_index' not in p else f"{p['name']}[{p['array_index']}]"
            v = p['value']
            if p['kind'] == 5 and isinstance(v, int) and v:
                try:
                    v = f'@{pkg.reference(v)}'
                except Exception:
                    pass
            vals[k] = v
        actors.append(dict(index=e['index'], name=e['name'], cls=e['class_name'],
                           outer=pkg.reference(e['outer']) if e['outer'] else None,
                           flags=e['flags'], props=jsonable(vals)))
    (out / f'{m}.json').write_text(json.dumps(dict(map=m, unr=mp, missing=len(missing), fails=fails, actors=actors), indent=1), encoding='utf-8')
    print(m, len(pkg.exports), 'exports', len(actors), 'decoded', dict(fails.most_common(8)), 'missing ranges', len(missing))
