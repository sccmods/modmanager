# Guard conversations (ambient chatter)

Why Deniable Ops guards keep saying the same thing ("Popov was a rat, and rats have no friends"), how conversation points pick what to say, which recorded conversations are never used, and the ConvictionChatter plugin. Exe addresses are absolute VAs of `Conviction_game.exe` 1.04. All of it is from static analysis and the map packages.

## Where conversations come from

- **LevelInfo.m_Conversations**: `TArray<sConversation>` at LevelInfo **+0x1310 / +0x1314**, 0x20 bytes per entry:

  | Off | Field |
  |---|---|
  | +0x00 | FName m_Name |
  | +0x04 / +0x08 / +0x0C | TArray m_aQuotes (0x10 per quote, `USound*` at +0) |
  | +0x14 | m_iNumFemale |
  | +0x18 | m_fLastUsedTimeStamp (float, LevelInfo time it last started; 0 = never; shared by every point) |
  | +0x1C | m_iNumMale |

- **Conversation points** play them: EAIConversationPoint (vtable 0x104F10C), EAIPatrolConversationPoint (0x104F5FC) and AEMovingPoint (0x104FAF4). Point fields:

  | Off | Field |
  |---|---|
  | +0x130 | LevelInfo* |
  | +0x4D4 / +0x4D8 | TArray<FName> m_SpecificConversations |
  | +0x4E8 / +0x4EC | min / max delay between conversations |
  | +0x4F0 | byte m_eForcedConvOrder: 0 ecoSequential (class default), 1 ecoRandom |
  | +0x4F1 | byte m_eAutoConvDisableType: 2 = clear the enable bit (+0x4F4 bit 1) after one pass through the list |
  | +0x524 / +0x538 | free male / female slots |
  | +0x54C | round-robin index (starts at 0) |

## Code

