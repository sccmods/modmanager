# Smarter guards (ConvictionSmartAI)

Source: `mods/SmartAI/`; RE helpers `scripts/smartai-re/`. In game, the tuning (Tier 1) applies and the squad scan (Tier 2) finds guards, sees silent kills and queues check-ins.

What the mod can and can't do:

| Tier | What | How | In the mod |
|---|---|---|---|
| 1 | Senses, search, combat timing, reactions | Rewrite AI INI keys as the game parses them (FConfigFile::Read hook) | yes: [Senses] [Search] [Combat] [Reactions] |
| 2 | Guards tell each other (contact, alert, missed check-in, man down) | Read perception state each AI tick, send native AI events with PostEvent | yes: [Squad] |
| 3 | Squad tactics (flank / charge / suppress roles, grenades, repositioning, hunting) | The game already has a squad coordinator in AEAIManager. Drive it through its per-class parameters instead of moving guards ourselves | yes: [Tactics]; plus pincer points on contact and man-down calls |
| — | New animations, new behaviours, replacing the AI | No; needs assets and engine code | — |

Co-op is lockstep: both peers need the same ASI and the same INI. The squad code reads game time (LevelInfo+0x688) only, picks receivers by distance and pawn-list index (no RNG), and runs in the AIManager tick, so both peers send the same events in the same frame.

## Tier 1: INI tuning

Uses the same chained hook on FConfigFile::Read 0x43E7B0 as ConvictionINI, MaxQuality and Sights ([ini-overrides.md](ini-overrides.md)). After the original parses a file, the mod reads the current values through GConfig GetSectionPrivate (+0x28) and writes them back with SetString (+0x3C) or SetArray (+0x40). Then it restores the file's Dirty flag (+0x18).
- Percent settings scale whatever is loaded, so they stack on UMD edits and ConvictionINI overrides.
- The mod's DLL loads after ConvictionINI (alphabetical), so its Read hook runs outermost: it sees ConvictionINI's values and scales those.
- Struct values are edited one field at a time in place, so comments, spacing and the trailing `;` survive.

`mods/SmartAI/tools/gen_targets.py` scans the **retail** INIs (unpacked from `bak\Conviction.umd`, skipping securitydeviceconfig.ini) and writes `src/targets.h`: 163 (file, section, key, rule) rows covering npcconfig.ini, every class file and aiconfig.ini.

| Setting | Keys | Fields / note | Retail (npcconfig base) |
|---|---|---|---|
| VisionRange % | m_stVisionHeadBoxInfo | fDefaultLength, fSearchLength | 4000 |
| | m_stVisionHeadConeInfo, m_stVisionBodyConeInfo(+Crouch) | fDefaultDistance, fSearchDistance (combat untouched) | head 500/500/1000, body 500/500/800 |
| DetectionTime % | m_astDetectionConeInfo, m_astDetectionBoxInfo, m_astEnemySenseInfo | fMinTime, fMaxTime, fMinPostCombatTime, fMaxPostCombatTime | cone stand 0.5–3.0 |
| SearchRadius % | m_fDefaultSearchRadius, m_fPostCombatSearchMinRadius | | 1500, 1000 |
| GroupSearchDelay % | m_fMin/MaxIdleSearchTime, m_fMaster/Delegate/Other/Stressed Min/MaxStartDelay | group search join delays | 1–5, 0–0.5, 1, 3, 2–5 |
| PropagationDelay % | m_fDetectionPropagationTime, m_fPropagationBarkHeardEventTime | | 1.5 |
| SuppressRecovery % | m_fSuppressRecoveryTime | | 6 |
| SurpriseTime % | m_fSurpriseTime | | 2.0 |
| GrenadeUpgrade | m_eGrenadeThrowPrecision | eThrowPrecision_Low → Medium → High | Low (merc Medium) |
| LKPPrediction s | aiconfig [Echelon.EAIManager] m_fLKPPredictionTime | absolute | 0.1 |
| SixthSense s | aiconfig [EchelonAI.EWarriorPerception] m_fLineTraceBrokenTime | absolute | 1.5 |
| CheckBehind 0..1 | aiconfig [EchelonAI.ESearchFocusSensor] m_fBackwardProbability | absolute | 0.3 |
| HearingRange % | aiconfig [Echelon.EchelonLevelInfo] m_astDiversionList | fRange of AI_HEAR_* rows with 0 < range < 1e5 | |
| PropagationRange % | same | fRange of AI_PROPAGATE_AWARENESS_RANGE / _VISUAL | |
| ReactionDelay % | same | fMinDelay, fMaxDelay; RT_Disruption rows skipped (those are gadget stun times) | |
| SearchTime % | same | fPostInvestigateTime | |
| [Reactions] | same | `EVENT=field=value, ...` absolute, applied last; no section = built-in defaults, empty section = none | |

