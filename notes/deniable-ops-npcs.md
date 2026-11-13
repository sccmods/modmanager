# Deniable Ops enemy voices and models

Why every Deniable Ops (coop-mode) map sounds English and looks the same on every tier, and the hooks that `ConvictionDeniableOpsNPCs` uses to fix it. Source: `mods/DeniableOpsNPCs/`.

All addresses are `Conviction_game.exe` VAs (base 0x400000). The mod byte-checks every one at load. Layouts computed from the UnrealScript classes drift (Actor +8, LevelInfo +0x18, GameInfo +4), because FString is 0x14 bytes in memory, so every offset below comes from native code that uses it.

## Modes and helpers

- Mode: `LI = 0x592735()` (GetLevelInfo), `GI = [LI+0x7FC]`, `mode = [GI+0x3FC]`. 1 Hunter, 2 Story, 3 LastStand, 4 FaceOff, 5 Infiltration (PureStealth).
- `GetEngine` 0x792C63. `engine->vf11C` = IsSolo. `engine+0xD4` = bIsCoop, set at 0x7A0C6E from `LevelInfo+0x70C & 0x8000`. `LevelInfo+0x70C` bit 5 = m_bIsDLCMap.
- StaticFindObject 0x44E286: `__cdecl(UClass*, outer, const char* name, int exactClass)`.
- StaticLoadObject 0x44EC58: `__cdecl(UClass*, outer, name, file, flags, sandbox)`. A failure only formats a warning (0x443C11) and returns NULL.
- ULegoPreset::StaticClass 0x41A5C4. `TArray<ptr>::AddItem` 0x87D941 (thiscall, arg = pointer to item). FString(const char*) 0x40C571 (thiscall, ret 4). FString is 0x14 bytes in memory.
- Map name from the session. The travel-URL builder 0x7C5C22 does `id = Session::GetInt(0)` (0x845154, ecx = `[0x142DFB8]`), then `list = 0x4ED6C8()` (singleton), then `entry = 0x8554CB(list, id)` (thiscall). The name is the FString at `entry+0x44` (char*, count at +0x48), and it goes into `open %s?#%u?GameMode=%s`. The list holds 0xAC-byte entries, each with sub-entries of 0x98 bytes at +0x9C (count +0xA0); the id is at +0x28 in both.
- **CreateFile import-table hooks don't stack.** ConvictionRPC (and the first version of this mod) saved `GetProcAddress(kernel32, CreateFileX)` as the original and then overwrote the import table entry. A plugin that loads later therefore removes an earlier plugin's hook. With both installed, RPC loads after DeniableOpsNPCs, so the first build of this mod never saw a UMD open ("map unknown"). This mod now reads the map from the session and keeps the file hook only as a fallback, chained to whatever the import table already held.
- The exe is **not** Large Address Aware (2 GB address space). Extra UMDs can be loaded at runtime: the PEC outfit packs use `UMDS\PEC-%s.umd` / `UMDS\PEC-%d-%s.umd` / `UMDS\PEC-Main.umd` (refs 0x4FDD5B, 0x4FE635, 0x4FF659). Each map's NPC packages are cooked into its own `.umd`, with textures in its `.ass` (30–40 MB + 60–110 MB per map).
- Deniable Ops maps: C01_MafiaClub, C02_Embassy, C03_Bunker, C04_ResearchBase, T05_Docks, T06_Cemetery, T07_Jail, T08_SecretLabs. T01/T03/T04 are versus maps. C05_Antonov has no spawners.

## Bark classes (EchelonLevelInfo.eBarkClass)

14 ArabicSoldier, 15 RussianSoldier, 16 RussianThug, 17 USElite, 18 USMerc, 19 USThug. Each has a bank `data\Sounds\PC\HDD\Packages\Barks_<CODE>.pk/.cpk` (about 150 KB each): ARABSO, RUSOLD, RUTHUG, USELIT, USMERC, USTHUG.

### Why solo is English