| VA | What |
|---|---|
| 0x6B2A48 | Point init, vtable +0x4DC (AEMovingPoint's +0x4DC = 0x6B437F calls it at 0x6B438A). Rolls the delay, sets up slots, and at 0x6B2ADF shuffles the list (0x6B144C) if +0x4F0 == 1. The first 5 bytes `55 8B EC 51 56` are a clean hook boundary |
| 0x6B2C28 | Picker (only call: 0x6B2E3E in 0x6B2D9A). Builds candidates from the list in list order: name found in the level table (first match), males ≤ +0x524, females ≤ +0x538, quotes > 0. Takes candidate[+0x54C] (index reset to 0 when ≥ count) and increments it. On wrap: shuffle if +0x4F0 == 1, clear the enable bit if +0x4F1 == 2. Writes conversation+0x18 = LevelInfo+0x688 (unless LevelInfo+0x72C bit 0x8000 is set) and copies the conversation (0x6B2AF3). An empty list goes to 0x6B1075 (CEAIQueryConversation, generic) and broadcasts through 0x593B45 |
| 0x6B144C | Shuffle of +0x4D4 (Fisher–Yates with appRand 0x446820) |
| 0x6B1FB9 | AddConversationUnique(FName*), thiscall, ret 4; vtable +0x4D4 of all three classes |
| 0x6B2750 / 0x6B310E | Validation (debug messages only: "Assigned conversations have different participant needs", "Use only conversations that require males") |
| 0x6B10D8 | Plays the next quote |
| 0x45BBCC | `const char* __thiscall(nameTable = [0x14180B0], int index)`: FName string (pages it in); 0x458B71 appends `_N` for the number |

**RNG**: appRand calls `[0x13C766C]`. When that pointer is null it uses CRT `rand` (0xDBCA61; `srand(time())` at 0x44869F). In a network session 0x4467D3 installs the synced RNG 0x7C09A2 (set from 0x7C372F, cleared at 0x7C409F). So the vanilla shuffle is random per launch in solo and the same on both co-op peers.

## Why it repeats

Every conversation point on the four Russian maps (C01–C04) is ecoSequential. Its index starts at 0 and the list is never shuffled, so each point always opens with the first entry. Many Deniable Ops points also share the same first entry:

| Map | First conversation on most Deniable Ops points |
|---|---|
| C01 MafiaClub | CoffeeTalk_B ("Popov was a rat and rats have no friends", SE054_EVEN02), on about 16 of 18 points; some points have only that one entry |
| C02 Embassy | CabalTalk_B; 15 of 20 points have empty lists (generic fallback) |
| C03 Bunker | StageOneSecuritySweep |
| C04 ResearchBase | CommHubConvos / CommHubConvos_D |

The DLC maps (T05–T08) are already ecoRandom, but each point has only 4–5 "Backup Dialogs N".

## Unused conversations

A survey of every level's m_Conversations (parsed from the map packages) against every point usable in Hunter / Infiltration / Last Stand / Face-Off, with the audio checked against the map banks and the lines transcribed with Whisper. It counts two-man, no-woman, ambient-tagged (`_EVEN` / `_GEN_CONVO`) conversations whose audio exists in the map's banks and which no Deniable Ops point ever plays: **163 conversations, about 500 lines** (the transcripts are game dialogue and are not included).

| Map | Unused | Examples |
|---|---|---|
| C01 | 38 | ThugLife B/C/E/G/U, ThugRecreation D/G/I/J/K/L/M, GuardTalk C/D/E/F/H, TrashTalk B–H, ThugTalk B–F/H, ChandlierVictim |
| C02 | 25 | UniformedGuardConvos B/G/H, SawSomething B–H, CabalTalk D/E/G, LaserMineReminder B–F |
| C03 | 46 | StageOneSecuritySweep B–N, Stage2Security, TurretControl (the "I got a part in a game, I play an American" sketch), SettingUpAmbush, SpetsnazSetup… |
| C04 | 42 | GarageGuardConvos B–N, CommHubConvos B/E/H/L, Techtalk, EmpTechTalk D/G, BlastDoors_Generics… |
| T05–T08 | 12 | 2GuardsAtExit, 2MercsTalking, 2MercsBragOthers, 2MercsArguing; most are Fisher callouts |

Missing audio (no event or no bank entry): C01 SmallTalk (SmallTalk_B–G are referenced but not defined), C03 CueLockedDoors / SoldierSecuresJDAM / LevelThreeAlertPA, C04 ControlsInteraction / Timelapse / RussianAgentSetup / AmericanAgentSetup / SpyInterrogateSpy, T05 Transition_Loading, T06 BACallOutLights, T07 MercsTalkRobertson, and every map's Briefing.

`_B` / `_C` variants are separate exchanges, so shuffling them is safe. The ones tied to a story beat, Fisher, the alarm stages, self-destruct or the lockdown are in ConvictionChatter's default Exclude list.

Speaker codes in sound names (`Play_VO_C01_BANYA_SE054_EVEN02_01MAF1_RGE` → `MAF1`): MAF (Banya thugs), EMB (embassy guards), CAG (Cabal security), CSG (bunker security), RSO (Russian soldiers), SPZ (Spetsnaz), KTUG (docks), BAE / BAR (Black Arrow). A point's own list can already mix codes (C03 lists hold both CSG and RSO).

## ConvictionChatter

Source: `mods/Chatter/`.

1. **Point init**: entry trampoline at 0x6B2A48; runs before vanilla, only in the INI's `Modes` (default Deniable Ops; mode = `[[LI+0x7FC]+0x3FC]`).
   - AddConversations: walks the level table and adds every conversation through 0x6B1FB9 that meets all of these:
     - its first quote's sound name contains an AmbientTag
     - no female parts
     - the same number of men as the point's own list
     - its speaker families are a subset of the point's own
     - it isn't Excluded
   - FillEmptyPoints: the same for empty points, using 2 men and the families of the points that have already initialised.
   - Shuffle: sets +0x4F0 = 1 so vanilla shuffles now and on each wrap.
2. **Picker**: the call at 0x6B2E3E is redirected to a wrapper.
   - AvoidRecentSeconds: rebuilds vanilla's candidate list. If candidate[+0x54C] started anywhere on the level within N seconds (conversation+0x18), it swaps that name in the point's list with a later candidate that didn't (else an earlier one, else the one played longest ago).
   - Points the plugin filled: if no candidate fits the free slots, it hides the list (count 0) for that call, so vanilla's generic fallback runs as before.
3. Leaves m_eAutoConvDisableType alone, so a point still goes quiet after one pass. That pass is now 29–74 conversations long instead of 1–7.

Offline simulation on the survey data: 118 conversations new to Deniable Ops. C01 points grow from 1–29 to 74 entries, C02 to 32, C03 to about 29, C04 to 58, T06 5→7, T08 5→8. T05 and T07 have nothing eligible left after the exclusions.

**Co-op**: only game state and the game's RNG are used, so both peers stay in step **if both run the plugin with the same INI**. One peer without it draws a different number of random numbers at init and desyncs.

`ConvictionChatter.log` with `Log=1 LogLists=1` shows each point's list.
