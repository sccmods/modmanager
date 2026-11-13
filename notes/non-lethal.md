# Non-lethal takedowns (knockout)

Conviction has a complete knockout takedown, with prompt, animations and result. It is used only for Police-class NPCs (the Banya raid SWAT). **ConvictionNonLethal** (`mods/NonLethal/`) adds a knockout key that triggers it on any guard.

## The knockout takedown: pawn vfunc +0x730 "IsNonLethalTarget"

AEAIPawn / AEAICitizenPawn / AESecurityDevicePawn +0x730 = **0x4B4A46**. It returns 1 when `m_iNPCClass` (+0xA50) == 1 (Police), or when +0xA64 == 1, or when `m_bForcedFriendly` is set. Callers (call site → return address):

| Call | Return | Caller | Effect when true |
|---|---|---|---|
| 0x755AD1 | 0x755AD7 | PrepareAttackState +0xFC (0x755A8F) | button tip **0x84 Knockout** (else 0x32 / 0x45 / 2) |
| 0x7566E1 | 0x7566E7 | PrepareAttackState start | state +0x1C4 = +0x1C4 OR 0x100 |
| 0x75BC09 | 0x75BC0F | UStealthKillState anim setup 0x75BB08 (vt 0x10A6064 +0x1E0) | anim variable **0x57 (HitType) = 2 (NonLethal)** |
| 0x703F3C | 0x703F42 | death-from-above setup 0x703E47 | anim variable 0x1F = 1 |
| 0x704587 | 0x70458D | death-from-above prompt 0x704564 | 0x84 Knockout (else 0x71) |
| 0x73F2F1 | 0x73F2F7 | ledge prompt 0x73F2DD | 0x84 Knockout (else 0x71) |
| 0x7772D2 | 0x7772D8 | mark manager 0x777252 | mark entry flag 4 → HUD **`NonLethal`** marker |
| 0x4BF53A, 0x4BF56B | +6 | execute checks 0x4BF4E9 / 0x4BF547 | target cannot be executed |
| 0x53EAD0, 0x54282F | +6 | result ignored | — |

So the `NonLethal` Mark & Execute icon is this same flag: a target you can knock out but not execute.

**Animation choice.** (Graph format, pools and the real file: see "Move graph" below.) `data\Animations\MoveMgrNamed.bin` is the named copy of the move-manager graph, big-endian with length-prefixed names (`MvMg`, `MvVC`, `MvGr`, `MCEE` / `CENE` blocks); `scripts/nokill-re/mvvc.py` reads its enum table. Its groups `Lethal` and `NonLethal` test variable 0x57 of enum type `HitType` (Normal, Spin, NonLethal). The `NonLethal` group holds `sam_h2h_pregrabstnd{1,3,5,7}_nonlethalkill1_npc*oneh_b_{0,1}` with `npc_h2h_pregrabbedstnd*_nonlethalkilled*_sam1{oneh,noh}_b_1` (b_0 = Sam empty-handed, b_1 = pistol drawn). Other StealthKill anim variables set at 0x75BB08 via 0x7646BD / 0x7645A5 / 0x7645E7: 0x8C = 3, 0x56 (`SpeedType`) = 2 when fast, 0x5C = height difference, 0xE = random 0..100, 0x30 = the target weapon's +0x83C, 0xA4 = the player weapon. The anim request id is 0x1BB (0x769038).

**Takedown states.** UPrepareAttackState vt 0x10A516C. UStealthKillState vt 0x10A6064: +0xA4 begin 0x75C15E (target = player pawn +0xC28 → state +0x120, sends `STEALTH_KILL_BEGIN`), +0xAC end 0x75C425 (`STEALTH_KILL_END`), +0x158 anim events 0x75B706. Event 7 calls target `Kill` vf5E0(player, **2**, 1, 0). Event 6 fires the player's weapon (vf320); that is the gunshot in the pistol takedowns, so those can arrive as damage type 0. UGeoDeathFromAboveState vt 0x109FCAC, UAttackFromLedgeState vt 0x10A09EC.

**Melee input.** The melee button is `eActionType_PressB` = 7 (`HoldB` 8, `ReleaseB` 0x1F). The engine.u `eActionType` enum is read as u32 name refs from offset 9 of the export. The action scheme INI maps PressB → `PrepareAttackState` (TTYPE_Enemy). UPlayerActionSelector vt **0x10A90D4**: +0x5C init(controller), **+0x60 per-frame 0x765EF0** (thiscall, ret 4; dispatches `eActionType_Tick` 0x2D and clears the one-action-per-frame flag +0x50 bit 8), **+0x84 OnAction(eActionType) 0x765FEC** (ret 4; records press time, dispatches through 0x765E5C → 0x7658CB). Script field `m_ActionSelector` (echelon.u).

