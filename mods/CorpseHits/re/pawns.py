import sys; sys.path.insert(0,'.')
import mem, struct
AIPAWN=0xffdb2c; PLAYER=0xfff134; RAGDOLL=0x10c07c4
def live_pawns():
    r=mem.scan_dwords([AIPAWN,PLAYER])
    pl=[p for p in r[PLAYER] if mem.u32(p+0x130)]
    lvl=mem.u32(pl[0]+0x130)
    return pl[0], lvl, [p for p in r[AIPAWN] if mem.u32(p+0x130)==lvl]
def state(p):
    rag=mem.u32(p+0x29c)
    loc=struct.unpack("<3f",mem.read(p+0x94,12))
    s=dict(rag=rag, f6c=mem.u32(p+0x6c), f60=mem.u32(p+0x60), f64=mem.u32(p+0x64), f68=mem.u32(p+0x68),
           phys=mem.read(p+0x44,1)[0], a58=mem.u32(p+0xa58), loc=tuple(round(x) for x in loc),
           p2a0=mem.u32(p+0x2a0), p2b8=mem.u32(p+0x2b8))
    if rag and mem.u32(rag)==RAGDOLL:
        n=mem.u32(rag+0xa4); arr=mem.u32(rag+0xa0)
        s.update(mode=mem.read(rag+0x2c,1)[0], f30=mem.u32(rag+0x30), nb=n)
        if n and arr:
            b=mem.u32(arr)
            # hkpWorldObject: +0x8 world ptr (guess), +0x2c filter info, +0xa8 motion type
            s.update(b0=b, b0world=mem.u32(b+8), b0filt=mem.u32(b+0x2c), b0motion=mem.read(b+0xa8,1)[0])
    return s
if __name__=="__main__":
    pl,lvl,ps=live_pawns()
    print("player",hex(pl),"level",hex(lvl),"ai",len(ps))
    for p in ps:
        s=state(p); print(hex(p), {k:(hex(v) if isinstance(v,int) and v>255 else v) for k,v in s.items()})