`AEAIController::SetType` 0x512770:
- It writes `pawn+0x6C5 = ctrl+0x44A` (m_BarkClass) at 0x5127AC.
- At 0x5127B2–0x5127E1: if `engine+0xD4` (coop level) is set and `GI+0x3C4` (pPlayerList.Num) == 1, it writes `pawn+0x6C5 = ctrl+0x441` (m_AlternateBarkClass) when that is non-zero.
- Every Russian coop controller has a US alternate. Solo Deniable Ops is therefore all USMerc / USElite.
- The 1-player test is the `jne` at **0x5127CF** (`75 16`). Patching it to `EB` keeps the native class.

### Bark bank loader 0x6C2EFA

The level's own list is a byte TArray at `bm+0x94` (count `+0x98`, level-list loop at 0x6C3C60). From it the loader loads 0xE ARABSO, 0x11 USELIT, 0x12 USMERC and 0x13 USTHUG.

The mode branch is at **0x6C3D12** (`mov eax,[ecx+2C]; mov eax,[eax+7FC]; movzx edi,[eax+3FC]`):
- Solo in modes 1/3/5: USELIT + USMERC.
- Coop on a DLC map, mode ≠ 3: USELIT + USMERC.
- Otherwise: RUTHUG + RUSOLD.
- It continues at 0x6C3DD2 (`xor ebx,ebx`).

Load call (vanilla at 0x6C3D94): `obj = [GetEngine()+0x48]; sub esp,14h; FString ctor(name) at esp; obj->vf198` (callee pops 0x14).

The mod mid-hooks 0x6C3D12 (9 bytes). In Deniable Ops it loads the configured list, minus banks already loaded from the level list, then jumps to 0x6C3DD4 with ebx = 0.

### barks.xml family filter 0x6C3447

`83 F9 11 74 E7 83 F9 12 75 20 EB E0`:
- Classes 0xF/0x10/0x11/0x12 (and 0xD, 0x15–0x19) are parsed when `engine+0xD4` is set.
- Other classes are parsed only if they are in the level list.
- ARABSO and USTHUG therefore have no lines in Russian coop levels even if their bank is loaded.
- Patch: `8D 41 F2 83 F8 05 76 E4 EB 20 90 90` (ecx-0xE ≤ 5 → keep), which covers 0xE..0x13.

### Bark play path and variations (for the solo line filter)

Request (bark manager vtable 0x1063F54 +0x5C = 0x6C1D67, see [hunter-infiltration.md](hunter-infiltration.md)) finds the state record (0x5C bytes) by key, then:
- `0x6C0574(state, pawn)` picks the state's family entry by `pawn+0x6C5`. Family entries are at `state+0x4C` (count `+0x50`), 0x1C bytes each: +0 bark class, +4 male count, +8 female count, +0xC person records, +0x10 person count.
- `0x6C07A2(pawn, family)` picks the person record (0x24 bytes, gender bit `+4 & 8`) as `pawn+0x850 % count`. Handler families (class 0x19/0x15/0x18) go by mode instead (BEN_HANSEN / MAYA_VALENTINA / TOM_REED / ANNA_GRIMSDOTTIR).
- vtable **+0xD8 = 0x6C1B11** `int __thiscall Play(mgr, state, person, pawn, a4, a5)`, `ret 0x14`. It refuses on Delay / Polyphony, then takes variation `person+0x08` and increments it (wrapping at `person+0x18`). **Variation choice is plain round robin.**
- Variation entries: `person+0x14`, 0x0C each: +0 USound* (object name at +0x20 = the barks.xml Filename without `DareStudio.`), +4 alternate USound* (used when the listener is a player on the radio), +8 play count.
- Class 0x19 entries skip +0xD8 and play `person+0x14[idx]` directly from Request.

All RUSOLD / RUTHUG lines are **Russian-accented English** (2,681 variations over 166 states, 4 voices: RUSOL1/2, RUTUG1/2). Many were written for two intruders: the co-op hostage states CO_CHK_DWE / SHO / WAI ("Drop your weapon or he's dead!"), CO_KILLSWI ("He's dead! That leaves one!"), and many ordinary FIG / PCO / INV / AWT lines with "them" / "they" / plural insults. The exclude list was built by decoding every variation, transcribing it with Whisper, flagging lines by keyword (`scripts/barks-re/rubarks_classify.py`) and reviewing them by hand (`rubarks_solo_list.py` holds the review decisions and writes `[SoloExcludeBarks]`; 417 lines are excluded). The transcripts themselves are game dialogue and are not included.

