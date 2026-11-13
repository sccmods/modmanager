# Cheats: god mode, invisibility, the player's weapon-raise logic

## Native flags (used by the level scripts' SEQ jobs)

| Flag | Field | Writer | Readers |
|---|---|---|---|
| Godmode | EPawn **+0x698 bit 0x1** | `UESEQJobSetGodmode` (vt 0xF5977C) execute +0x60 **0x4D60AF**; parameter read +0x5C 0x4D60CC ("Godmode" 0x1004C68). Job +0x38 = target pawn, +0x3C bit 0 = value | IsGodMode **0x4AA5F6** = `+0x680 & 0x4000000 \|\| +0x698 & 1`; callers 0x4CFF68 (health), 0x4D1127 (regen, `RegenDelayGodMode`), 0x555576, 0x569FF6, 0x56D3D6, 0x4AA6F3. PlayerForceStanding also copies its job bit 4 into +0x698 |
| Invisible | Actor **+0x3D4 bit 0x40000** | `UESEQJobSetInvisible` (vt 0xF5989C) execute +0x60 **0x4D61C9**; parameter "Invisible" 0x1004C7C. 0x5148B6 sets it with a timer at +0x7AC; 0x51488x toggles it (console) | IsInvisible = AEPawn vtable **+0x618 0x4AA63F** (`+0x3D4 & 0x40000 \|\| +0x680 & 0x2000000`); AI perception tests at 0x53ACF1, 0x64CAB8, 0x64DE29, 0x65AF33 |

**Health with godmode** (0x4CFF1B, health component = `[pawn+0x668]`, health float +0x50, critical threshold int +0x60): damage that would bring a godmode *player* pawn (+0x64 bit 0x100000) to 0 sets health to **1.0** instead. So godmode alone leaves you on the near-death screen; ConvictionCheats refills health.

`convictioninputsretail.ini` can bind the `Invisible` / `Invincibility` console commands to keys (see [current-ini-edits.md](current-ini-edits.md)); their exec handlers were not located in the exe (likely script).

## Player weapon raise / lower (checked for the "near-enemy pose", not the cause)

- **Pawn +0xC22** gun-up override: 0 = automatic, **1 = forced down**, **2 = forced up**. Written by `UEPLSEQJobPlayerForceGunUp` (vt 0x1098D04, execute 0x7215C0: 2 / end 0x7215ED: 0), `PlayerForceGunDown` (vt 0x1098C74, 0x721527: 1), `PlayerForceStanding` (0x721B6C, job bits 0x400 → 1, 0x8000 → 2), geo-nav start 0x74F3A0 (0). Those PL jobs take a controller and use `[ctrl+0x5F0]` as the pawn.
- C22 = 1 also makes **0x56A722** (pawn: aim-allowed check, needs +0xA3F bit 1 and a weapon) return 0, so forcing it blocks aiming.
- **UMovementState +0x1E8 (0x6FAE4D)** recomputes pawn **+0xA40 bit 0x10000 = weapon lowered** every frame (state +0x5C = pawn, +0x78 = controller). The weapon is raised only by: pawn +0xA3F bit 1 (A3C bit 0x1000000, set by aim states 0x6F4259 / 0x6F5993 / 0x714A35 / 0x7523AA / 0x75DD1C), **controller +0x60C (fire input; setter ACharacterControl vtable 0xF6DB44 +0x530 0x4A5558)**, weapon +0x854 bit 0x4000, state +0xB0 > 0 (0.5 s timer re-armed while firing, 0x6F7658), state +0xB8 bit 1, state +0x174 bit 0x100; then C22 overrides. None of them depends on enemies.
- Also shared by UMarkExecutionState, UPartnerMovementState, UConstraintMovementState, UMarkExecutionMissState, UGunpointMovementState (same slot).
- WeaponUtilityState draw path +0x1F0 (0x71E3CA) sets request var 0x32 (gun up) unless C22 == 1 and no aim / fire.
- Anim request variables set by index with 0x7645A5 (int), 0x7645E7 (float), 0x764631, 0x76467B, 0x7646BD, 0x7646FF (lookup 0x764228; object +0x7C array of 0x1C-byte entries). No call site writes the MvVC graph variables `Stance` (4), `Attitude` (5: Normal / Search / Combat / Approach) or `SamSituation` (0x24: Default / Stealth / Action / DodgingBullets / CloserThanEver / Narrative) for normal movement with an immediate index; 0x24 is only written by geo-jump states (0x7054B6 / 0x705595) from their +0x230 (vfunc +0x218, -1 for jumps). The near-enemy pose is probably chosen inside the move manager; ConvictionCheats' pose diagnostics are there to find it at runtime.

