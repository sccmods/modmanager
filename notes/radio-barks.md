# Radio barks, AI events and the diversion (reaction) table

Findings from writing ConvictionRadioGhost (`mods/RadioGhost/`; Ghidra driver in `notes/scripts/smartai-re/`). All addresses are `Conviction_game.exe` VAs (base 0x400000).

## The "ghost radio" bug

When a guard speaks a radio bark, the line is played twice: once on the speaker, and once on a second guard's radio (the receiver, who also plays a radio animation). If the speaker dies mid-line:

- `0x6C15A3` (per-bark update) sees that the speaker is dead (pawn vfunc +0x2D0 != 0) and the bark is not `ONO_DIE` (string 0x1001DB8). This check runs whatever the entry's finished / started flags say.
- It stops **only the speaker's copy** (audio vfunc +0x74).
- It then calls bark manager vfunc **+0xE4** (`0x6BFEF4`, EndRadio). EndRadio clears the relay state but never stops the receiver's copy.
- Vanilla has a function that stops both copies, vfunc **+0xE8** (`0x6BFF7E`): it stops the sound on the receiver, then calls +0xE4. The dead-speaker path just never calls it.

Fix used by the mod: hook the only call to `0x6C15A3`, which is at **0x6C2DA4** (`E8 FA E7 FF FF`, inside the bark tick `0x6C2D10`, vfunc +0x68). Before vanilla runs, check whether the entry is the relayed line (`mgr+0x13C == entry id`, not an HQ line) and the speaker is dead. If so, call +0xE8. Nothing reads the audio state: that would differ between co-op PCs.

- A relay only exists for a bark that has started: +0xE0 (`0x6C0ABE`, which calls +0xEC) is called from the bark start `0x6C1770` after it sets entry +0x24 bit1.
- `ONO_DIE` is never in retail `m_RadioBarkList`, so the mod doesn't repeat vanilla's ONO_DIE test.
- Entry +0x1C bit2 can be set while the relay still holds the line: offline, `0x6C15A3` sets it when less than 0.1 s (`0xF3DC28`) of the sound is left, without ending the relay. The mod still stops the radio then, but sends no suspicion event.

## UEAIBarkManager

- vtable **0x1063F54**; the base UEBarkManager vtable is 0x1000104.
- Instance: `[AIManager + 0x46C]`.
- `AIManager = 0x5817C7()` (cdecl; it returns `[GameInfo(0x592735()) + 0x11B8]`; older notes call it EchelonLevelInfo / ELI).

| Offset | Meaning |
|---|---|
| +0x28 | → +0x3C → +0x48 = audio subsystem (UDareAudioSubsystem, vtable 0xF4A494) |
| +0x2C | LevelInfo (→ +0x7FC game info → +0x3C0/+0x3C4 player controller TArray; pawn = `[pc+0x388]`) |
| +0x60 | bit0 radio system enabled |
| +0x6C | base radio actor |
| +0x114 | relay start time |
| +0x130 | radio speaker pawn (0 when `+0x158 & 3`) |
| +0x134 | radio receiver pawn |
| +0x138 | relay priority |
| +0x13C | entry id of the relayed bark |
| +0x140 | relayed USound* |
| +0x158 | bit0 "HQ" bark (no speaker; only the receiver plays it: FIG_READY, REA_PAAGS, INV_CAMERA, AWT_CHAT…); bit1 INV_CAMERA |
| +0x16C | radio animation |

| vfunc | Address | What |
|---|---|---|
| +0x68 | 0x6C2D10 | Tick. Calls 0x6C15A3 for each active entry (thiscall(entry, arg), ret 8) from 0x6C2DA4 |
| +0x7C | 0x57E60B | IsFinished |
| +0xBC | 0x6C0094 | SetRadioEnabled |
| +0xC0 | 0x6C01B1 | OnPawnRemoved(pawn): stops both copies; only called from 0x650703 (EMP disruption behaviour) |
| +0xDC | 0x6C09F1 | Find receiver: nearest AI to the player, from list `[AIManager+0x45C]` (+0x38 data, +0x3C count; element = controller, `+0x5D0` pawn) |
| +0xE0 | 0x6C0ABE | |
| +0xE4 | 0x6BFEF4 | EndRadio(entry): stops the radio animations; clears the relay if the entry id matches |
| +0xE8 | 0x6BFF7E | StopRadioAndEnd(entry): StopSound on the receiver's copy, then +0xE4 |
| +0xEC | 0x6BFFD8 | Start relay: plays the same sound on the receiver (slot 0xB/0xC/1); radio anim via pawn vfunc +0x320 |

Active bark entry (0x28 bytes):

| Offset | Meaning |
|---|---|
| +0x00 | id |
| +0x08 | variant index |
| +0x0C | speaker pawn |
| +0x10 | USound* |
| +0x14 | FName |
| +0x1C | flags: bit0 radio, bit2 finished (or within 0.1 s of the end, offline only) |
| +0x24 | flags: bit0 dry play, bit1 started, bit2 radio slot 0xC, bit3, bit4 |

## Audio subsystem (UDareAudioSubsystem, vtable 0xF4A494)

| vfunc | Address | Signature |
|---|---|---|
| +0x74 | 0x4755E4 | StopSound(actor, sound, int 0, float 0). Removes every pending match (list +0xD8) and stops the **first** match in the playing list (+0x68), even one already stopped (instance +0x1C bit 0x80, set here) |
| +0x8C | 0x477F51 | Play(actor, sound, slot, 0, 0.0, bool, -1) |
| +0x90 | 0x472FFD | IsPlaying(actor, sound): returns a count. Stopped (0x80) instances count while SyncSim is up |
| +0xB8 | | position |

