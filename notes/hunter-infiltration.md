# Hunter / Infiltration: areas, gates, spawners

How Deniable Ops Hunter (EGameMode 1) and Infiltration (EGameMode 5, "PureStealth") decide when you may move on, and how ConvictionNoKill changes that. Addresses are absolute VAs in `Conviction_game.exe` (base 0x400000). The decompiles came from Ghidra 12.2 (headless; driver and helper scripts in `scripts/nokill-re/`).

## Areas = black boxes

A co-op map is split into **black boxes** (BB), joined by `AECoopGateBBLVolume` gates. Each gate has two `AECoopGateHoldVolume` sides (`gate+0x3A8` forward, `+0x3AC` backward); `hold+0x488` is the BB id that the side leads to. `gate+0x3B0` is the side the gate is currently switched towards.

| What | Address | Notes |
|---|---|---|
| Current BB id | `0x550A93` `int __cdecl()` | `GetEngine()->vf1C0()` |
| Set BB | `0x550AAF` | `GetEngine()->vf1BC(id)` |
| Next BB | `0x550E31` `Hold* __thiscall(mm, int bb)` | -1 = current. Walks `mm+0x3AC` (gate list, count `+0x3B0`), returns the adjacent side with a **higher** id, or null = **final area** |
| BB info | `0x593558` `__thiscall(levelInfo, id)` | `levelInfo+0x1538` array, stride 0x28 |
| Per-mode spawner of a BB | `0x550EA7` `__thiscall(mm, id)` → `0x550B53` | picks BBInfo field by mode byte `[[GameInfo+0x7FC]+0x3FC]`: 1 Hunter +0x24, 2 CoopStory +4, 3 LastStand +0xC, 4 FaceOff +8, 5 PureStealth +0x10 |
| BB transition | `0x550EC5(oldId, newId)` | old spawner `vf490(0)` (disable), set BB, event 0x2A, new spawner `vf490(1)`; clears alarm flag `[LevelInfo+0x390] &= ~0x100000` |
| Gate passed | `0x550FF3(gate)` | transition to `gate->[0x3B0]->[0x488]` |

## Gate lock (`AECoopGateBBLVolume`, vtable 0xFF65D4)

`IsLocked(int* reason)` **0x55DE64**, re-evaluated in the gate's Tick (0x55E41E):
1. not `gate+0x3E0 & 1` (allow backtrack) and target side == backward side → locked, reason 1 (**no backtrack**, 3D text `generic_gen_3_Gatenobacktrack.swf`)
2. `gate+0x3B8 & 1` → locked (scripted, `UESEQJobSetGateLocked`)
3. match manager `[0x141E8FC]->vf504()` false → locked

## Match managers

Vtables: AEMatchManager 0xFF1D64, CoopStory 0xFF22F4, FaceOff 0xFF2884, **Hunter 0xFF2E74**, **PureStealth 0xFF3414**, LastStand 0xFF39B4. Global instance `[0x141E8FC]` (set in 0x55106D).

| Slot | Hunter | PureStealth | Meaning |
|---|---|---|---|
| +0xA4 | 0x5536AD | same | Tick: time limit → `vf588(0,1,..)` + `mm+0x398 |= 1` |
| +0x4E8 | 0x553724 | same | `SetRemaining(n, notify)`: stores `mm+0x450`; on >0 → 0: `notify ? vf58C : vf598` |
| +0x504 | 0x553772 | same | `CanOpenGates`: `mm+0x450 <= 0 && !(mm+0x398 & 1)` (base returns 1) |
| +0x508 | 0x553852 | 0x553C13 | `OnGateSwitched(gate)`: 0x550FF3, resets BB timers. PS first calls 0x553789 for the BB it leaves |
| +0x548 | 0x553A3A | 0x553C56 | player detected: flags `+0x45C` (Archer, type 0x16) / `+0x464` (Kestrel, 0x17). PS then ends the match as failed (`INF_ADT`/`INF_KDT`/`INF_GDT`), after `m_TimeoutEndMissionOnDetection` |
| +0x58C | 0x553AA4 | 0x553BF6 | area cleared: 0x553987 (tell players about the next gate) + 0x553789 |
| +0x598 | 0x5538B5 | (none) | count reached 0 without notify (multi-BB spawner, non-final BB) |

