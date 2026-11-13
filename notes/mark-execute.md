# Mark & Execute (`UEPLMarkManager`)

Player mark manager: RTTI `.?AVUEPLMarkManager@@`, vtable **0x10A9A9C** (base `UEMarkManager` 0xF5EECC). One per player controller, at controller+0x11F0 (the SEQ jobs read `pawn+0x5F0 → controller`, then `+0x11F0`). None of the functions below is called directly; every call goes through the vtable. Decompile them with `scripts/nokill-re/dec.ps1` (see [README.md](README.md#tools)).

## Fields

| Offset | Meaning |
|---|---|
| +0x2C / +0x30 | `TArray` of marks (data / count), 0x18-byte entries: +0 pawn, +8 flags (1 = valid, 2 = new, 4, 8, 0x10), +0x14 byte |
| +0x3C, +0x40 | max marks = `[+0x40] + [+0x3C]` (slot +0x78, 0x49B211; +0x3C copied from controller+0xC58 at Init) |
| +0x5C | execution tokens. +1 at 0x774574 (capped by `[+0x124]`), −1 at 0x774587, zeroed by 0x77427B and SetEnabled 0x776137. Serialized by slot +0xBC |
| +0x64 | controller, +0xB8 pawn (set in Init, slot +0x68) |
| +0xC0 | flags: 0x1 executing, 0x20 **execute without tokens**, 0x80, 0x100, 0x200, 0x1000 |
| +0xCC | flags: 0x1 marking allowed, 0x4, 0x8, 0x40 forced execute available |
| +0x174 / +0x178 | second pawn array searched by slot +0x124 |

## Vtable slots

| Slot | VA | ret | What |
|---|---|---|---|
| +0x068 | 0x775405 | 8 | Init(controller, pawn) |
| +0x06C | 0x776167 | 4 | Tick(dt) |
| +0x070 | 0x7763A0 | 8 | FindMarkTarget(int, int): candidate under the reticle (also scores already-marked pawns), traces visibility |
| +0x074 | 0x7742AD | 0 | TryMark(): mark button. FindMarkTarget → unmark (+0x80) when already marked, else AddMark (+0x128); plays the fail sound `[+0xA0]`/`[+0xA4]` |
| +0x078 | 0x49B211 | 0 | MaxMarks |
| +0x080 | 0x775950 | 8 | Unmark(pawn, playSound) |
| +0x084 | 0x773F9F | 4 | IsMarked(pawn) |
| +0x0A0 | 0x77422A | 0 | **CanExecute**: `flags+0xC0 & 0x20 || tokens > 0`. The CE "Execute On" cheat nops the `jle` at 0x774238 |
| +0x0B0 | 0x77423E | 0 | IsExecuteAvailable: pawn busy checks (0x5548EF, 0x56686E) → 0; `+0xCC & 0x40` → 1; else CanExecute |
| +0x0B8 | 0x776137 | 8 | SetEnabled(on, clear): clear → ClearAllMarks (0x7759DD) and tokens = 0; bit 1 of +0x60 |
| +0x0C4 | 0x7777BA | 4 | Execute(int): starts the execution (0x775A9F) |
| +0x0CC | 0x7740F4 | 0 | IsExecuting (`+0xC0 & 1`) |
| +0x0D8 | 0x774D42 | 0 | mark count (`[+0x30]`) |
| +0x110 | 0x776162 | — | jmp ClearAllMarks 0x7759DD |
| +0x120 | 0x77478B | 8 | FindMark(pawn, int* index) |
| +0x128 | 0x777252 | 8 | **AddMark(pawn, force)**: the only code that appends to the mark array (0x77729D). Calls CanMark |
| +0x12C | 0x7747C0 | 0xC | **CanMark(pawn, force, int* reason)**: needs `+0xCC & 1` or force, slots free (reason 1 = full), not marked by the coop partner (reason 2) |

## Retribution mode

Slot +0x100 (0x77524E) `StartRetribution(int rage, float duration)`: with `rage != 0` it sets `+0xCC |= 0x40` (execute available without tokens), pawn+0x68C |= 2, slow motion and the RetributionRage sound; it always sets pawn+0xC74 = FLT_MAX and the duration at +0x15C. Slot +0x104 (0x775D72) stops it (pawn+0xC74 = −1, clears 0x40, ClearAllMarks). The retribution tick 0x775E92 runs only while `+0xCC & 0x40` and calls +0x104 when the duration runs out. Callers: `UEPLSEQJobStartRetributionMode` / `…Stop…` (0x723C10 / 0x723CE9) and the console handler 0x598FD6. Story use: 03_Airfield, 06_WindowlessBuilding (`WithRageMode=0`), 08_ThirdEchelon_B `BB10_Retribution` (`WithRageMode=1`). No sequence waits for an execution there.

## Script jobs

`UEPLSEQJob*` vtables are 0x90 bytes; parse is slot +0x5C, execute +0x60 (reading +0xEC/+0xF0 lands in the next class's vtable).

| Job | vtable | execute | What it does to the manager (`controller+0x11F0`) |
|---|---|---|---|
| PlayerMark | 0x10998D4 | 0x722EAD | `Object` empty → TryMark (+0x74), else AddMark(obj, force=1) (+0x128) |
| PlayerForceMarkAlways | 0x1098D94 | 0x721679 | ClearAllPreviousMark → +0x110; `+0x54` bit 1 = Enable (CanMark accepts while set); Enable → max slots +0xE4(NbrMark), +0x9C × NbrToken |
| PlayerExecute | 0x10989A4 | 0x721132 | Execute(1) (+0xC4) |
| PlayerAddExecuteToken | 0x1097C24 | 0x720531 | +0x9C(0) |

## Story scenes that need Mark & Execute

Found by unpacking every story map's `sequences/` folder from its UMD (`scripts/nokill-re/seqdump.py` prints one sequence XML compactly):

| Map | Sequence | Waits for |
|---|---|---|
| 01_Market | `SE190_NewFlashback` | the flashback; plays `se200`, the execution itself is an animation on a raw Y press (`RAW_BUTTON_INPUT`) |
| 01_Market | `se200_Tuto_MarkAndExecute` | `MAE_NPC_WAS_MARKED` on EAIGramkosThug_2 and _4 (marks made through the PlayerMark job) |
| 01_Market | `BB03_MAE` | all buttons off; `MAE_NPC_WAS_MARKED` on EAIGramkosThug_5 and _6 with the normal mark button, then `SAM_ACTION_EXECUTE` and `SAM_ACTION_EXECUTE_FINISHED` before control returns |
| 11_WhiteHouse_B | `se280_Spec_BeforeInterrogateReed` | ForceMarkAlways(Enable=1, NbrMark=5, NbrToken=1); 5 × `SAM_ACTION_MARK`; then interrogation by button |
| 05_WashingtonMonument | `SpotterMark` | nothing; the script marks the three spotters (PlayerMark with Object) |

The `Global_Tutorial_*` sequences in every map only show tutorial text on M&E events.

## Sequences (SEQ)

- `SEQSequence` vtable **0x11475CC**. Every start goes through `SEQSequence::Start` **0xAD1819** (`__thiscall`, no args; callers 0xABC3E5, 0xABDCED, PlaySequence 0xAE1ADA, StartSequence job 0xAE2553). StopSequence job → 0xAD047C(1).
- `+0x40` FName dword (index in the low 19 bits, number << 19), the XML `name`. `+0x44`/`+0x4C` indexes of related objects in the SEQ object table. `+0xD0` state: Start sets 2; 0xAD0537 treats 2, 3, 5 as active.
- SEQ object table: `TArray` data `[0x148C474]`, count `[0x148C478]` (entries may be null).
- `FName(const char*, EFindName)` = 0x458F10, `__thiscall(FName* out, …)`, ret 8. Find mode 0 never adds a name.

## ConvictionNoMarkExecute

Source: `mods/NoMarkExecute/`.

Points slots +0x70, +0x74, +0xA0, +0xB0, +0xC4, +0x128 and +0x12C at gates and puts a jmp to the same gate on each vanilla entry. A gate calls the vanilla code (through a trampoline built from the known vanilla prologue bytes, so another plugin's entry hook is bypassed) only while a sequence named in `AllowDuringSequences` is active; otherwise it returns 0 (CanMark sets `*reason = 0`). Active sequences are recorded by a hook on SEQSequence::Start, with a throttled scan of the SEQ object table as a fallback (for example after a checkpoint load). `AllowRetribution=1` also lets everything through for a manager in retribution mode: slots +0x68 (Init, 0x775405), +0x100 (StartRetribution) and +0x104 (StopRetribution) are wrapped (vtable only) to keep the set of managers in retribution; Init removes a manager so a new object at a reused address does not inherit it. `AllowSpotterMarks=1` adds `SpotterMark` in a scripted-marks-only mode: AddMark / CanMark pass when `force != 0` (PlayerMark with an Object; the mark button's TryMark passes 0), everything else stays blocked; needed because that sequence never stops. 07_LincolnMemorial has no scripted marks or M&E waits (all 139 sequences checked). A watchdog re-asserts the slots and entries every `WatchdogMs`. Melee takedowns still work (they only earn a token, which can no longer be spent).

## HUD mark counters (`FlashHudMarkerManager`, `hud_bar.gfx`)

The chevrons above the weapon panel are `_root.HUDBar.HUDMarkersMod.Marks.HudMarkCounter1..9`; `HUDMarkersMod.execText` is the "execute available" text. All the code that drives them is in 0xD96000–0xD99000, and the counter count always comes from the mark manager's MaxMarks (slot +0x78, 0x49B211, `[+0x40] + [+0x3C]`; the function is shared with the `UEMarkManager` vtable 0xF5EF44):

- 0xD97E96 (called from the update 0xD980F7 at 0xD98212 and from 0xD7FB4A) polls MaxMarks every tick. When it differs from the cached `hud+0x8C`, it slides `Marks._x` (only if IsExecuteAvailable), stores it, and calls 0xD9771A.
- 0xD9771A hides all nine counters (element vf+0xB8, visible 0), shows 1..MaxMarks (`Unmarked` state unless `hud+0x84`), then maps the existing marks onto counters `hud+0x8C − i`.
- 0xD980F7 also reads +0x78 into `hud+0x8C` (0xD981AF, 0xD981E3) and skips the execText slide when `hud+0x8C <= 0`.

MaxMarks = 0 for these callers therefore removes every chevron, and a later non-zero value brings them back on the next tick. Missing counter clips (index ≤ 0) come back null and are skipped.

ConvictionNoMarkExecute `HideMarkCounters=1`: points slot +0x78 at a gate (slot only, never the shared entry) that returns 0 when the return address is in 0xD96000–0xD99000 and the manager is not allowed (same `Allowed()` as the other gates). Every other caller gets the vanilla value.
