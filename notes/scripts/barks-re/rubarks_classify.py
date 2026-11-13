"""Flag Russian bark lines that assume two intruders (plural "them/they", "the other one", hostage
lines, ...). usage: python rubarks_classify.py transcripts.json review.txt
Prints / writes every line with its flag reasons; the final exclude list is hand-reviewed from it."""
import sys, json, re
d = json.loads(open(sys.argv[1], encoding='utf-8').read())
PATS = [
    r"\bthem\b", r"\bthey\b", r"\bthey'?(re|ve|ll|d)\b", r"\btheir\b", r"\bthemselves\b", r"\bthose\b",
    r"\bboth\b", r"\btwo\b", r"\bpair\b", r"\bpartner", r"\bbudd(y|ies)\b", r"\bfriends?\b",
    r"\bother one\b", r"\banother one\b", r"\bthe other\b", r"\bone of (them|you)\b", r"\bleaves one\b",
    r"\bone (more|left|down)\b", r"\bthe rest\b", r"\byou (two|guys|both)\b", r"\bsecond one\b",
    r"\baccomplice", r"\bteam\b", r"\bguys\b", r"\bor (he|she)\b", r"\b(he|she)('s| is) (dead|next)\b",
    r"\bhis (friend|buddy|partner)\b", r"\bsave (him|her)\b", r"\bhelp (him|her)\b",
    # plural insults / nouns aimed at the intruders ("nice try, assholes")
    r"\b(assholes|bastards|idiots|fools|punks|cowards|intruders|spies|americans|dogs|pigs|rats|morons|"
    r"pricks|shits|fuckers|motherfuckers|bitches|scum|amateurs|heroes|ghosts|clowns|boys|ladies|gentlemen)\b",
    r"\byou (people|\w+s)\b", r"\ball of you\b", r"\beach other\b", r"\bwe've got (two|company)\b",
    r"\bmore than one\b", r"\bseveral\b", r"\banyone else\b",
]
rx = [(p, re.compile(p, re.I)) for p in PATS]
out = []
for k, v in d.items():
    if v['state'].startswith('ONO_') or '&ONO_' in k:
        continue
    txt = f"{v['text']} || {v.get('med', '')}"
    hits = sorted({p for p, r in rx if r.search(txt)})
    out.append((v['state'], k, v['text'], v.get('med', ''), hits))
out.sort()
with open(sys.argv[2], 'w', encoding='utf-8') as f:
    for st, k, t, m, h in out:
        f.write(f"{'*' if h else ' '} {st:<24} {k}\n      turbo: {t}\n      med:   {m}\n" + (f"      hits: {' '.join(h)}\n" if h else ''))
print(len(out), 'non-grunt lines,', sum(1 for o in out if o[4]), 'flagged')