`0x553789(bbId)` = BB complete: `mm+0x478 = id`, event 0x29, BB time, `vf590(id)`, and if `0x550E31(-1)` is null → `vf588(1,0,0,-1.0)` = **match won**. End-report keys: `HUN_GST/GED/KKD/AKD/PER`, `INF_GDT/KDT/ADT/GST/GED`.

Other MM fields: `+0x450` enemies remaining (HUD "EnemiesLeft"), `+0x398` bit0 match over, `+0x460` time limit (s), `+0x46C` BB start time.

## Hunter spawners

Classes: `AECoopSpawner` 0x104D834 → `AECoopHunterSpawner` 0x104E224 → `AECoopMultiBBHunterSpawner` 0x104E71C (one spawner reused across BBs; `ResetECoopSpawner` sequence job calls `vf4EC(IsFinalBB)` + `vf4E8` = 0x6B09C1 reset). Config: `[EchelonAI.ECoopHunterSpawner]` in `huntermatchmanager.ini`.

| Field | Meaning |
|---|---|
| +0x388 byte | state machine (0 init, 1–5) |
| +0x38C | flags: bit0 enabled (`SetEnabled` = vf490 = 0x6AFE7A), bit1 detection reinforcements sent, 0x20 grouped reinforcement, 0x80 random initial spawn, 0x400 `m_bSpawnReinforcementsOnDetection`, 0x800 `m_bResetDetectionOnVanish` |
| +0x390 | reinforcement pool (`m_fSoloTotalEnemyRatio` scales it; MultiBB saves it at +0x4E4) |
| +0x394 / +0x398 / +0x39C | initial spawn / wave size / kills for new wave |
| +0x430 / +0x434 | TArray of live pawns (count = alive) |
| +0x440 | deaths since last wave |
| +0x444 | pending spawns of the current wave |
| +0x4E8 bit0 | IsFinalBB (multi-BB only) |

- Remaining sent to the MM = `alive + (bit1 ? +0x390 : +0x444)`.
- Detection reinforcements: `0x6ADEB1`, when `[0x5817C7() + 0x390] & 0x100000` (alarm) is set and flag 0x400 is on and bit1 is clear.
- Death bookkeeping: `0x6AF0ED` (removes from +0x430, `+0x440++`, adds to the dead list, `SetRemaining`). Deaths are processed from a per-tick list (`0x58F8DE`), so this can run a frame after the kill.
- `0x6AF542` (on enable/disable) deactivates unalerted pawns when the spawner is disabled; alerted ones keep going.
- `0x5817C7()` = `[GameInfo + 0x11B8]` (EchelonLevelInfo).

## Killing a pawn the way level scripts do

`UESEQJobKill` (vtable 0xF5833C, execute 0x4D3CCF) calls `pawn->vf5E0(killer, 2, !SkipReaction, 0)`. For every AEPawn/AEAIPawn that is **0x55558D** (`ret 0x10`), which builds a damage record and calls `vf5D4` (AEAIPawn 0x4C23DA → 0x55B01D). Damage is ignored unless `pawn+0xA58 & 8` (alive).

## Hunter HUD (`FlashHudHunter`, vtable 0x11B70E4)

Used by both Hunter and Infiltration (it picks `HunterInst` / `InfiltrationInst` text). Element calls: vf+0x38 = Invoke `__cdecl(hud, result*, FString* path, const char* fmt, ...)` (0x8DF7FB; result is 0x34 bytes, which the callee constructs; afterwards the caller runs `0x40C412(result+0x20)` and `0x40C431(result+0xC)`), vf+0x6C = set float, vf+0x74 = set string. FString: ctor `0x40C571(const char*)` (`__thiscall`, ret 4), dtor `0x40C431`.