## ConvictionCheats

Source: `mods/Cheats/`.

- Engine tick hook (UGameEngine vt 0x10B7FEC +0x5C), chained if already wrapped. It loads before ConvictionCheckpoints (alphabetical), which then chains behind it.
- Each tick: local controller (vt +0x128 0x796F8A) → pawn +0x388 (player pawn bit +0x64 & 0x100000); keys God (F10) / Invisible (F12) toggle; the flags are set on the pawn and cleared only if the plugin set them. RefillHealth keeps `[pawn+0x668]+0x50` at the highest value seen for that pawn.
- Refused in networked sessions (`[0x142DFC4] != 0`) unless Coop=1: a local flag desyncs the lockstep simulation.
- `[Diagnostics] Pose=1`: while invisible, logs changes of pointer fields of controller / pawn +0x300..+0x1400 that point to player state objects (object +0x5C == pawn; class from RTTI), and of pawn +0xA3C / +0xA40 / +0xA44 / +0xC22 and controller +0x60C.

## Cheat Engine table offsets

All entries below apply to the retail 1.04 exe.

| Entry | Injection point | AOB | Structure fact / patch |
|---|---|---|---|
| Bulletproof | +0x1104A3 | `8B 39 8B 88 68 06 00 00 E8` | Health = float `[[eax+0x668]+0x50]`; the script writes 1750 |
| Lock Ammo | +0x13F94D | `75 06 FF 8B 2C 08 00 00` | Ammo count = `[ebx+0x82C]` (the `dec` is skipped) |
| No Recoil | (AOB) | `F3 0F 11 86 A0 0C 00 00` | float `[esi+0xCA0]` = the weapon's current spread, not recoil (see [sights-accuracy-fov.md](sights-accuracy-fov.md)) |
| Execute On | +0x374238 | `7E 03 33 C0 40 C3` | Execute-ready check compares `[ecx+0x5C]` |
| Lock Points | +0x37B95D | `75 06 8B 46 74` | P.E.C. points |
| Undetectable (primary) | +0x297433 | `0F 8E C6 08 00 00 8B` | Patched to `E9 C7 08 00 00 90` (always takes the not-detected path) |
| Undetectable (secondary) | +0x2BA9EE | `75 65 8B 46 74` | Patched to `EB 65` |
| Portable EMP | near +0x14508C | `FF 8B 00 08 00 00` | Patched to `EB 04` (skips the charge decrement at `[ebx+0x800]`); nearby fields `[ebx+0x880]`, `[ebx+0x7F4]`, `[ebx+0x850]` |
| Online Challenges / All Challenges | +0xCD517 | `80 79 30 03 5F` | See below |

### Challenge record (`ecx` at +0xCD517)

| Offset | Meaning |
|---|---|
| +0x30 | byte status / level: 0, 1, 2; **3 = completed** |
| +0x33 | byte, set to 4 on completion |
| +0x34 | byte: 0 = single-stage ("sng") challenge |
| +0x35 | byte challenge id. "Online Challenges" only touches ids 0x13, 0x14 and 0x27 |
| +0x36 | byte |
| +0x3C | int, set to -1 on completion |
| +0x40 + 4·n | per-stage values (`[ecx+eax*4+40]`, with eax = +0x34) |
| +0x48 → +0x58 | progress copy |
| +0x4C | single-stage reward points |
| +0x54 | level-2 reward points (levels 0 and 1 are hard-coded as 1400 and 1000 in the script) |
| +0x58 | current progress |

When the script completes a challenge it also adds the reward to `[esi+0x5C]` and `[esi+0x60]` (the profile's P.E.C. point totals).

