# Corpse ragdolls and bullet collision (Conviction_game.exe)

Found while making ConvictionCorpseHits (`mods/CorpseHits/`). The findings below come from static analysis, read-only reads of live game memory, and a diagnostic hook on the trace functions.

The first version of the mod only disabled the ragdoll removal timer, and the second added the layer patch (patch 1). Neither made settled corpses bleed. The diagnostic hook showed:

- While a guard falls, bullets hit his **upright collision capsule** (`pawn+0x2B8`, vt 0x10B905C, radius 25, half-height 90, keyframed, layer 10), not the ragdoll. When he lands the game clears `pawn+0x60 & 0x200`, so GetHavokLayer type 1 returns 6 and the capsule stops colliding. In vanilla the ragdoll was never bullet-hittable.
- With patch 1 the pistol trace returns the settled corpse, but the weapon's hit processing still spawns no impact (see "Weapon hit processing" below).

## Why corpses stop taking hits

Bullet traces are **Havok ray casts**, not UE2 cylinder checks. A pawn can only be hit through its Havok bodies: the capsule at `+0x2B8` while alive or falling, and the ragdoll bodies at `+0x29C`.

- `ULevel::SingleLineCheck` **0x7D7553** → `MultiLineCheck` **0x7D6B9C** → collision-world line check **0x884430** (zero extent: **0x88079C**).
  - SingleLineCheck: thiscall, 7 args `(Hit, Src, End, Start, Flags, Extent, a7)`, returns 0 on a hit.
  - MultiLineCheck: thiscall, 10 args `(Mem, End, Start, a4, a5, Flags, Extent, Src, a9, a10)`; returns an FCheckResult list (Next +0, Actor +4, Time +0x34). It drops hits on actors with `+0x64 & 0x200000` (dead) when the flags include **0x100000** ("ignore corpses").
- Ray layer from trace flags, **0x8C7A02**:

  | Trace flag | Ray layer |
  |---|---|
  | `0x20000000` | 0x16 |
  | `0x20000` | 0x1A |
  | `0x20` (UE2 `TRACE_OnlyProjActor`, projectile / bullet traces) | **0x15 = 21** |
  | `0x10000`, or low word `0xFFFF` / negative | 0x14 |
  | otherwise | the layer passed in (default 0x15) |

  `0x800000` + a physics object picks that object's own layer.
- `AActor::execTrace` 0x7E8153 → `AActor::Trace` 0x7E7442 maps script trace types to engine flags.
- Per-body candidate path: 0x87FDA2 (cdecl, 8 args: filter, phantom type `byte [c+0x18] == 2`, actor map 0x86247D, then 0x87FD25(src, actor, flags, …), which calls the vfuncs listed under "Trace post-filter"). Ray-hit helper 0x87FFBA (cdecl, 10 args); 0x87FC24(result, list) appends a result.

### The layer filter (patch 1)

- Collision filter: **`hkEGroupFilter`**.
  - It is the world's filter at `hkWorld+0x70`. Vtable 0x10E6838, plus sub-vtables at +8/+0xC/+0x10/+0x14.
  - It is a standard Havok group filter. Lookup table `uint32[32]` at **filter+0x34**.
  - Core check at **0x909320**: different or zero system group → `table[layerA] & (1 << layerB)`.
  - Ray check 0x909600: A = the body's filter info, B = the ray's.
- Table setup: **0x8C7495**, called from 0x8252BF and 0x8A330D when a world is created. It uses:

  | Address | Call |
  |---|---|
  | 0x9093E0 | `enableCollisionsUsingBitfield(a, b)` |
  | 0x909480 | `disable…Bitfield(a, b)` |
  | 0x909420 | `enableCollisionsBetween(i, j)` |
  | 0x909450 | `disableCollisionsBetween(i, j)` |

  Layer 21 is set up by:
  ```
  008C75F9  push 200000h ; push 190F70Eh ; mov ecx,esi ; call 9093E0
  ```
  The mask **0x0190F70E** leaves out layers **4, 7 and 11**. Layers 20 (mask 0x190FF9E) and 23 (0x190FF9C) include them.