| Slot | Function | What |
|---|---|---|
| +0xC4 | 0xDAFEDC | reset: clears state, sets **+0xB4 = 1** (show request) |
| +0xD4 | **0xDB08E4** | `Update(float dt)`, ret 4. Returns at once if `+0x28 == 0` |
| +0xD8 | 0xDAFB47 | gather: +0x80 = `mm+0x450` (remaining; previous in +0x84), +0x78 = `player+0x38C` bit1, +0xA8 = time value (`0xDB9D20`) |

In Update:
- `+0xB4 && !+0x70` → +0x70 = 1, `_root.HunterDisplayStatus("B", 1)`.
- `+0x78 && +0x70` → +0xB4 = +0x70 = 0, `HunterDisplayStatus(0)`.
- Count change → `_root.HunterUpdateStatus("WB", text, flag)`. The text is +0x168 (`"%s %i"`, EnemiesRemaining label + count), or +0x190 (zone cleared) when the count reaches 0.
- `HunterMod.HunterStatus.Enemies/EnemiesLeft.txtField.text` carry the time value (empty when < 0), not the count. `HunterDisplayReport` is the end-of-area / end-of-match report.

(0xDB2229 is the LastStand counterpart: waves, `EnemiesRemaining`, `WaveCleared`.)

## ConvictionNoKill

Source: `mods/NoKill/`. It replaces vtable slots +0xA4, +0x504 and +0x508 of the Hunter and PureStealth managers:
- **Tick**: latches "detected in this BB" when the alarm flag or spawner bit1 is seen; reset when the BB id changes.
- **CanOpenGates**: vanilla result, or true when enemies remain but the BB is not detected and is not the final one.
- **OnGateSwitched** going to a higher BB with enemies left: zero the spawner's +0x444, kill its live pawns with 0x55558D (no killer, no reaction), then if `mm+0x450` is still > 0 call `SetRemaining(0, notify)` (notify 0 only for a non-final multi-BB spawner), so the game's own area-cleared path runs; then the original handler transitions.
- **HUD** (`HideEnemyCountUnlessRequired`, optional; its own signature set, and a mismatch only disables this part): replaces FlashHudHunter +0xD4. While kills are optional (mode on, match not over, area not detected, not the final area), the hook:
  - sends `HunterDisplayStatus(0)` when hiding starts and on every count change,
  - sets +0x84 = +0x80, so the update sends no `HunterUpdateStatus`,
  - keeps +0xB4 at 0 during the update.
  
  Once kills are required, +0xB4 is back and +0x84 is set to differ from +0x80, so the game shows the panel and resends the count.
- In game, blocking only `HunterDisplayStatus` was **not enough**: "ENEMIES REMAINING 10" still appeared on load (St Petersburg, Hunter). `HunterUpdateStatus` brings the text up on its own.
- Seen in game (Hunter): the gate opened undetected with 10 alive; the detection latch fired when the alarm went off.
- Every address is byte-checked at load. Co-op behaviour has not been checked.

## Match-start voice and banner

