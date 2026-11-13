# Level fixes (Deniable Ops maps)

Findings from writing ConvictionLevelFix (`mods/LevelFix/`) and from scanning the eight Deniable Ops maps (`notes/scripts/levelfix-scan/`). Addresses are `Conviction_game.exe` VAs (base 0x400000). Not tested in game yet.

## How the mod applies a fix

- **Hook:** AEchelonLevelInfo vtable **0x1000FB4** slot **+0x554** = `0x594270`, post-hooked.
  - It reads mode `[[LI+0x7FC]+0x3FC]`: 0 SP, 1 Hunter, 2 co-op story, 3 Last Stand, 4 Face-Off, 5 Infiltration.
  - It runs `0x4CD13A(mode)` on every actor of `[LI+0x1028]` (count +0x102C). On co-op levels that tests Availability at obj+0x140 with `0x7E07F6`, then enables (`0x4CD026`) or disables (`0x4CC86B`) the actor.
  - It then calls `SetCurrentGameMode` `0x7C8C29`.
- **Callers:** LoadMap `0x7A0800` (call at 0x7A11F3), plus `0x4EF8C3` / `0x4EF8D5`.
  - LoadMap takes the checkpoint baseline later (0x7A1A6A), so the fixes should be part of the baseline. Unconfirmed in game.
  - The hook can run more than once per level, so Move remembers where it put each actor and skips actors already there.
- **Map name:** the name of the top outer of LevelInfo's outer, as an FName. The text comes from `0x45BBCC` with `[0x14180B0]`.
- **Actors:** `StaticFindObject 0x44E286(nullptr, LI outer, name, 0)`. The result must have the same outer.
- **Property offsets:** each comes from the UProperty object, at +0x44. `Engine.Actor.Location` must give 0x94 and `Rotation` 0xA0 before `AmbientPlaySound` / `AmbientStopSound` are trusted.
- **Move** works the way USEQJobSetLocation's execute (`0x8AC004`) does:
  1. `0x7E1252(actor; &vec, 0)`
  2. actor vfunc +0xE0
  3. `0x84B330(actor)`
  4. if `[actor+0x29C]` is set, its vfunc +0xBC(1) (physics teleport)
- **Silence:** clears both ambient sound fields, then stops the playing copy the way USEQJobStopSound (`0x8ACF7D`) does: `[GetEngine()+0x48]` vfunc +0x74(actor, sound, 0.0, 0).
- **Co-op:** the fixes depend only on map, mode and INI, and are applied at the same point of the load on both PCs. The mod is `server`, because Move changes the simulation.

## Spawner weapon templates

Coop spawners hold their guards' weapons as template actors placed in the level:
- `m_arrStartingInventory` is at +0x3FC, count +0x400.
- The other template arrays are at +0x3B0, +0x3C0, +0x3D0 and +0x410.

When a guard spawns (`0x6AEF07`), the spawner picks a template. It calls the template's vfunc +0x6B0(0) to make a copy, then adds the copy to the pawn's inventory (pawn vfunc +0x6B4, then +0x5C).

- The template itself stays where it was placed.
- Designers keep templates out of sight: above the ceiling, under the floor, or in the void.
- Their zone fields show where they ended up:
  - `currentZoneVis` and `currentZoneOoB` both `LevelInfo0`: outside the map.
  - Either one set to a real zone: inside the map.
  - Vis `LevelInfo0` with an OoB zone set: inside a wall or floor.
- Hiding a template might carry over to the copies, so the mod moves templates instead of hiding them.

### Mafia Club, section 4 (BB3)

- ECoopHunterSpawner_3 (also used by ECoopFaceoffSpawner_3) keeps all 11 templates at floor height z -448: Shotgun500_27-29, UMP45_14-16, G36C_15-18, Frag_21.
- Every other spawner on the map keeps its templates at z 0. Here z 0 is above the ceiling (-296).
- Frag_21 sits at x -14472, past the end of the gun column (-14456), and is the grenade seen sticking out of the wall. It is the only unhidden grenade in BB3 that is not inside a weapon stash.
- Fix: move all 11 templates by +448 in z.

## Ambient sounds of story-only scenes

`DareStudio.Play_Rnd_sfx_JunkieProstitutes` (women's moans and coughs) is the ambience of the co-op story women.

- **Story-mode sources:** sequences se169_spec_WomenOnMattress (ESoundTrigger_21/22/23) and Init_GameMode_Story_2 (ESoundTrigger_14). Both run only in story.
- **Mafia Club BB4:** these actors have it as their own `AmbientPlaySound`, in every mode:
  - SM_C01_Mattress_01_594, _387 and _576 (tag StaticMeshActor_se169_Mattress_C)
  - ESoundTrigger_26, next to the story-only sofa SM_C01_ClubSofa3Seat_02_448
- **Jail (T07, Deniable Ops only), BB0:** six mattresses copied from Mafia Club kept the same sound: SM_C01_Mattress_01_15, _2065, _13, _3, _2 and _471.

## Scan results not fixed yet (to check in game)

Spawner templates in Deniable Ops modes that sit inside the map ("template" = guard weapon template, see above):

| Map | Section | Spawner | Templates | Where |
|---|---|---|---|---|
| Mafia Club | 3 (BB2) | Hunter/FaceOff 0 | 11; Shotgun500_12-14 at z 120 | corridor zone; floor 0, ceiling 336 |
| Mafia Club | 5 (BB4) | Hunter/FaceOff 4 | Shotgun500_35-37 at z -536 | in a wall or floor (others at z 0) |
| Embassy | 5 (BB4) | Hunter/FaceOff 4 | 10 at z ~1434 | vis zone 429 |
| Embassy | 4 (BB3) | Hunter/FaceOff 3 | 11 at z 880-888 | in a wall or floor |
| Bunker | 2 (BB1) | MultiBB Hunter 0 | 11 at z 1288 | in a wall or floor |
| Bunker | 3 (BB2) | Hunter/FaceOff 0 | 10 at z 35-42 | vis zone 202 |
| Bunker | 4 (BB3) | Hunter 2 | Frag_25 at z -414 | vis zone 317 |
| Bunker | 5 (BB4) | Hunter 3 / FaceOff 4 | 11 at z ~1620 | vis zone 459 |
| Research Base | 5 (BB4) | Hunter 2 / FaceOff 4 | 11 at z -333 | vis zone 371 |
| Research Base | 3 (BB2) | FaceOff 0 | 11 at z -2136 | in a wall or floor |

The DLC maps (T05-T08) keep their templates outside the map.

Other leftovers in Deniable Ops modes:

- **Occluders for story-only doors** (FakeDynamicOccluder `m_pRealDynamicOccluder`, door availability SC):
  - Mafia Club: GI_Door_Metal_13, GI_NonInteractiveDynActor_605
  - Embassy: GI_Door_MonsterCloset_12
  - Bunker: GI_Door_Metal_8 and _9
- **AI links to story-only actors:**
  - Bunker: EAccessNode_177 → DoubleDoorFrameObject_1 (SC).
  - Rally and patrol points: Mafia Club EAICoopSpawnPointGroup_48 and PatrolPoint_393; Embassy PatrolPoint_178, _709, _741 and _935; Bunker PatrolPoint_456; Research Base, 13 EAICoopSpawnPointGroups whose rally points are story-only EAIAttractionPoints.
  - A disabled actor still exists, so these may be harmless.
- **Research Base:** GI_NonInteractiveDynActor_377 / _378 (SCF, so also in Face-Off) are based on the story-only _306 / _307.