- Ragdoll body layer = `GetHavokLayer(pawn, 0, …)` **0x8C7682**, type 0, checked in this order:

  | Condition | Layer |
  |---|---|
  | `bCollideActors` (`+0x6C & 0x800000`) off | 6 |
  | `+0x68 & 2`, or ragdoll vfunc +0x114 == 5 | 1 |
  | `!(+0x64 & 0x200000)` and ragdoll vfunc +0x114 == 1 | 3 |
  | `+0x64 & 0x100000` | 4 |
  | otherwise, `+0x68 & 0x4000` clear | **2** |
  | otherwise, `+0x68 & 0x4000` set | **11** (NPC ragdoll) |

  Layer 11 does not accept ray 21, so a settled NPC corpse's ragdoll is invisible to bullets.
- **Live table** (one level; layer: mask):

  | Layer | Mask | Layer | Mask | Layer | Mask |
  |---|---|---|---|---|---|
  | 0 | FFFFFFFF | 8 | 01B0B52D | 16–19 | 1 |
  | 1 | 067088B7 | 9 | 00B00001 | 20 | 01B0FF9F |
  | 2 | 02B08DBF | 10 | 01B0D52D | 21 | 0190F70F |
  | 3 | 04B08DB5 | 11 | 0090500F | 22 | 3 |
  | 4 | 0090300F | 12 | 00B00D11 | 23 | 01B0FF9D |
  | 5 | 0000858F | 13 | 00B00111 | 24 | 00B00501 |
  | 6 | 1 | 14 | 00B00C01 | 25 | 00008007 |
  | 7 | 009080AF | 15 | 02B005AF | 26 | B |
  | | | | | 27–31 | 1 |

