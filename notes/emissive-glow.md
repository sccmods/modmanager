# Emissive (glowing) materials and the player's light state (ConvictionShadowGlow)

Static RE of LeadD3DRender (timestamp 0x4C097A39) / Lead3DEngine, confirmed with read-only memory reads of the running game (a Deniable Ops map, local player AEPlayerPawn). Scripts: `scripts/emissive-re/` (`mem.py` read-only process reader, `rtti.py`, `census.py` material census by vtable, `nodes.py` GeomNode → actor → materials, `props.py` property-table decoder, `da.py` disassembler).

## Material types with a glow

Each l3d material type registers a reflected property table (name, offset in its `*MaterialProps`, type). Decode one with `props.py <LeadD3DRender.dll> <fn rva> <len>`; the builder function is found from the `XxxMaterialProps` string xref.

| Type | Glow properties | Shaders |
|---|---|---|
| **EmissiveMaterial** (table 0xD17E) | +0x4C EmissiveScale, +0x50 colour (float3, written by setup), +0x60 DiffuseColorHSB, +0x6C FlickerMinScale | cEmissive c9 / cEmissiveMask c10 family |
| **BackpackMaterial** (0xA1A0) | +0xC4 Emissive Map, +0xD4 Emissive Color (RGB bytes), +0xEC Emissive Strength | the 32 ps_3_0 with `sEmissive` s3 / `cEmsvCol` c6 (emissive = c6 · c0.w · sEmissive.y²) |
| Particle (0x14C7F) / VolumetricParticle (0x174F1) | Emissive Scale / Exposure Adjust / Power | particle shaders |
| LightBeam (0xFDF4) | EmissiveScale +0x4C | |
| StateMaterial (0x163CB) | none itself: Default / Off / Damaged / Destroyed / Malfunction / Implode sub-props at +0x4C..+0x60 | |

Basic / Skin / Cloth / Hair / Eye / Gadget materials have no emissive term.

Live census on the test map: 614 Basic, 112 Cloth, 81 Skin, 60 Emissive, 39 State, 12 Gadget, 11 Eye, 7 Hair, **0 Backpack**. The player's model listed `Skin, Basic, Emissive, Basic, Basic`; none of the carried guns / gadgets had an emissive material.

## The per-node emissive multiplier: GeomNode +0x154

Material setup = Impl vtable slot 3, `void __stdcall(view, ctx)`, `[ctx]` = l3d::GeomNode, `[ctx+0x14]` = props.

- EmissiveMaterialImpl setup **+0xCDC4**: `I = [[ctx]+0x154] * props+0x4C` (0 unless `[view+0x6198] & 0x2000`), `max(I, FlickerMinScale)`, colour × I → PS c0..c1.
  - **The floor matters**: the player's goggle EmissiveMaterial has EmissiveScale 5.0 and FlickerMinScale 3.5, so node +0x154 = 0 still leaves 70 % glow (live: c0 1.25 → 0.88 at +0x154 = 0.571). Code at +0xCE50: `mov eax,[ebp+0C]; mov eax,[eax]; movss xmm0,[eax+154h]; mulss xmm0,[esi+4Ch]; (+0xCE62) movss xmm1,[esi+6Ch]; comiss xmm1,xmm0; jbe +0xCE6F; movaps xmm0,xmm1; (+0xCE6F) mulss xmm0,[0x100485F4]`. eax = node, esi = props at +0xCE62.
  - Backpack (+0x9ED9) has no floor: just `node154 * Emissive Strength` → props +0x58.
- BackpackMaterialImpl setup **+0x9E59**: `[[ctx]+0x154] * Emissive Strength (+0xEC)`.
- Also read at +0x13860 (particle c9.x), +0x16EB6 (volumetric particle), +0xF891 (light beam). No other renderer read of +0x154.
- GeomNode constructor (Lead3DEngine ~0x29B50) sets it to 1.0. Several exe functions write a +0x154 (unverified which are GeomNodes; probably light-linked meshes, e.g. lamps that turn off). On the player's node it stayed 1.0 over the sampling.
- So writing a node's +0x154 dims or boosts that one object's glow without touching shared material props.

