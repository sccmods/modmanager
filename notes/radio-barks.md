# Radio barks, AI events and the diversion (reaction) table

Findings from writing ConvictionRadioGhost (`mods/RadioGhost/`; its `re/` folder has the Ghidra driver). All addresses are `Conviction_game.exe` VAs (base 0x400000).

## The "ghost radio" bug

When a guard speaks a radio bark, the line is played twice: once on the speaker, and once on a second guard's radio (the receiver, who also plays a radio animation). If the speaker dies mid-line:

- `0x6C15A3` (per-bark update) sees that the speaker is dead (pawn vfunc +0x2D0 != 0) and the bark is not `ONO_DIE`.
- It stops **only the speaker's copy** (audio vfunc +0x74).
- It then calls bark manager vfunc **+0xE4** (`0x6BFEF4`, EndRadio). EndRadio clears the relay state but never stops the receiver's copy.
- Vanilla has a function that stops both copies, vfunc **+0xE8** (`0x6BFF7E`): it stops the sound on the receiver, then calls +0xE4. The dead-speaker path just never calls it.

Fix used by the mod: hook the only call to `0x6C15A3`, which is at **0x6C2DA4** (`E8 FA E7 FF FF`, inside the bark tick `0x6C2D10`, vfunc +0x68). Before vanilla runs, check whether the entry is the relayed line, the speaker is dead and the receiver is still playing it. If so, call +0xE8, then repeat StopSound while IsPlaying (StopSound stops only the first playing instance).

## UEAIBarkManager

- vtable **0x1063F54**; the base UEBarkManager vtable is 0x1000104.
- Instance: `[EchelonLevelInfo + 0x46C]`.
- `EchelonLevelInfo = 0x5817C7()` (cdecl; it returns `[GameInfo(0x592735()) + 0x11B8]`).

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
| +0xDC | 0x6C09F1 | Find receiver: nearest AI to the player, from list `[ELI+0x45C]` (+0x38 data, +0x3C count; element = controller, `+0x5D0` pawn) |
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
| +0x1C | flags: bit0 radio, bit2 finished |
| +0x24 | flags: bit0 dry play, bit1 started, bit2 radio slot 0xC, bit3, bit4 |

## Audio subsystem (UDareAudioSubsystem, vtable 0xF4A494)

| vfunc | Address | Signature |
|---|---|---|
| +0x74 | 0x4755E4 | StopSound(actor, sound, int 0, float 0). Removes every pending match but only the **first** playing instance |
| +0x8C | 0x477F51 | Play(actor, sound, slot, 0, 0.0, bool, -1) |
| +0x90 | 0x472FFD | IsPlaying(actor, sound): returns a count |
| +0xB8 | | position |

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

  The generic branch dereferences the result with **no null check**, so always put a valid player pawn in +0x14. The investigation point then becomes that player's location.

## Diversion table (event → reaction)

- `[ELI+0x5AC]` = TArray data and `[ELI+0x5B0]` = count (0x800 entries).
- Index = `soldierClass * 256 + eventType`, with the class at `[ELI+0x5CC]` (0..4). Accessor: `0x581E2F`.
- Built per level by `0x586D99`, from aiconfig.ini `m_astDiversionList`. The rows are copies of the INI struct with field +0x2C squared.
- 0x38-byte row:

| Offset | Field |
|---|---|
| +0x00 | eSoldierClass (byte) |
| +0x04 | eEventType (byte) |
| +0x01..+0x03, +0x05..+0x08 | other byte enums (alertness from/to, reaction type, investigation type and style, …) |
| +0x0C..+0x30 | floats (awareness, range, delays, …) |
| +0x28 | iPriority (int) |
| +0x34 | bit0 bool (e.g. bReactInCombat) |

Relevant retail aiconfig.ini rows:

| Event | Reaction |
|---|---|
| INTERRUPTED_RADIO_CALL | Priority 1; DEFAULT → DEFAULT; fAwarenessValue 1.0; fRange 1e10; **RT_Big, IT_None** (a startle with no investigation); delays 1–2 s |
| HEAR_NPC_HURT | DEFAULT → INVESTIGATE; IT_Interaction; IS_Walk; AT_PostInvestigate 10 s; delays 0–0.4 s; bReactInCombat false |

ConvictionRadioGhost overwrites the 0xFC rows at runtime. It copies the configured template event's row, then restores the original soldier class (+0), event type (+4), priority (+0x28) and any float ≥ 1e9 (the range). It only touches rows whose +4 byte already equals the event id. Editing `aiconfig.ini` in the UMD would do the same statically.