What plays at the start of a Hunter / Infiltration match:
- **Voice** ("You know the drill. Keep it clean, efficient and quiet."): a handler bark (barks.xml family `COOP HANDLERS`, e.g. BEN_HANSEN `HUN_GST` "Coop_HunterMode_GameStart", 7 variations `PLAY_AI_BENH_HUN_GST_0n`). Match manager slot **+0x57C**: Hunter 0x553AF3 ("HUN_GST" at 0x1009C24), PureStealth 0x553D4C ("INF_GST" at 0x1009C64). Each builds an FString on the stack and calls **+0x4AC** = 0x5511E2 (`PlayHandlerBark(FString key)` by value, freed by the callee): the first player pawn's `+0x388` that passes a flag check → `[[LevelInfo+0x46C]]` bark manager vf+0x5C. Other keys in the same string table (0x1009C24..): HUN_GED/KKD/AKD/PER, INF_GDT/KDT/ADT/GED. The music / ambience / SFX sliders don't affect it.
- **Banner** ("HUNTER: ELIMINATE HOSTILES. REMAIN UNDETECTED TO PREVENT ENEMY REINFORCEMENTS."): tutorial key `glb_tuto_COOP_2` (Infiltration `glb_tuto_COOP_4`, Last Stand `_1`, Face-Off `_3`). Each co-op map's `Global_GameMode` sequence runs `DisplayTutorialWithDuration(Character=Archer/Kestrel, Key=..., Centered=1, ForceVisible=1)`. `ForceVisible` bypasses the tutorials option. Job vtables: WithDuration 0xF62754, plain 0xF626C4; parse +0x5C (0x4F32F6 / 0x4F30FA), execute **+0x60** (0x4F31FC / 0x4F300C): if `job+0x38` (Character) is set, localize the key (`Localization\Tutorials`, `TUTORIALS`) and show it through HUD vf+0xB4 / +0xB8, then complete (0x7D3445) either way. Key FString: +0x3C (WithDuration) / +0x54 (plain).
- The loading movies (gameflow.ini `loading_seemless_movie_*`, e.g. C01_BANYA_SE510_Load_I.bik) and C00_TransAlternate_se00_US.bik have no speech.

## Report panel (start-of-match "debrief" and area debriefs)

The FlashHudHunter report (`_root.HunterDisplayReport`, stats from 0xDAF145). Its title is `HunterInst` ("Eliminate all enemies in the area.", MPINSTRUCTION) while mm+0x448 == -1. It is **not** the match-start banner (that is a tutorial, see above). In a Hunter run the start report never fired: hud+0x98 did not change after reset.

| Field / function | What |
|---|---|
| +0xC4 Reset 0xDAFEDC | `+0x98 = -1`, `+0x9C = old +0x98`, `+0xA0 = -1`, clears `+0x70/+0x74/+0x78/+0xB0/+0xB8`, sets `+0xB4 = 1`, sends HunterDisplayReport |
| +0xD8 Gather 0xDAFB47 (`ret 4`) | `+0x1B8` = localized `HunterInst` (Hunter, formatted with area+1) / `InfiltrationInst` → `+0x1A4` (banner). `+0x9C = +0x98`, `+0x98 = mm+0x478` (last completed area, set by 0x553789), `+0x90 = mm+0x448`, `+0xA0 = mm+0x44C` |
| Update 0xDB08E4 | `+0x98 != +0x9C` (0xDB0B77) → hides a shown report, `+0xB0 = 1` (0xDB0BD9, the only writer of 1). Next update: `+0xB0 && !+0x74` → show (`"BBB"`, +0x74, +0xBC, +0xC0), 0xDB0209 fills it, timer `+0xC8 = +0xC4`, hide when it runs out or the area / +0x90 changes |
| 0xDB0209 UpdateReport | title = `+0x1A4` (banner) when `+0x90 == -1`, else `+0x1CC` |
| mm+0x448 | -1 on gate switch (0x55386E); set by 0x55388E, called from 0x5538C1 (Hunter MM vtable +0x594) and 0x553C3B |

So the start report is the -1 → mm+0x478 change of `+0x98` on the first gather after a reset. A change from any other value is an area-cleared debrief.

## Voice barks (bark manager request, unprompted enemy lines)

Every bark goes through **UEAIBarkManager vtable 0x1063F54 +0x5C = 0x6C1D67** (slot at 0x1063FB0; nothing calls it directly; +0x60 0x6C1143 is a wrapper that calls through the slot):
- `int __thiscall Request(mgr, pawn, FString key, a5, a6, a7, a8, a9)`, `ret 0x24`. The FString (`{char* data, num, max}`, TCHAR = char in this build) is passed by value and freed by the callee (0x40C431). It returns the playing entry, or 0.
- Most refusals go through 0x6C1E68: `pawn vf+0x650(&key, 0, a9, 0)` (bark failed), then the key is freed and it returns 0.
- `pawn+0x6C5` is the bark class: 0x16 Archer, 0x17 Kestrel, 14..19 enemy factions. Handler lines (COOP HANDLERS: Ben Hansen / Maya Valentina; GRIMSDOTTIR `INF_*`) are requested with a player pawn, so only the key tells them apart.
- State lookup: `0x81C129(map 0x1426844, &0x416385(keyText))`. 0x416385 is a char-string hash.
- State record (0x5C bytes, filled by the barks.xml parser 0x6C2EFA): +0x14 float **Delay**, +0x18 Priority, +0x1C Polyphony, +0x28 name, +0x2C active count, +0x30 last played time (init -100), +0x34 bit0 IgnoreLowPriorityBarks.
- 0x6C1B11 refuses a state while `LevelTime - +0x30 < +0x14` or `+0x2C >= +0x1C`.