So "StopSound while IsPlaying" never reaches a second instance: every call hits the same first one.

### Bark end in co-op

`[0x142DFC4]` is set when SyncSim starts (0x7C392F) and cleared at teardown (0x7C410C). While it is set, `0x6C15A3` skips the 0.1-s near-end check and IsPlaying counts stopped instances, so a local StopSound doesn't end a bark early on one PC. Bark end (IsFinished `0x57E60B`: no copy playing on the speaker or on the radio actor `mgr+0x6C`) is what vanilla's AI already depends on (pawn vfunc +0x650).

## AI events

- Event names: the table at `0x4C7028`.
- Ids used:
  - `AI_INTERRUPTED_RADIO_CALL` = 0xFC
  - HEAR_NPC_HURT = 0x1A
  - HEAR_H2H_DEATH = 0x82
  - HEAR_BODY_FALL = 0xE4
  - INVESTIGATE_DEAD_BODY = 0x50
- The vanilla sender of 0xFC is `0x60C75D`. It is called only by UB_Sld_CombatBegin End (`0x60CC83`), when an NPC dies during its "contact" radio call. Ordinary radio barks never send 0xFC.

Event struct (0x3C bytes, zeroed before use):

| Offset | Meaning |
|---|---|
| +0x00 | type |
| +0x08 | location (vector; vanilla uses pawn+0x94) |
| +0x14 | instigator actor (vanilla: the player pawn) |
| +0x18 | source controller |
| +0x28 | flags: `|= 1` always; `|= 2` when the target is not alerted (`[ctrl+0xBE0]` vfunc +0x108 == 0) |
| +0x38 | must be 0 |

- Delivery: `0x5121E3(targetController, &event, 0, 0)` (thiscall). It needs `ctrl+0x5E8` (the brain). With flags 0 it is synchronous, and the brain copies the event, so a stack event is fine.
- Pawn → controller: `pawn+0xA38`. Controller → pawn: `ctrl+0x5D0`.
- Perception resolves the event's target in `0x7E26AC`:
  1. event+0x14 if it is a player (`[actor+0x64] & 0x100000`);
  2. otherwise event+0x18 controller vfunc +0x50C;
  3. otherwise the current target.

  The generic branch dereferences the result with **no null check**, so always put a valid player pawn in +0x14.
- The investigation point is the event location: `0x4C948D` returns &event+0x08, and the +0x14 actor's location only when +0x08 is (0,0,0). ConvictionRadioGhost puts the dead speaker's position there.
- When a guard starts an investigation, `0x610687` passes the event on to every other living guard within 1000 units (`0x5817DA`) who doesn't have it yet, unless the row's reaction type is 5.

## Diversion table (event → reaction)

- `[AIManager+0x5AC]` = TArray data and `[AIManager+0x5B0]` = count (0x800 entries).
- Index = `soldierClass * 256 + eventType`, with the class at `[AIManager+0x5CC]` (0..4). Accessor: `0x581E2F`.
- Built per level by `0x586D99` (`thiscall(aiManager)`, no stack args), called only from **0x591102** (`E8 92 5C FF FF`). Source: aiconfig.ini `m_astDiversionList`; fMinLKPDistanceRatio is stored squared.
- 0x38-byte row (checked against the live table and the INI; field getters 0x581E95..0x581FD9):

| Offset | Field |
|---|---|
| +0x00 | eSoldierClass |
| +0x01 | eAwarenessLevelMin (DEFAULT 0, INVESTIGATE 1, SEARCH 2, APPROXIMATE_LKP 3) |
| +0x02 | eActionType (None 0, PostInvestigate 1, Search 2, ApproximateLKP 3, UnifiedLKP 4) |
| +0x03 | eInvestigateType (None 0, Interaction 3) |
| +0x04 | eEventType |
| +0x05 | eReactionType (None 0, Ignore 1, Big 3) |
| +0x06 | eInvestigateSpeed (None 0, Walk 1, Run 3) |
| +0x07 | eCitReaction (NONE 0, PANIC 5) |
| +0x08 | eAwarenessLevelMax |
| +0x0C | fRange |
| +0x10 | fCitRange |
| +0x14 | fPostInvestigateTime |
| +0x18 / +0x1C | fMinDelay / fMaxDelay |
| +0x20 | fStopDistance |
| +0x24 | fIgnoreTimeAfterGunFire |
| +0x28 | iPriority (int) |
| +0x2C | fMinLKPDistanceRatio² |
| +0x30 | fAwarenessValue |
| +0x34 | bit0 bReactInCombat |

Relevant retail aiconfig.ini rows:

| Event | Reaction |
|---|---|
| INTERRUPTED_RADIO_CALL | Priority 1; DEFAULT → DEFAULT; fAwarenessValue 1.0; fRange 1e10; **RT_Big, IT_None** (a startle with no investigation); delays 1–2 s |
| HEAR_NPC_HURT | DEFAULT → INVESTIGATE; IT_Interaction; IS_Walk; AT_PostInvestigate 10 s; delays 0–0.4 s; bReactInCombat false |

ConvictionRadioGhost hooks the call at 0x591102 and patches the 0xFC rows as soon as each level's table is built, so every 0xFC event that level (vanilla's, ConvictionSmartAI's, its own) gets the same reaction. It copies the configured template event's row, then puts back the soldier class (+0), event type (+4), eCitReaction (+7), fRange (+0xC), fCitRange (+0x10) and priority (+0x28). It only touches rows whose +4 byte already equals the event id and whose eInvestigateType is still IT_None: ConvictionSmartAI's [Reactions] default already makes 0xFC an investigation, and that wins. Editing `aiconfig.ini` in the UMD would do the same statically.