ConvictionDeniableOpsNPCs `SoloBarkFilter` replaces slot +0xD8. In solo Deniable Ops (`engine+0xD4` set, `GI+0x3C4 == 1`, mode 1/3/4/5) for pawn class 15/16, it moves `person+0x08` past variations whose sound name is in `[SoloExcludeBarks]`. If they are all excluded, it returns 0, which Request treats like any refusal (pawn vf+0x650). ConvictionNoDebrief replaces +0x5C and RadioGhost hooks the call at 0x6C2DA4, so all three coexist.

## NPC class (eSpawnerNpcClasses, spawner+0x38A)

0 Elite, 1 NSA, 2 Merc, 3 Thug, 4 RussianSpy, 5 Policeman, 6 RussianThug, 7 RussianSoldier, 8 RussianSwat, 9 Spetsnaz, 10 AzeriGuard, 11 CoopRussianElite, 12 CoopRussianSplinterCell, 13 CoopRussianPMC, 14 CoopRussianSoldier.

- Only the getters 0x6AD7CF / 0x6AD7EB read it. Last Stand writes it from `wave+0x20` at 0x6C4479.
- Vanilla Russian maps, per black box (tier):

  | Tier | Class | Voice |
  |---|---|---|
  | BB0 | RussianThug | RUTHUG |
  | BB1 | CoopRussianSoldier | RUSOLD |
  | BB2 | CoopRussianPMC | RUTHUG |
  | BB3 | CoopRussianElite | RUSOLD |
  | BB4 | Spetsnaz | RUSOLD |

- DLC maps leave it at 0, so every tier is EliteController with USElite barks.
- The class chooses the controller (AI tuning, weapons, health), so the mod leaves it alone unless `Class=` is set.

## Coop spawner

Vtables:

| Spawner | Vtable |
|---|---|
| Coop | 0x104D834 |
| Faceoff | 0x104DD2C |
| Hunter | 0x104E224 |
| MultiBBHunter | 0x104E71C |
| RussianSpy | 0x104EC14 |
| LastStand | 0x1064574 |

| Slot | Function | Notes |
|---|---|---|
| +0x168 init | 0x6AFEB8 | LastStand: 0x6C498D, which calls 0x6AFEB8 at 0x6C4AAB (`E8 08 B4 FE FF`) |
| +0x4AC spawn | 0x6AFAAE | thiscall(spawnPoint), `ret 4`, returns the pawn. Faceoff 0x6B04D1 and LastStand 0x6C3FD2 wrap it |
| +0x4B0 pick mesh | 0x6ADFF6 | LastStand: 0x6C4569 |
| +0x478 | 0x795B97 | returns `+0x40` m_iOriginalBlackBoxID (tier) |

Fields:
- `+0x3F8` m_iLastSelectedMesh, the round-robin index used by 0x6ADFF6 (0x6AE028).
- `+0x410` m_arrLegoPresets, a `TArray<ULegoPreset*>` {data, num, max}.
- `+0x4BC` SpawnManager.

Init:
- The end of init (0x6B03C1) calls RegisterPresets 0x59F463(&sp+0x410, …). That creates one spawn template per preset.
- Lookup: 0x59F37C (thiscall mgr, FName) → template. The preset FName is at obj+0x20.
- Replacing +0x410 before this call (the init entry hook) is enough for the spawner to use new models.
- 0x6ADFF6 can also use a spawn group's preset list instead of +0x410. The Deniable Ops maps don't use one.

Spawned pawn and controller:
- `pawn+0xA38` = controller (also `pawn+0x3D0`).
- `ctrl+0x388` = pawn, `ctrl+0x5D0` = EPawn.
- SetType has already run when 0x6AFAAE returns. The mod's voice is set afterwards: `ctrl+0x44A`, `ctrl+0x441 = 0`, `pawn+0x6C5`.