## How death becomes "unconscious"

When a pawn dies, the damage code (`TakeDamage` 0x55B01D) calls pawn vfunc **+0x624** `OnKilled(killer, damageType, char, int)` at 0x55B52E (`FF 92 24 06 00 00`). Every other caller passes the same arguments: 0x4D17AA, 0x51DB56, 0x68F664, 0x69D45F, 0x69D7A5 and 0x6A1DE3.

- Damage type is the damage-record class with the largest amount (0x59E5A6). **Class 2** = hand-to-hand. Both the melee kill 0x75951E and `UESEQJobKill` use it, as does `Kill()` (vf5E0 → 0x55558D). **Class 0** = bullets.
- `AEAIPawn::OnKilled` = **0x4C217D**, a thiscall ending in `ret 0x10`. It is in slot +0x624 of AEAIPawn 0xFFDB2C, AEAICitizenPawn 0xFFE284 and AESecurityDevicePawn 0xFFE9DC. It calls `AEPawn::Died` 0x55B6C8, then fires COOP_SPAWNER_PAWN_UNCONSCIOUS or COOP_SPAWNER_PAWN_DEAD; the test is at 0x4C2267.
- `Died` sends **PAWN_UNCONSCIOUS** instead of PAWN_DEAD when (dead && `bDieUnconscious`) or (`bIsFriendly` && damageType == 2). The test is at 0x55B7D3.
- AI body handling treats dead && `bDieUnconscious` as an unconscious body. It sends the `AI_INVESTIGATE_UNCONSCIOUS_BODY` diversion (aiconfig: AL_SEARCH, range 3000) and not the dead-body one.
- **Banya raid**: the SWAT controller init 0x6BC748 (vf4B4) sets `bIsFriendly` on its pawn, so a SWAT melee takedown counts as a knockout. `seq_bb04_ondeath_swat` listens only for PAWN_DEAD before calling EndMission.
- `bIsFriendly` has side effects: target filtering in `f_56cf6f` and the mark manager. The mod therefore sets `bDieUnconscious` instead.

## Fields

| Where | Field |
|---|---|
| Actor +0x64 | bit 0x100000 player pawn, 0x200000 pawn |
| Actor +0x68 | bit 0x8000 dead, 0x4000 is pawn |
| EPawn +0x680 | 0x20 `m_bIsHumanShield`, 0x10000 `bKnockKills`, **0x20000 `bIsFriendly`** |
| EPawn +0x6A0 | **0x4 `bDieUnconscious`**, 0x10000 `m_bIsInCoopChoke` |
| EAIPawn +0xA38 | AI controller; +0xA28 `m_pNPCInventory`; +0xA50 `m_iNPCClass` |
| EAIPawn +0xA54 | 0x20 `m_bCanBeInterrogated`, 0x400 `m_bDealFriendlyFire` |
| EAIPawn +0xA58 | 0x8 `m_bNPCEnabled`, 0x80000 `m_bSpawnedWithCoopSpawner`, 0x8000000 `m_bDealInstantKillDamage`, 0x40000000 `m_bForcedFriendly` |
| EAIPawn +0xA5C | 0x2 `m_bDoNotRecover` |

AI event ids are the name-table index + 5: INVESTIGATE_DEAD_BODY 0x50, INVESTIGATE_UNCONSCIOUS_BODY 0xE8, CHANGED_DEAD 0x40, CHANGED_UNCONSCIOUS 0x41, DEAD 0xB4, UNCONSCIOUS 0xB5.

## Dead ends

- `SetWeaponLethalness` is an empty script stub.
- EAIPawn +0xA54 bit 0x20 is `m_bCanBeInterrogated`, not lethality.
- The `NonLethal` Mark & Execute marker (0xD980F7, mark flag bit 0x4) means the target can't be executed (interrogation target or friendly). It has nothing to do with lethality.
- 0x7646BD sets animation-graph variables; it does not set prompts.

## ConvictionNonLethal: the knockout key

- The knockout key sets "armed" (while held, plus `ArmMs` after the press). On the next selector tick it sends `PressB`, then `ReleaseB` 60 ms later, through the original +0x84.
- While armed, the +0x730 hook (AEAIPawn and AEAICitizenPawn) returns 1, but only when the return address is one of the six takedown sites above. The mark manager and execute checks keep the original answer. The "start" and "animation" sites remember the pawn.
- The +0x624 hook sets `bDieUnconscious` when a remembered pawn (15 s) dies from player damage type 2. With `OtherTakedowns=1` it also does this for any player melee kill while armed (ledge, human shield).
- Toggle / Always modes arm it permanently; the normal melee key then shows "Knockout".
- Seen in game (with a hold-to-knock-out key): with the key held, a takedown logged damage type 2 → KNOCKED OUT; without it, damage type 2 → dead; gunshots logged damage type 0.