Handler state keys across all eight DO maps: BUK_FFP/FUP/HTM/OML/SUP/TUP/UPF, DET_PST, GEN_ADE/ATR/DET/KDE/KIN/KTR, HUN_ADE/AKD/GDE/GED/GST/KDE/KKD/PER, LST_EDE/EHI/ELW/EMD/GED/GST, MOZ_AKD/TSA/WTR, plus Grim's INF_ADT/GDT/GED/GST/KDT. Tom Reed also has GEN_ATR, GEN_KTR and MOZ_AKD.

The ARCHER and KESLER families have the same state names: `<ACTION>_MD-ACT|STL_ST-C0n` story variants, KND_STG1, CHK_STG1, HUM_SHD, and ONO_* pain / effort sounds.

Unprompted enemy lines are started by EchelonLevelInfo (`0x5817C7()`) timers. These are script floats that native code never writes:

| Function | Key | Condition |
|---|---|---|
| 0x58A2E6 | FIG_INSULT | `LevelTime >= +0x93C (last insult) + +0x940 + 2` |
| 0x58A43F | PCOM_GENSS / PCO_LFS_A / FIG_READY | every 2 s (`+0x924` / `+0x928 = 2.0`) and `LevelTime >= +0x944 + +0x948` |
| 0x58A5F0 | AWT_CHAT (walkie-talkie) | `+0x92C + +0x930` (it writes `+0x930 = 1.0` after each chat) and `+0x944 + +0x948` |
| 0x625F72, 0x687E81 | FIG_ULKP | `+0x944 + +0x948` |

`+0x944` is the time of the last unprompted line and `+0x948` is the shared gap between them. In barks.xml these states have Delay 4 (FIG_INSULT) and 7 (the others).

## ConvictionNoDebrief

Source: `mods/NoDebrief/`. Four independent parts, each with its own signatures:
- Voice barks: replaces bark manager slot +0x5C. Muted barks are refused the way the game does it (pawn vf+0x650, free key, return 0).
  - `CommandVoices=0` mutes the handler keys above.
  - `ArcherKestrelVoices=0` mutes class 0x16/0x17 lines that are not handler keys and not ONO_*.
  - `MuteBarks` takes a list of extra keys.
  - `EnemyBarkFrequency=f` divides ELI `+0x940` / `+0x948` and the Delay of each `EnemyBarkKeys` state (also tried with the ST- prefix / suffix from mgr+0xB8) by f. f=0 sets them to 1e6 s and also refuses the keys. The vanilla values are recaptured whenever the game rewrites them.
  - `LogBarks=1` logs every request.
- StartVoice: replaces Hunter / PureStealth MM slot +0x57C (skips the HUN_GST / INF_GST bark). In co-op both peers should match.
- ModeBanner / ExtraTutorials: wraps DisplayTutorial(WithDuration) execute +0x60 and clears job+0x38 for hidden keys during the call (confirmed in game: log line "Tutorial glb_tuto_COOP_2 hidden").
- Reports: wraps FlashHudHunter +0xC4 (Reset) and +0xD8 (Gather); ConvictionNoKill's +0xD4 is untouched. When a report is to be hidden, it sets `+0x9C = +0x98` so the update sees no change:
- after Reset (StartReport=0),
- after a Gather whose `+0x98` change came from -1 (StartReport=0) or from another value (AreaReports=0).

INI keys are live-reloaded (mtime checked every second).