### Last Stand waves

- `+0x4D0` waves (0x50 each), `+0x4D4` count, `+0x524` current wave id.
- Each wave: `+0x20` m_eNpcClass, `+0x38` total percentage, `+0x3C` grenade type, `+0x40` mesh TArray.
- Each mesh entry is 0x2C bytes: `+0` FString "Pkg.Obj", `+0x14` FString short name, `+0x28` weight.
- Waves come from `laststandmatchmanager.ini` and are the same 20 on every map: M02 drug dealers, C01 bodyguards, C02 mibthugs, M05 workers, C03 security, M09 mercs, M11 eliHeavy, C03 rusSoldiers, C04 spetnaz, M11 usSoldiers.
- 0x6C4569 picks a weighted mesh entry and returns `mgr->Lookup(preset FName)`.
- The mod replaces that pick: it does the same weighted roll, then maps the entry's set through the map's `LastStand.Swap`. The swap targets are appended to +0x410 at init, so they get templates.

## Presets each map's UMD contains

Lego presets are named `<Set>NN` (for example `C01_BanyaNPCthugs03`, in package `C01_BanyaNPCthugs`). Only these sets load on each map (from each map UMD's import table):

| Map | Sets |
|---|---|
| C01 | C01 bodyguards/thugs/viceCops, C02 mibthugs, C03 mibthugs/rusSoldiers/security, C04 spetnaz, M02 drgdealers, M05 workers, M09 mercs, M11 eliHeavy/usSoldiers |
| C02 | C01 bodyguards/thugs, C02 mibthugs/pilots/securThugs, C03 rusSoldiers/security, C04 spetnaz, M02, M05, M09, M11 ×2 |
| C03 | C01 bodyguards/thugs, C02 mibthugs, C03 mibthugs/rusSoldiers/security/spetnaz/technician, C04 spetnaz, C04 NPSrusSoldiers, M02, M05, M09, M11 ×2 |
| C04 | C01 bodyguards/thugs, C02 mibthugs, C03 rusSoldiers/security, C04 MRtrucker/cargoCrew/scientist/spetnaz/welder/NPSrusSoldiers, M02, M05, M09, M11 ×2 |
| T05 | C01 bodyguards, C02 mibthugs, C03 rusSoldiers/security, C04 cargoCrew/forklift/spetnaz, M02, M03 mercs/workers, M05, M09, M11 ×2 |
| T06 | C01 bodyguards, C02 mibthugs, C03 rusSoldiers/security/spetnaz, C04 spetnaz, M02, M05, M09, M11 ×2 |
| T07 | as T06, plus C04 cargoCrew, minus C03 spetnaz |
| T08 | C01 bodyguards, C02 mibthugs, C03 rusSoldiers/security, C04 spetnaz, M02, M05, M09, M11 ×2 |

Full set names: C01_BanyaNPC*, C02_EmbasNPC*, C03_RedstNPC*, C04_MprovNPC*, C04_MprovNPSrusSoldiers, C04_MprovMRtrucker, M02_MusemNPCdrgdealers, M03_AirFiNPC*, M05_WasMoNPCworkers, M09_AbanRNPCmercs, M11_WhiteNPC*.

A set the map's level doesn't reference is loaded with StaticLoadObject (first tried with StaticFindObject).

## Mod hooks (summary)

| Address | Kind | Purpose |
|---|---|---|
| 0x5127CF | `75` → `EB` | never use the alternate (English) bark class |
| 0x6C3447 | 12-byte rewrite | parse ARABSO / USTHUG barks.xml families on coop levels |
| 0x6C3D12 | 9-byte mid-hook | load the configured bark banks in Deniable Ops |
| 0x6AFEB8 | entry trampoline (5) | per map / mode / tier: replace +0x410 presets, optionally +0x38A class; Last Stand swap presets |
| 0x6AFAAE | entry trampoline (6), post-call | set the spawned NPC's bark class |
| 0x6C4569 | entry trampoline (5) | Last Stand mesh pick with set swaps |
| 0x1063F54+0xD8 | vtable slot (bark Play 0x6C1B11) | solo: skip `[SoloExcludeBarks]` Russian lines |

Open questions: whether a network client takes the host's bark class or recomputes it, and whether StaticLoadObject with flags 0 loads every out-of-level set cleanly. `ConvictionDeniableOpsNPCs.log` (Log=1, LogSpawns=1) shows both.

## Black heads and clothes: per-mode texture masks

Symptom (C01 Hunter): bodyguards and C02 mibthugs rendered with **black heads, torsos and legs**, while hands and shoes were textured, even under direct light.

Cause: every texture in a map's `.ass` has a game-mode mask: the last dword (+0x3C) of its 64-byte resource row, also entry [4] of the 0x14-byte AssetPack texture entries. `l3d::AssetPack::LoadMips` (Lead3DEngine +0x12798) only creates a texture when the test at +0x11C81 passes against the current mode (`l3d::SetCurrentGameMode(AvailabilityFlags)`, +0x11FD2, global +0x529CC). The test is `(mask & cur & 0x7F) != 0 || mask & 1 || cur & 1`. CRC 0xB08608AD is always created. Textures of other modes are present in the file but never created, so they render black.

Per-preset masks on C01 (AND of the `.ass` masks over each preset's textures; parts with mask bit 0 ignored):

| Sets | Mask |
|---|---|
| thugs | 0x6E |
| M09 mercs, C03 security, C04 spetnaz | 0x74 |
| bodyguards (all ten, incl. story-spawner 07/08), viceCops | 0x1A / 0x18 / 0x10 |
| C02 mibthugs | 0x18 |

Every set the Hunter spawners use shares bits 0x64. The black ones have none of them. Shared parts (arms, feet: mask 0x7E) are textured in every mode, which is why hands and shoes looked fine.

Fix: the mod nops the `je` after the test (`74 65` → `90 90` at Lead3DEngine +0x12811, signature from +0x127F1). It is `BuildAllModeTextures=1` (default). Cost per map: all textures vs one mode's is 150 vs 119–134 MB on C01, 150 vs 118–141 MB on C02, and 151–158 vs 119–155 MB on T06/T08. With it on, every preset the level imports should render, so the INI uses whole sets again.

Earlier wrong theories, kept so they aren't retried:
- The `.ass` only holds textures the level uses. It holds all of them for every mode the level is played in, and every bodyguard material's textures are present in the map's UMD or `.ass`.
- Only presets the level's objects reference render. 07/08 are referenced, but only by Story spawners, and have the same mask.

`LoadMissingPresets=1` (StaticLoadObject of sets the level doesn't import) rendered black before the patch too. Its textures may well be in the `.ass` for some mode (mibthugs on C01 pass the check), so it may work with the patch.

Sets each level imports (presets found by StaticFindObject):

| Map | Sets (presets) |
|---|---|
| C01 | C01 thugs 9, bodyguards 7, viceCops 15, C03 security 10, M09 mercs 10, C03 rusSoldiers 10, C04 spetnaz 9 |
| C02 | C01 thugs 9, C02 securThugs 10, C02 mibthugs 10, C03 security 15, M09 10, C03 rusSoldiers 15, C04 spetnaz 9 |
| C03 | C01 thugs 9, C03 security 15, M09 10, C03 rusSoldiers 15, C03 spetnaz 9 |
| C04 | C01 thugs 9, C03 security 10, C04 cargoCrew 5, C04 NPSrusSoldiers 15, M09 10, C03 rusSoldiers 13, C04 spetnaz 9 |
| T05 | M05 workers 9, C04 cargoCrew 5, C04 forklift 1, M03 workers 4, M03 mercs 3, M09 9 |
| T06 | M09 18, C04 spetnaz 1 |
| T07 | C04 cargoCrew 5, C03 rusSoldiers 5, C04 spetnaz 1 |
| T08 | M09 9 |

The DLC maps import almost nothing, so they get little model variety. More would need another map's UMD and `.ass` loaded next to the level's (the PEC outfit packs show the engine can load extra UMDs at runtime). Not attempted.