## Move graph (takedown clip pools)

- **The game loads `Animations\MoveMgr.bin` from Conviction.umd** (4,977,011 bytes in the retail UMD), not `data\Animations\MoveMgrNamed.bin` (11,446,135 bytes). The exe has no "Named" string. The Named file is the same graph with names kept: identical block counts (MvGr 7110, SyDe 2587, MCEE 3720, CENE 135, McIF 1169, McIA 1201, McII 20, SyPa 5227) and the 1169 McIF blocks byte-identical in order. So analyse the Named copy and map by McIF ordinal.
- Load: one call, `GFileManager(0x1265EE4)->CreateFileReader(sprintf("%s\Animations\MoveMgr.bin", "..\..\data"), 0, GError, 0)` at **0x7C722F** (`8B 0D E4 5E 26 01 50 FF 56 10`). The reader is wrapped in CFArchiveStream (vt 0x10835FC), loaded by 0xA560A0, then both are deleted.
- Format (big-endian): every block is `tag(4) 3A DE 68 B1 u32 ...`. `MvGr` = group (u32 2, u32 0, len-prefixed name, FF FF FF FF), followed by its condition. Conditions: `MCEE` var == value, `CENE` var != value (u32 1, u32 value, then hash, u32 1, var-id byte, len-prefixed var name), `McIF` float range (u32 1, float min, float max at **block +12**), `McII` / `McIA` int ranges. `SyDe` = sync definition (a paired Sam/NPC clip set; `SyPa` / `AnPa` hold the clip names). `FF FF FF FE` closes blocks. Many names end right before a hash in the Named file (`LinkOutStart:` + hash), so a naive tag scan over-counts there.
- Standing takedowns: `OnGround` and `InStairs` → `FromAnticipation` (SpeedType == 2) → **`Lethal` (MCEE HitType == 0)** / **`NonLethal` (CENE HitType != 0)** → Grip (TwoHanded / OneHanded / Unarmed) → EnemyGrip (Enemy2H / EnemyOther, NonLethal: Enemy1H unconditional) → (one-handed Lethal) BulletCount 0Bullet [0,2] / 2BulletsAndOver [3,∞) → `SyDe AnticipateKill<dir>_<n>` with `McIF RandomPercentage` (anim var 0x0E, random 0..100 per takedown) ranges splitting each direction (1/3/5/7). `FromHS` (from human shield) has no HitType split.
- Pools by clip name (`scripts/movegraph-re/table.py` prints the full table): **Lethal** = `kill*` clips only. **NonLethal** = `nonlethalkill1` / `nokill*` clips plus kill clips in 6 direction sets: on ground one-handed dir5 (50–100 `kill1_npc5oneh_b_1`), unarmed dir1 (60–100 `kill1_npc1genh_b_0`, `kill1v1_npc1oneh_b_0`), unarmed dir5 (50–100 `kill1v2_npc5genh_b_0`), and the same three on stairs. So vanilla knockouts sometimes play a kill clip.
- `HitType` is always written: 0x75BC13 pushes 2 when +0x730 says true, else ebp (0). A lethal takedown never inherits the knockout pool.

## Takedown noise

Takedown sounds are AI events broadcast by **0x586161** `void __cdecl(event*, int, int queued, int)` (loops the AI controllers, perception vf+0x120 / CanPerceive vf+0x124, then PostEvent; also the crowd manager +0x468 vf+0x90). The hearing range is the diversion row's +0xC (fRange) for the receiver's class, plus pawn+0x860. Senders (call → event, victim in event +0x14):

| Call | Event | Where |
|---|---|---|
| 0x755A50 | 0xDF HEAR_STEALTH_GRAB (200) | PrepareAttackState grab |
| 0x75C092 | 0x82 HEAR_H2H_DEATH (700) or 0x51 HEAR_HUMAN_SHIELD_DEATH (500) | UStealthKillState |
| 0x7595B5 | 0x82 | melee kill after Kill vf5E0 (0x759562) |
| 0x7537EB | 0x82 | another takedown state ([ebx+0x120] target) |
| 0x705119 | 0x82 | death from above |
| 0x702446 | 0x2A HEAR_NPC_STRUGGLING (300) | human shield ([ebx+0x9F4]) |
| 0x4C09E3 | 0xE4 HEAR_BODY_FALL (500) | the AI pawn itself on death |

SEE_NPC_GET_HIT_H2H 0x9B goes through 0x58DE72 (visual), not 0x586161. Row field reads (accessors 0x581E99..0x581FDD): +0xC fRange (CanPerceive), +0x10, +0x14, +0x18, +0x1C, +0x20, +0x24, +0x2C (squared by the builder 0x586D99), +0x30 floats; +0x28 iPriority; +0x34 bit0 bReactInCombat; bytes +1..+8. +0x10 is probably fCitRange (INI order), not verified.