## GeomNode (Lead3DEngine, vtable +0x3F75C, size 0x180)

| Off | |
|---|---|
| +0x04 | name CRC |
| +0x10 | user data = owning AActor |
| +0x14 / +0x18 | node links |
| +0x2C | l3d::Geometry (+0x10 ULeadMesh) |
| +0x30 | l3d::Skeleton |
| +0x44 | HGrid; +0x54 Zone; +0x58..+0x68 spatial-cell neighbour links (not attachments) |
| +0x70.. | world matrix (+0xA0 translation) |
| **+0x100 / +0x104** | material props array / count (pairs: props, 0) |
| +0x124 | OccluderNode |
| **+0x154** | emissive multiplier (float) |

## Actor side (Conviction_game.exe)

- Actor **+0x360** = its GeomNode (light actors: a LightNode there, check the vtable).
- Actor **+0x7C** = Owner (inventory items, goggles, guns → the player pawn; +0x39C also the pawn for AGI_* items).
- Actor +0x134 = ULevel; **ULevel +0x28** = Actors TArray (data, count, max; many null entries). ULevel +0x10 is a different array.
- Local player: `[[engine+0x19C]+0x254]` = controller (GetLocalController 0x796F8A), +0x388 = pawn.

## Player light state

- **+0xA3C bit 0x200 = HIDDEN** (set = in shadow; easy to get backwards, an early build of the mod did). Light update (AEPlayerPawn, runs if `+0xA44 & 0x40`): raw bit `+0x67C bit 3` = hidden (with a forced override from the spawner 0x5840EE when `[0x5817C7()+0x38C] & 0x100`). On a change it calls **0x56B233** = 0x8333E0(**1.0**, fade +0x1108), the black-and-white filter fading *in*, then sets bit 0x200 at 0x56D4D7; or **0x56B326** = 0x8333E0(0, fade +0x110C), filter out, then clears it at 0x56D4FB. +0x64 bit 0x10000000 skips the filter calls but the bit is still updated.
- 0x8333E0 → 0x833357 is the black-and-white filter transition.
- Live: +0xA3C bit 0x200 and +0x67C bit 3 flipped together as the player moved; fades +0x1108 / +0x110C were 0.5 s.

## ConvictionShadowGlow

Source: `mods/ShadowGlow/`.

- Engine tick hook (UGameEngine vt 0x10B7FEC +0x5C, chained). Each tick it walks ULevel +0x28, takes player pawns (+0x64 bit 0x100000) and actors whose owner chain (+0x7C, 4 deep) reaches one, and writes node +0x154 = game value × factor. The factor fades toward `Lit` (bit 0x200 clear, in light) or `Dark` (bit 0x200 set, hidden); it is 1.0 while the light system is off (+0xA44 bit 0x40 clear).
- A value the game writes is taken as the new base. Objects that stop belonging to a player get the base back. Destroyed actors are dropped without touching memory.
- Checks: exe light-update bytes, LeadD3DRender +0xCE50 / +0x9ED4 (the +0x154 reads), the GeomNode vtable's RTTI name.
- INI `[Glow] Enable, Lit (0 %), Dark (100 %), FadeOut 0.35 s, FadeIn 0.6 s, Gear, CoopPartner`, live reload.
- Render-only, so co-op safe.
- **Floor hook**: writing +0x154 alone only dims the goggles to ~70 % (the FlickerMinScale floor above). So the 5 bytes at LeadD3DRender **+0xCE62** become a jmp to a cave: `movss xmm1,[esi+6Ch]`, then if eax is in a lock-free node table (written each tick by the game thread: node, factor) `mulss xmm1, factor`, back to +0xCE67. World lamps keep their floor. Patched under the shared `Local\ConvictionCodePatch` mutex ([lead3d-renderer.md](lead3d-renderer.md)).
- Open questions: whether the renderer batches several nodes per material setup (then nodes sharing a material would share one +0x154); whether every Deniable Ops skin's lights are EmissiveMaterial or Backpack (both are covered).
