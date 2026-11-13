import re,sys
import os
# aiconfig.ini unpacked from the retail bak\Conviction.umd; set VANILLA_UMD_SRC to that src folder
src=os.path.join(os.environ["VANILLA_UMD_SRC"],"aiconfig.ini")
rows=[]
for ln in open(src,encoding='latin1'):
    s=ln.strip()
    if not s.startswith('m_astDiversionList=('): continue
    body=s[s.index('(')+1:s.rindex(')')]
    d=dict(kv.split('=',1) for kv in body.split(','))
    rows.append(d)
def short(d):
    f=lambda k:d.get(k,'').replace('AI_','').replace('AL_','').replace('RT_','').replace('IT_','').replace('IS_','').replace('AT_','').rstrip('f')
    return f"{f('eSoldierClass'):9} P{f('iPriority')} {f('eEventType'):32} {f('eAwarenessLevelMin')}->{f('eAwarenessLevelMax'):9} aw={f('fAwarenessValue'):4} r={f('fRange'):7} {f('eReactionType'):5} {f('eInvestigateType'):12} {f('eInvestigateSpeed'):5} {f('eActionType'):15} post={f('fPostInvestigateTime'):5} d={f('fMinDelay')}-{f('fMaxDelay')} cmb={f('bReactInCombat')} lkp={f('fMinLKPDistanceRatio')} ign={f('fIgnoreTimeAfterGunFire')}"
if __name__=='__main__':
    for d in rows:
        if d.get('eSoldierClass')=='BSC_None' and float(d.get('fRange','0').rstrip('f'))==0 and 'CIT' in d.get('eEventType',''): continue
        print(short(d))
    print(len(rows),'rows')
