# More enemies per area (ConvictionMoreGuards)

Source: `mods/MoreGuards/`.

Where the vanilla limits come from:
- The "10 starting / 20 total" are map properties of each Hunter spawner: `m_iInitialWaveNb=10`, `m_iTotalNPCNumber=20` (properties stored in the map packages).
- `m_iMaxActiveNpcs=12` comes from HunterMatchManager.ini.

None of them is an engine cap. Spawned pawns go into TArrays, and the SpawnManager spawns actors on demand.

## AECoopSpawner fields

| Offset | Field |
|---|---|
| +0x38C | Flags: bit0 enabled, bit1 detection reinforcements sent, 0x20 grouped, 0x80 random initial, **0x200 spawn-group caps**, 0x400 reinforce on detection, 0x800 reset on vanish |
| +0x390 | Total pool (m_iTotalNPCNumber; -1 = unlimited; counts down) |
| +0x394 | Initial wave (m_iInitialWaveNb) |
| +0x398 / +0x39C | Wave size / kills for a new wave |
| +0x3A0 | Spawn points |
| +0x3B0 / +0x3C0 | Initial groups / reinforcement groups (TArrays) |
| +0x420 | Detection reinforcement size |
| +0x430 / +0x434 | Live pawns |
| +0x444 | Pending spawns |
| +0x448 | Max active (m_iMaxActiveNpcs) |
| +0x4D0 / +0x4D4 / +0x4D8 / +0x4E0 | Hunter solo ratios: initial, wave, total, kills |
| +0x4DC | Hunter solo detection reinforcement (float, copied to +0x420 at start) |
| +0x4E4 | MultiBB: saved +0x390, restored by the reset 0x6B09C1 |

## Functions

| Address | What |
|---|---|
| **0x6AD807** | Spawn count = `min(initial or wave, pool, max active - alive)` |
| 0x6ADDA5 | Spawn loop: 1 per tick; failed spawns stay pending |
| 0x6ADEB1 | Detection reinforcements |
| vf+0x4A0 | Start. Coop/Spy 0x6AF9DE; Hunter 0x6B0672 (applies the solo ratios); MultiBB 0x6B09B0; FaceOff 0x6B04FE (applies density) |
| vf+0x168 | Init, 0x6AFEB8 in all five classes |

## Spawn limits

A spawn point (0x6AD976) is usable when:
- it is enabled,
- at least 1 s has passed since its last spawn (+0x4C8),
- its state +0x3D0 ≠ 2,
- and, if it is linked to a patrol, no live pawn is already on that patrol.

Group caps (spawn group +0x3AC cap vs +0x3E4 active, 0x6A20AF) are only enforced when flag 0x200 is set.

## Plugin

- It replaces vtable slot +0x168 of Coop 0x104D834, FaceOff 0x104DD2C, Hunter 0x104E224, MultiBB 0x104E71C and RussianSpy 0x104EC14. DeniableOpsNPCs hooks the 0x6AFEB8 entry instead; the two work together.
- After init it rewrites the fields of the spawners the current mode uses: Hunter classes in modes 1 and 5, FaceOff in mode 4, Coop/Spy in mode 2.
- Each value takes keep / n / x<f> / +n / auto / unlimited.
- Defaults: Hunter and Infiltration get x2 initial and x2 total, MaxActive auto, ScaleGroups 1 (IgnoreGroupCaps 0; see below).

`ConvictionMoreGuards.log` (Log=1) has one line per spawner.

## Checkpoint reloads re-run the spawner init

Reloading a checkpoint calls vtable +0x168 (0x6AFEB8) again on the **same** spawner objects, in the same level (same addresses, same LevelInfo). The count fields come back from the checkpoint with the values the plugin wrote at level start. The first build scaled them again on every reload: Initial / Total / MaxActive went 10/20/12 → 20/40/20 → 40/80/40 (seen on C01_MafiaClub, where the final area had 80 enemies). The plugin now keeps a table keyed by (spawner, GetLevelInfo()) with the map's original values and what it wrote. When init runs again and +0x394 still holds the written value, it starts from the originals again. ConvictionDeniableOpsNPCs is reload-safe in the same way: it replaces +0x410 rather than appending, and skips Last Stand swap presets that are already listed.

## Spawn group quotas (why caps-off emptied the Banya plaza)

Initial spawn-point choice (0x6AE0xx) runs three passes:
1. Any group's spawn point in state `+0x3D0 == 1` (forced).
2. Only with spawner flag 0x200: groups that are enabled (`+0x3DC & 1`, 0x6A1F9A), below their **minimum** (`+0x3E4 < +0x3A8`, 0x6A20CB) and below their maximum (`+0x3E4 < +0x3AC`, 0x6A20AF) get a random spawn point of theirs.
3. Groups from a random start, each one enabled and (no caps, or below its max).

Pass 2 is what puts the designed number of guards in each spot. `IgnoreGroupCaps=1` cleared 0x200, which skipped it. The extra enemies then went to whichever group had usable points; patrol-linked points take only one pawn each. On C01 BB2 everyone ended up inside and the plaza was nearly empty.

The plugin now keeps caps on and scales each group's min by initial/initial0 and its max by the largest of the initial, max-active and total factors. This covers the initial groups (`+0x3B0`) and the reinforcement groups (`+0x3C0`), and it is reload-safe with the same (object, level) table. `ScaleGroups=1`, `IgnoreGroupCaps=0` are the defaults.