## ConvictionNonLethal: lethal kill key, knockout noise, segregated clips

- **Kill key stays lethal.** Arming knockouts for ArmMs after a V press alone would make the normal melee button pressed within 1.5 s (or while V is held) knock out too. So a real PressB (the selector +0x84 hook only sees real input; the mod's own press is sent past it) cancels the knockout until the next V press. A lethal takedown commit also drops a guard from the knockout list (an aborted V takedown no longer makes a later kill a knockout).
- **KnockoutNoise=50**: the 7 sender calls above go through a wrapper. If the victim is being knocked out (on the knockout list, already `bDieUnconscious`, the game's own Police target, or a grab while armed), the event's fRange is scaled in all 5 class rows for the broadcast and restored after it. Lethal takedowns keep the vanilla range. Civilians (crowd manager) unchanged.
- **SegregateAnimations=1**: 0x7C722F becomes `push eax; call hook; nop×4`. The hook calls the real CreateFileReader, checks TotalSize (vt +0x38) == 4,977,011, and gives that reader a private vtable copy with Serialize (+0x08) replaced. Each read uses Tell (+0x34) and rewrites the 16 McIF ranges of `src/segregate_table.h` (generated by `scripts/movegraph-re/gen.py`): knockout clips share 0..100 evenly, kill clips get 1000..1001 (unreachable). Each byte is checked against its vanilla value first. The read order through FFileManagerLinear is unchanged. Confirmed in game: 128 of 128 bytes patched.

## Death rattle

The dying voice line is a bark, not part of the clip. The NoDebrief bark log showed `ONO_DIE_ST` (class 16) 6 ms after a knockout OnKilled.

- **0x4C2717** `void __thiscall(pawn)` is the death bark. It reads the killer at +0xC08 and checks +0xA68 == 4, the killer's +0x664 → 0x53ED04, and the controller pawn's +0x6A4 & 0x2000. It then requests `ONO_DIE` (0x1001DB8) or `ONO_DIE_ST` (0x1001DAC) through AIManager +0x46C (bark manager) vtable +0x5C.
  - Called only from 0x60862C (UB_Sld_Void +0x6C 0x6085C0; +0xC08 is set from vf+0x728 just before) and 0x68FE82 (dying behavior, [esi+0x190] controller).
- **0x68FF8A** (UB_{Sld,Elt,Cop,HumanTurret,Kobin,Nsa,RSpy,Spt}_Default +0x78) posts event 0xB1, then requests `ONO_DIE` through the behavior bark helper 0x4D954F (→ [mgr]+0x5C). It skips this when controller +0x618 & 0x8000000 is set.
- **0x571241** AEPlayerPawn OnKilled: `ONO_LBRE` (last breath, when [0x792C63()+0xD4]) or `ONO_DIE`. Player only.
- Inside Request 0x6C1D67 at 0x6C204F: if pawn vf+0x2D0 (dead) is true, only `ONO_DIE` / `ONO_DIE_ST` are accepted; other keys are freed and refused. 0x6C1E46 gives `ONO_LBRE` / `ONO_DIE` a separate path.
- Nothing calls 0x6C1D67 directly; the only reference is the vtable slot 0x1063FB0.

## ConvictionNonLethal: NoDeathRattle

**NoDeathRattle=1.** Bark manager +0x5C is chained. ConvictionNoDebrief loads first (alphabetical order) and expects the vanilla 0x6C1D67 there, so NonLethal takes whatever the slot holds as long as it is 0x6C1D67 or code in another module.

The hook refuses `ONO_DIE`, `ONO_DIE_ST` and `ONO_LBRE` for an AI or citizen pawn that has `bDieUnconscious`, or that Decide recorded as going down unconscious in the last 20 s (this includes friendly guards hit by melee, which the game rule makes unconscious). The refusal works like the game's own: pawn vf+0x650 BarkFailed, then free the key (0x40C431), then return 0.

Log line: `Death rattle ONO_DIE_ST of knocked-out ... muted`.

## Not done / open questions

- **Waking up.** `s_Unconscious`, `UnconsciousTimer` and `UnconsciousRevivePoint` exist in script (echeloncharacter.u), but the mod doesn't revive guards.
- **Whistle** (action prompt 0x77) is still unused here; a separate whistle key is ConvictionWhistle ([whistle.md](whistle.md)).
- Whether the non-lethal animation group covers crouched / cover takedowns (the police only get standing ones in Banya).
- Hunter / Infiltration counters may handle COOP_SPAWNER_PAWN_UNCONSCIOUS differently from DEAD (see [hunter-infiltration.md](hunter-infiltration.md)).