### Diversion (reaction) table

Each `m_astDiversionList=(...)` line is one row: eSoldierClass, iPriority, eEventType, eAwarenessLevelMin/Max, fAwarenessValue, fRange, fCitRange, eReactionType, eInvestigateType, eInvestigateSpeed, eActionType, eCitReaction, fPostInvestigateTime, fMinDelay, fMaxDelay, fStopDistance, fIgnoreTimeAfterGunFire, bReactInCombat, fMinLKPDistanceRatio. Retail has 153 rows: 110 BSC_None, plus 10 each for Thug, Merc, Elite and SplinterCell, which only override disruption and TAKE_DAMAGE. `scripts/smartai-re/divrows.txt` is a compact dump.

In memory (LevelInfo +0xF8C/+0xF90; AIManager +0x5AC/+0x5B0 is the expanded table, class × 256 events, row 0x38 bytes):

| Offset | Field |
|---|---|
| +0 | soldier class |
| +3 | eInvestigateType (0 = IT_None) |
| +4 | event |
| +8 | awareness max (byte) |
| +0xC | fRange |
| +0x28 | iPriority |
| +0x2C | fMinLKPDistanceRatio (squared) |
| +0x34 bit0 | bReactInCombat |

Full row layout: [radio-barks.md](radio-barks.md#diversion-table-event--reaction).

ConvictionRadioGhost gives INTERRUPTED_RADIO_CALL an investigation (a copy of HEAR_NPC_HURT 0x1A) only while its rows still have IT_None. With the [Reactions] default above the rows already investigate, so SmartAI's version (and any user [Reactions] line for the event) is what both mods use.

Useful retail rows:

| Event | Range | Reaction |
|---|---|---|
| HEAR_GUNFIRE | 5000 | APPROXIMATE_LKP→RELKP, Surprise, run to ApproximateLKP, post 45 |
| INTERRUPTED_RADIO_CALL | 1e10 | DEFAULT→DEFAULT, RT_Big, IT_None, delay 1–2 |
| HEAR_NPC_SHOT_DEAD | 500 | |
| HEAR_BODY_FALL | 500 | |
| SEE_NPC_GET_SHOT | 800 | |
| HEAR_FRIENDLY_GUNFIRE | 5000 | |
| HEAR_SILENCED_GUNFIRE | 150 | |

## Tier 2: squad radio

The hook is on the AEAIManager vtable 0x1000B14, slot +0xA4: Tick 0x590886, `thiscall(float dt, int type)`, `ret 8` at 0x590F1E. The only pointer to it is at 0x1000BB8. The mod replaces the slot, calls the original, then scans every ScanInterval seconds of game time under SEH; one fault disables the squad code for the session. If another module already replaced the slot, the mod chains to it. AEAIManager is `[LevelInfo+0x11B8]` (accessor 0x5817C7); older RadioGhost notes call it "ELI".

### Structures read (pure memory reads, no game calls except IsDead)

| Object | Offset | Meaning | Signature site |
|---|---|---|---|
| AIManager | +0x130 | LevelInfo (AEchelonLevelInfo, vtable 0x1000FB4) | 0x590AAF |
| | +0x468 | EAICrowdManager2 (civilians only) | |
| | +0x578/+0x57C | persistent stimulus list (0x207C each, max 0x40; add 0x58EB5B) | |
| LevelInfo | +0x688 | TimeSeconds (float) | 0x590AAF |
| | +0x7FC | Game; Game+0x3C0/+0x3C4 player controllers; PC+0x388 pawn | 0x5915DD |
| | +0xC64/+0xC68 | AI pawn list | 0x6385C1 / 0x6385AB |
| | +0xF8C/+0xF90 | m_astDiversionList | |
| pawn | +0x64 & 0x100000 | player | 0x7E26AC |
| | +0x6A bit0 | perception disabled (skipped) | |
| | +0x94 | location | |
| | +0xA38 | controller (ctrl+0x5D0 == pawn) | 0x6385CE |
| | vf +0x2D0 | IsDead | |
| controller | +0x5E8 | perception (also at +0xBE0) | 0x6385D8 |
| UEWarriorPerception (vt 0x105094C; Undercover 0x1050B04; base UEAIPerception 0xF63A34) | +0xA8 bit0 | takes events | 0x6385E2 |
| | +0x568 | mode 0 relaxed / 1 search / 2 combat (vf+0x108 getter 0x5F452E) | |
| | +0xE8/+0xEC | enemy-info array, 0x30C each (lookup 0x6B6A00) | |
| enemy info | +0x04 & 0x100 | in sight now | 0x6BAD31 |
| | +0xF8 | actor | |
| | +0x159 | stage: 0 DEFAULT, 1 INVESTIGATE, 2 SEARCH, 3 APPROX_LKP, 4 REAL_LKP, 5 VISION | 0x6B8FB7 |

Other perception vfuncs, not used by the mod:

| vf | Function |
|---|---|
| +0x84 | message handler 0x6B73E1 |
| +0xC4 | current enemy 0x6B679B |
| +0xEC | awareness level 0x6B8F87 (crashes with no target) |
| +0x124 | CanPerceive range filter 0x6B7974 |
| +0x14C | handle located event |
| +0x17C | process event |

### Sending events

`AIController::PostEvent` 0x5121E3 is `bool __thiscall(ctrl, event*, int queued, int flag2)` and needs ctrl+0x5E8. The event is 0x3C bytes, zeroed:

| Offset | Content |
|---|---|
| +0 | type |
| +8 | location (used if nonzero, else the instigator's location; getter 0x4C948D) |
| +0x14 | instigator; always a living player pawn, because the perception target resolver dereferences it |
| +0x18 | source controller |
| +0x28 | flags: 1, plus 2 if the receiver's mode is 0 |
| +0x30 | optional range |

The pattern matches vanilla senders: the sequence "trigger diversion" job 0x6384E6 loops over the LevelInfo pawn list, checks perception+0xA8&1 and range, then calls PostEvent. The radio-cut sender 0x60C75D sends 0xFC. Other senders seen: 0x69545C (LOST_ENEMY 0x58, BACKUP_ATTACK 0xB1), 0x6B9182 (0x80 / 0xE7), 0x67D147 (0x2F).

How events are range-filtered (CanPerceive 0x6B7974):
- HEAR_GUNFIRE: distance from the event location to the pawn must be ≤ row range + pawn+0x860.
- Default branch (includes 0xFC at 1e10): a planar distance check, then vf+0x14C with the event location, so the receiver investigates the event location.

Perception's own events (sight, hearing) don't go through PostEvent, which is why the mod polls state instead of hooking delivery.

Event ids: `scripts/smartai-re/evnames.txt` (all ids; `t_evnames.py` regenerates it), decoded from the switch at 0x4C7028 (jump table 0x4C780C, id = index + 5):

| Event | Id | Event | Id |
|---|---|---|---|
| HEAR_NPC_HURT | 0x1A | BACKUP_SEARCH | 0x55 |
| PROPAGATE_AWARENESS_RANGE | 0x2C | LOST_ENEMY | 0x58 |
| PROPAGATE_AWARENESS_VISUAL | 0x2D | FOUND_DEAD_BODY | 0x64 |
| HEAR_GUNFIRE | 0x34 | SEARCH_CONVERGE | 0x78 |
| HEAR_SHOUT | 0x3B | SEARCH_FOCUS | 0x7E |
| SEE_ENEMY | 0x46 | BACKUP_ATTACK | 0xB1 |
| INVESTIGATE_DEAD_BODY | 0x50 | INVESTIGATE_UNCONSCIOUS_BODY | 0xE8 |
| | | INTERRUPTED_RADIO_CALL | 0xFC |

### The calls

| Call | Trigger | Receivers | Event |
|---|---|---|---|
| Contact | mode 2 and a player in sight for RadioDelay s; at most once per ContactCooldown per guard | up to ContactMax nearest, within ContactRadius, mode < 2, stage < 3, not contacted in the last 10 s | HEAR_GUNFIRE 0x34 at the player. With Pincer, receivers 2/3 (4/5 …) get ±PincerOffset × n, perpendicular to the reporter→player line |
| Alert | mode 1 for RadioDelay s, the guard's own (not informed by a call), once per search episode, not inside a live alert zone | up to AlertMax nearest mode-0 guards within AlertRadius | 0xFC at the reporter, then an alert zone (AlertRadius, AlertZoneTime) |
| Check-in | guard alive at the last scan, dead now, and the death was **not witnessed** (any mode) | after CheckInTime + (index×7 mod 16) s: the nearest mode-0 guard within CheckInRadius, unless a zone covers the spot | 0xFC at the copied death location |
| Man down | guard alive at the last scan, dead now, was mode 2, and the death was **witnessed**; at most one call per ReinforceCooldown | up to ReinforceMax nearest guards to the body within ReinforceRadius, mode < 2, not contacted in the last 10 s | HEAR_GUNFIRE at the nearest player; pincer offsets perpendicular to the body→player line |

"Witnessed" means another living, active guard within ReinforceRadius of the body has a player in sight (enemy info +0x4 & 0x100) on the scan that sees the death.
- The victim's own flag is ignored. During a takedown the player is next to him, so his close-range sense counts the player as seen even on a silent kill from behind.
- Mode 2 alone is not enough: it also covers a guard hunting an approximate position who never saw the player (the one the player reads as "suspicious"). Keying man-down on any mode-2 death sent calls right after silent kills of such guards (seen in a log: Alert #2 at t=68.7, then that guard killed and Man down #5 at t=73.5).
- Mode 2 = "combat / hunting" is consistent with the charge picker requiring mode > 1 and the BACKUP_ATTACK sender skipping mode 2.

Diagnostics:
- On every guard-count change (at most every 5 s), the log prints `t=… N guards (M alive) from P AI pawns, K players`.
- If nothing is usable 10 s into a level, it prints one line with the reject counts (no controller, controller→pawn mismatch, no perception, other perception class plus up to 4 vtables).
- UEUndercoverPerception (0x1050B04, derives from UEWarriorPerception, same layout) is accepted too. The only other perception class is UEAICrowdPerception 0x103EFD4 (civilians).

Pointer safety:
- The guard table is rebuilt from the live pawn list every scan, and history is carried over by matching (pawn, controller).
- A dead→alive transition at the same address starts fresh history.
- Death locations are copied when the death is seen.
- State resets when the LevelInfo pointer changes.
- State also resets when game time goes back by more than 1 s, i.e. a checkpoint reload with the same LevelInfo. Resetting only the scan clock is not enough: check-ins queued before a reload would survive it (a log showed a kill at t=12.7, then another at t=11.5 with no level reset).

Limits and caveats:
- The contact call is a fake gunfire noise. Receivers react as if they heard a shot (Surprise, run to the approximate LKP) and may bark accordingly. It only reaches guards inside the HEAR_GUNFIRE range (5000 × HearingRange).
- Mode-1 guards that were told by the game's own propagation can still make alert calls if the mod didn't inform them. Zones limit this to one call per area.
- Civilians (EAICrowdManager2) and security devices are not touched.

## Tier 3: the native squad coordinator

The game's AI already has tactical roles. In combat, a per-player pass in AEAIManager decides who flanks and who charges, and the rest lay down "tactical suppression" fire (the m_BurstTacticalSuppressFire comment: "suppression when there is at least one flanker/charger"). The mod tunes that coordinator rather than steering guards itself. Steering would have to fight the behaviour tree, and the coordinator already does pathing, cover and barks ("Cover me!").

Code:
- **0x5903E6**: AEAIManager per-tick tactics pass, `thiscall(AIM, …)`.
  - It loops over the players (LevelInfo game +0x3C0, PC+0x388 pawn).
  - It updates per-player timers on the player pawn (+0xA88 last-seen time, +0xA98 flags with 0x80 = charge wanted / 4, +0xB44..+0xB60 shooting-delay bookkeeping).
  - It compares them with the class parameter row `AIM+0x6B4 + class(AIM+0x5CC)×0x5C`; the fields at +0x8 / +0xC are compared against game time, and +0x28 against the current charger count AIM+0x4F8.
  - It sets AIM+0x390 |= 0x400000 and calls the charge picker. It can also send event 0x5B (at a controller whose target is that player) instead.
- **0x582F8A**: charge picker, `thiscall(AIM, enemyPawn)`.
  - It walks the AI controller list (AIM+0x45C → +0x38 data / +0x3C count). Eligible guards have a pawn, are not disabled, are in perception mode > 1 and are targeting that enemy (ctrl vf+0x50C).
  - It picks the nearest (score 1/dist, +100 for pawns with +0xA58 & 0x800000) and sets ctrl+0x64C |= 0x10.
  - It sends **AI_CHARGE_NOW 0xF7** through PostEvent: event +0x14 = enemy, flags 1, queued = 1. Then it sets AIM+0x390 |= 0x80800 and returns 1. The send is at 0x583236; `scripts/smartai-re/t_evsend.py <id>` finds senders of any event id.
- Decompile them with `scripts/smartai-re/dec.ps1` (see [README.md](README.md#tools)).

`m_GlobalAIParametersByClass` (aiconfig [Echelon.EAIManager]) has one row per soldier class: None, Thug, Merc, Elite, SplinterCell. Each row is 23 fields of 4 bytes (0x5C), in INI order:

| Off | Field | Off | Field |
|---|---|---|---|
| 0x00 | fSearchCompletionTargetSpots | 0x2C | fDistToSlowDownWhenCharging |
| 0x04 | fSearchCompletionTargetGeos | 0x30 | fMaxDistToWalkWhenFlanking |
| 0x08 | fSearchActiveDuration | 0x34 | bUseNPCVisionForLightRaycast |
| 0x0C | iFlankDelay | 0x38 | fLKPTimeToVanishInDeadRoom |
| 0x10 | fTimeToFlankWhenNoOneHasHitSam | 0x3C | fTimeToFlankAfterGrenade |
| 0x14 | fTimeToChargeWhenNoOneHasSeenSam | 0x40 | fTimeToThrowFlareAfterGrenade |
| 0x18 | fTimeToChargeWhenNoOneHasSeenSamALKP | 0x44 | fFlareThrowInterval |
| 0x1C | iFancyFlanksMaxAllowed | 0x48 | fFlareThrowDelay |
| 0x20 | iNbMaxFlank | 0x4C | fGrenadeThrowInterval |
| 0x24 | iNbMaxCharge | 0x50 | fGrenadeThrowDelay |
| 0x28 | iNbMaxALKPCharge | 0x54 | fLastStandTimeToFlankWhenNoOneHasHitSam |
| | | 0x58 | fLastStandTimeToChargeWhenNoOneHasSeenSam |

The offsets are inferred from the INI order and the 0x5C stride (23 × 4). Only the stride and the +0x28 cap compare are confirmed in code.

Retail caps (flank / charge / ALKP charge) and delays:

| Class | Caps | Flank delay | Charge (no one saw Sam) | Grenade interval |
|---|---|---|---|---|
| None | 1/1/1 | 10 | 15 | 20 |
| Thug | 2/1/1 | 10 | 12 | 20 |
| Merc | 3/2/2 | 8 | 8 | 20 |
| Elite | 4/3/3 | 5 | 5 | 10 |
| SplinterCell | 5/4/4 | 10 | 10 | 0 (none) |

[Tactics] settings:

| Setting | Edits | Default |
|---|---|---|
| Flankers | +N to iNbMaxFlank | +1 |
| Chargers | +N to iNbMaxCharge, iNbMaxALKPCharge | +1 |
| FlankDelay % | iFlankDelay, fTimeToFlankWhenNoOneHasHitSam, fLastStand…Flank…, fTimeToFlankAfterGrenade | 60 |
| ChargeDelay % | fTimeToChargeWhenNoOneHasSeenSam(+ALKP), fLastStand…Charge… | 70 |
| GrenadeInterval % | fGrenadeThrowInterval/Delay, fFlareThrowInterval/Delay, fTimeToThrowFlareAfterGrenade (zeros stay 0) | 75 |
| HuntTime % | m_fTimeToGoBackToPatrol (40 s: combat search before going back to patrol), fSearchActiveDuration | 150 |
| RepositionMisses | m_iMaxCriticalShootMisses (retail 2) | 1 |
| SuppressionBurst | m_BurstTacticalSuppressFire one step up (Short → Average → Long), npcconfig plus class files | +1 |

PropagationDelay now also scales aiconfig m_fCombatPropagationDelay (0.8).

Other tactical knobs found but left alone:
- m_fRunMinimalDistFlank (500)
- iFancyFlanksMaxAllowed (50)
- fMaxDistToWalkWhenFlanking (-1)
- ERepositionService(Scan) maxWalkDist / maxFlyDist / Ratio_FinalDist2Sam_CurrDist2Sam
- m_fAllowedRunningAngle
- the B_Sld_ChargeEnemy bark distances
- coop choke / charge-for-choke (npcconfig m_fCoopChoke*)
- m_fLockRadiusCover

Not done, and why:
- Ordering a specific guard to flank a specific spot would mean driving the UB_Sld_* behaviours directly. Calling the charge picker 0x582F8A from the mod would work (thiscall, enemy pawn), but it would duplicate what ChargeDelay already does through the native timers.

## How to verify in game

Read `src\system\scripts\.log\ConvictionSmartAI.log`:
1. Tuning: lines like `npcconfig.ini [Echelon.EAIController] m_stVisionHeadBoxInfo: … <- VisionRange` and `aiconfig.ini [Echelon.EchelonLevelInfo] m_astDiversionList: N of 153 rows changed`, `aiconfig.ini [Echelon.EAIManager] m_GlobalAIParametersByClass: 5 of 5 values <- Tactics`, `m_fTimeToGoBackToPatrol=60.0`, `m_iMaxCriticalShootMisses=1` and the `m_BurstTacticalSuppressFire` lines.
2. `Squad radio: AEAIManager::Tick wrapped`, then `Level …: squad radio state reset` on map load. The `First scan … 0 guards` line at t=0.0 is normal, because guards spawn later; then `t=… N guards …`. A `no usable guards` line names the failing check.
3. Get spotted and stay visible for about 3 s: expect `Contact call #1 …` with `sent` lines, and see guards converging from the sides.
4. Make a noise, hide, and let a guard search: expect `Alert call #1`, and nearby relaxed guards walk over.
5. Silently kill an isolated guard, wait 60–75 s: expect `Check-in #1`, and a guard walks to the body.
6. Kill a guard in a firefight: expect `Man down #1 …` with `reinforce ->` lines.
7. Tactics: in a firefight, stay in cover out of sight. More guards should flank (two at once for regular guards), charges should come sooner (about 10 s instead of 15 for regulars), and grenades should come more often.
8. Checkpoint reload: expect `Game time went back from … (checkpoint reload)`.
9. Co-op: both peers' logs should show the same calls at the same t= values.

Offline check of the rules (no game needed): `mods/SmartAI/test/build_test.bat` compiles `rules_test.cpp`, which includes the plugin source and runs every rule over the retail INIs.
- Result: 560 values, 556 changed; the one unchanged is the thug class's tactical burst, which is already Long.
- Reaction table: 153 rows (hearing range 79, propagation 2, delays 96, search time 132, [Reactions] 4); disruption delays unchanged.
