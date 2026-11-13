import sys, xml.etree.ElementTree as ET
SKIP={'HideHUD','PlayerEnableButton','DisplayTutorial','PlaySound','SetCharacterVisibility'}
def short(s): return (s or '').replace('Repository::','').replace('Unreal::enums::','')
r=ET.parse(sys.argv[1]).getroot()
print('SEQUENCE', r.get('name'))
for el in r:
    if el.tag=='Task':
        cmds=[]
        for ci in el.iter('CommandInstance'):
            ps=[]
            for p in ci.findall('ParameterInstance'):
                v=p.get('data')
                if v is None:
                    b=p.find('.//*[@value]'); v=b.get('value') if b is not None else ''
                ps.append(f"{p.get('name')}={short(v)}")
            cmds.append(f"{ci.get('name')}({', '.join(ps)})")
        print(f"TASK [{el.get('name')}]" + (" FIRST" if el.get('first') else ''))
        for c in cmds: print('     ', c[:260])
    elif el.tag.startswith('Dependency'):
        ev=[f"{e.get('name')}" for e in el.iter('ExternalEventInstance')]
        extra={k:short(v) for k,v in el.attrib.items() if k not in ('name','start','true','false','sequence')}
        print(f"  {el.tag}: [{el.get('start')}] -> true:[{el.get('true')}] false:[{el.get('false')}] {ev} {extra}")
        for ci in el.iter('CommandInstance'):
            print('        cond', ci.get('name'), [short(p.get('data')) for p in ci.findall('ParameterInstance')])