- Settled corpses observed in memory: layer 11, motion type 4 (dynamic), 17 bodies in the world, `pawn+0x68 = 0xE018`.
- Where `+0x68 & 0x4000` is set: not found as a native `or`; it is probably an UnrealScript bool. The only native clear is at 0x5FCBC4.
- **Patch 1** (part of the mod's `BulletsHitCorpses`):
  - OR `0x800` into the imm32 of `push 190F70Eh` at **0x8C75FF**, giving 0x0190FF0E.
  - AOB at 0x8C75E8 (imm at +23): `68 00 00 10 00 68 9E FF 90 01 8B CE E8 ?? ?? ?? ?? 68 00 00 20 00 68 0E F7 90 01 8B CE E8`
  - Applied at DLL attach, so it takes effect when the next Havok world is built.
  - Confirmed in game: with it, the pistol trace returns the settled corpse.

### Weapon hit processing (patches 3 and 4)

- Pistol `AGI_Gun_Pistol_MP446` (vt 0xFB037C). The fire function 0x542047 calls 0x574EE4, which calls:
  - 0x5712C0: SingleLineCheck with flags **0xC9400004** (call at 0x571315); for penetration, MultiLineCheck 0x7D77C4 with 0x89400004.
  - 0x571407: hit filter (weapon vfunc 0x9C = 0x7E017D).
- **0x5402A8** processes the hits. Per-hit loop at 0x5403AF, stride 0x3C:
  - `0x53D4B5(actor)` (IsValidHitTarget, thiscall on the weapon, `ret 4`) → `0x53E593` damage (call at 0x5403BD).
  - Impact: `if ((actor+0x64 & 0x400 && actor+0x6B0 > 0) || (0x53D4B5(actor) [call at 0x5403FD] && 0x7E19F2(hit.material [esi+8]) > 0))` → `0x514BA3` (fill hit info) + `0x53CFAA(hitInfo, 0, 1, 1, 0, 0)` (impact / blood).
- **0x53D4B5** returns 0 when the weapon has `+0x854 & 0x400`, or the actor is dead and the weapon has `+0x85C & 0x20`. It then runs owner logic (owner = weapon+0x7C). For the player (`+0x64 & 0x100000`) it calls `0x56CF6F(owner, actor)`, which for NPCs (`+0x68 & 0x4000`) calls `actor->0x4BF4E9(player)` and `0x4C0C0C` (an enemy / alive test that probably rejects corpses).
- **0x53CFAA** gate, which skips the impact for a dead pawn that has landed:
  ```
  0053CFD4 test eax,200000h ; je 53CFF5
  0053CFDB mov eax,[esi] ; mov ecx,esi ; call [eax+2D0h] ; test eax,eax ; je 53CFF5
  0053CFE9 test word ptr [esi+60h],200h
  0053CFEF je 53D173          ; 0F 84 7E 01 00 00
  ```
- In that gate, vfunc 0x2D0 is AEAIPawn 0x4AA5EC = `(+0x68 >> 15) & 1`, so the skip condition is: dead, `+0x68 & 0x8000`, and `+0x60 & 0x200` clear. After the gate, if `0x788140(hit location)` is false (probably "not in view"), the impact is skipped 75 % of the time (`frand < 0.75`, constant 0xF3BB40). The effect is then looked up through `weapon+0x134` → 0x516248 and spawned by 0x510FEA.
- Damage on a corpse does nothing. 0x53E593 sends NPC hits to 0x59E82F + vfunc 0x5D4 = 0x4C23DA, which returns 0 at once unless `+0xA58 & 8`; corpses had `+0xA58 = 0x80080040`. Any extra blood therefore comes from the impact, not from damage.
- One bullet = SingleLineCheck, then (when the first hit is a pawn or another penetrable actor) MultiLineCheck on the same ray. For a corpse lying on the floor the list is `[corpse, floor actor (vt 0xFFA30C)]`: one blood impact plus one floor impact per bullet, the same as for a standing guard and the wall behind him (diagnostic log).
- **Patch 3**: NOP the 6-byte `je` at 0x53CFEF. AOB at 0x53CFDB (je at +20): `8B 06 8B CE FF 90 D0 02 00 00 85 C0 74 0C 66 F7 46 60 00 02 0F 84`
- **Patch 4**: redirect the call at 0x5403FD (impact branch only) to a wrapper. The wrapper calls the original 0x53D4B5 and returns 1 when that failed but the actor is dead (`+0x64 & 0x200000`) and has a ragdoll (`+0x29C`). AOB at 0x5403FA (call at +3): `57 8B CB E8 ?? ?? ?? ?? 85 C0 74 ?? FF 76 08 8B CF E8 ?? ?? ?? ?? 85 C0 7E`. The damage call at 0x5403BD is left alone.
- Live values seen: weapon `+0x854 = 0x130`, `+0x85C = 0x1812`; player vt 0xFFF134, `+0x64 = 0x300000`, `+0x68 = 0x2018`; corpse `+0x64 = 0x200000`, `+0x68 = 0xE018`, `+0xA58 = 0x80080040`, `+0x6B0 = 0`. AEAIPawn vt 0xFFDB2C.
- **Confirmed in game: patches 1 + 3 + 4 make settled corpses take hits and bleed.** In that test the wrapper's override never fired: the log had no `Impact allowed on corpse` lines, so 0x53D4B5 accepted the corpse by itself. This means patch 3 (the landed gate) was the missing piece, and `0x7E19F2(material)` is > 0 for ragdoll bodies. Patch 4 is kept as a fallback for other weapons or owners.

### Ragdoll removal timer (second, smaller cause)

- A dead NPC is appended to a corpse list at `manager+0x44C` (TArray, stride 0xC: `{pawn, restTime, flags}`) by the death code at **0x58FA78**.
- Pooled spawner NPCs (`pawn+0xA58 & 0x80000`, set at 0x6AFB4E) skip the list and keep their ragdoll. Most corpses seen in testing were pooled.
- Every frame **sub_586530(dt)** (called from 0x590C27) walks the list:
  - `IsRagdollAtRest(pawn)` **0x5575E6**: the ragdoll's root body is asleep in Havok (vfunc +0x90) and `0x84F487` reports no blend or motor work left.
  - At rest, `restTime += dt`; otherwise `restTime = 0`.
  - Once `restTime > [0x100B940]` (**5.0 s**):
    - `pawn->vfunc 0x3D0` returns the ragdoll to its pool, if pooled (0x4C0ADB).
    - Otherwise it calls `ragdoll->Term()` (vfunc +0x6C, which removes the bodies from the Havok world) and deletes the ragdoll.
    - Then `pawn+0x29C = 0`, and the corpse has no collision left at all.
- **Patch 2** (the mod's `RagdollRestSeconds`):
  - Redirect the disp32 of `comiss xmm0,[0x100B940]` at **0x58659A** to the mod's own float (FLT_MAX = never).
  - AOB at 0x586590: `F3 0F 10 46 04 F3 0F 58 45 08 0F 2F 05 ?? ?? ?? ?? F3 0F 11 46 04 0F 86 ?? ?? ?? ?? 8B 03 8B CB FF 90 D0 03 00 00`
  - Do not overwrite the 5.0 constant itself, because other code may share it.

## Actor / collision facts

| What | Where |
|---|---|
| `AActor::SetCollision(bool)` (one argument in Conviction) | 0x7E5117, vtable slot +0x120; native `execSetCollision` 0x7E6C32. Toggles `bCollideActors` = `[actor+0x6C] & 0x800000`, then notifies the physics objects at +0x29C (vfunc +0x80), +0x2A0 (0x8B25DC), +0x2B4 (vfunc +0x74) and +0x2B8 (0x86F0E5) |
| Actor physics objects | `+0x29C` URagdoll / UPhysicsObject, `+0x2A0`, `+0x2B4`, `+0x2B8` (upright collision capsule, vt 0x10B905C; bodies at +0x2C / +0x54) |
| `GetHavokLayer(actor, type, sub)` | 0x8C7682 (see the table above). type 0 = ragdoll body, type 1 = capsule body (needs `+0x60 & 0x200`, else 6; then 8 with `+0x64 & 0x100000`, else 10 with `+0x68 & 0x4000`, else 3), type 2 = the +0x2A0 object (0x17/0x15/0x18), type 3 = 6 or 0x14. A non-zero byte at `actor+0x57` overrides type 0/sub 0: 1→9, 2→7, 3→0xD, 4→0xE, 5→0xC |
| Trace post-filter | hit actor vfunc +0x98(flags) = 0x7E019A for AActor/AEAIPawn/player; source vfunc +0x9C(other, flags): AActor 0x7E017D, AEAIPawn 0x4BF43C, player 0x566049 |
| Havok filter info | body+0x2C = `systemGroup<<16 \| subsystem bits \| layer(0x1F)`; changes are pushed with `0x826082` (update collision filter on the entity) |
| Havok motion types (old numbering) | 4 = box-inertia dynamic, 6 = keyframed, 7 = fixed. `0x951BB0(type, …)` = setMotionType |
| Havok RTTI names | `hkWorld` (vt 0x10F7954), `hkRigidBody` 0x10E66C4, `hkEGroupFilter` 0x10E6838, `hk3AxisSweep`, `hkUnrealBroadPhaseBorder` (world+0x194) |

## URagdoll (vtable 0x10C07C4, parent UPhysicsObject 0x100BF2C)

| Slot | Address | Meaning |
|---|---|---|
| +0x5C | 0x8518E6 | build bodies and filter info (layer from GetHavokLayer(pawn, 0, 0)) |
| +0x6C | 0x8502AA | Term: remove bodies and constraints from the world |
| +0x80 | 0x84E3F2 | collision changed → SetMode(1) when `bCollideActors` is off |
| +0x90 | 0x84F153 | root body active? |
| +0xB0 | 0x850B7E | Freeze(0) / Unfreeze(1): sets FIXED and restores the saved motion types |
| +0x110 | 0x84DDFC | SetMode(byte at +0x2C): 1 = keyframed (alive, follows animation), 2/3/4 = dynamic; per body via 0x84DC28 |
| +0x114 | — | GetMode (used by GetHavokLayer) |
| — | 0x84F2F1 | recompute the layer for carried bodies (used by the human-shield setter 0x7EADEC; sub 3 → layer 0xF) |

The `NpcRemoveRagdoll` sequence job and native are at 0x69A5CC (job vtable 0x1016904).

## Live-memory helpers

`mods/CorpseHits/re/` holds read-only ReadProcessMemory helpers:

- `mem.py`: `read`, `u32`, `scan_dwords` (takes a list of values)
- `pawns.py`: `live_pawns` (returns a list), `state`

`mods/CorpseHits/diag/CorpseHitsDiag.cpp` is a temporary ASI with inline hooks on SingleLineCheck, MultiLineCheck, 0x87FDA2, 0x87FFBA and 0x87FC24. It logs rare traces and their hits. Keep it out of `scripts` normally, because the log grows large.

The world is reached from any rigid body as `body+8`. The filter is at `world+0x70`, and UBoolProperty objects have vtable 0xF459F4.
