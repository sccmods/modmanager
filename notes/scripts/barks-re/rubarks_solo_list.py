"""Build the [SoloExcludeBarks] INI section from the transcripts and the hand review.
usage: python rubarks_solo_list.py transcripts.json flagged_compact.txt out.ini.txt
Rule: exclude a line when it assumes more than one intruder ("they/them" meaning the players, "you two",
plural insults, "the other one", "another one", hostage / partner lines). Kept: "they" = the guards' own
side (maintenance, cops, Azeris, Lesovsky's people), singular "they" ("whoever it is, they..."),
"my friend" said to the player, "he's dead" about a body, "level two"."""
import sys, json, re
d = json.loads(open(sys.argv[1], encoding='utf-8').read())
flag = [l.split(' ', 2) for l in open(sys.argv[2], encoding='utf-8').read().splitlines()]
# Flagged lines that stay allowed (indexes into flagged_compact.txt; see the review notes above).
KEEP = {0, *range(94, 101), 102, 103, 105, *range(109, 118), 124, 126, 158, 160, 161, *range(163, 201),
        219, 265, 274, 296, 387, 392, 437, 440, 445, *range(448, 454), *range(457, 467), *range(468, 482), 483}
# Lines the keyword pass missed, found by the second sweep.
EXTRA = ['CO_DEKNOCG_07 RUTUG2', 'CO_DEKNOCG_08 RUTUG2', 'FIG_GDETEC&ST-C01_04 RUSOL1',
         'PCO_LFS_A&ST-C02_02 RUSOL1', 'PCO_LFS_A&ST-C03_03 RUSOL1', 'PCO_LFS_A&ST-C04_08 RUSOL2',
         'PCO_LFS_A&ST-C02_03 RUTUG1', 'PCO_RDB_G&ST-C02_03 RUTUG2']
# Co-op states where every line is about the second player (hostage, partner killed / vanished).
STATES = {'CO_CHK_DWE', 'CO_CHK_SHO', 'CO_CHK_WAI', 'CO_KILLSWI', 'CO_PVANISH'}
def short(k):
    s = re.sub(r'^PLAY_AI_(RUSOLD|RUTHUG)_', '', k)
    return re.sub(r'_01(RUSOL|RUTUG)(\d)_\w+$', r' \1\2', s)
by_short = {short(k): k for k in d}
excl = set()
for i, (n, a, b) in enumerate(flag):
    if int(n) not in KEEP:
        sid = a + ' ' + b.split(' ::')[0]
        excl.add(by_short[sid])
for e in EXTRA:
    excl.add(by_short[e])
for k, v in d.items():
    if v['state'] in STATES:
        excl.add(k)
rows = sorted(excl, key=lambda k: (d[k]['state'], k))
with open(sys.argv[3], 'w', encoding='utf-8', newline='\r\n') as f:
    f.write('[SoloExcludeBarks]\n')
    st = None
    for k in rows:
        if d[k]['state'] != st:
            st = d[k]['state']; f.write(f'; ---- {st}\n')
        t = d[k]['text'].replace('\n', ' ').replace('=', '-')
        t = t.encode('ascii', 'ignore').decode()  # the INI is read as ANSI
        f.write(f'{k}={t}\n')
print(len(rows), 'excluded of', len(d))
import collections
print(collections.Counter(d[k]['state'] for k in rows).most_common())
