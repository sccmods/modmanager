# Checkpoints: save, load, co-op sync events

Findings behind ConvictionCheckpoints (`mods/Checkpoints/`). Exe addresses are absolute VAs (base 0x400000). RE scripts: `scripts/checkpoint-re/` (decompile with its `dec.ps1`).

## UGameEngine checkpoint fields (vtable 0x10B7FEC)

| Field | Meaning |
|---|---|
| +0x19C | current ULevel (`[[level+0x28]+0]` = LevelInfo, `+0x7FC` GameInfo; GameInfo +0x3C0/+0x3C4 = controller TArray, controller +0x388 = pawn) |
| +0x1FC | engine flags. 0x40000 = load the initial checkpoint on the next Tick, 0x80000 = load the last checkpoint, 0x100000 = +0x2A0 came from the profile (Continue) and waits for the map load, 0x20000 = gear debug |
| +0x268 | object whose vfunc +0xCC shows the "checkpoint" icon after a save |
| +0x298 | baseline FCheckpointMemWriter, taken at map load (0x79B81F, called from LoadMap 0x7A1A6A) |
| +0x29C | initial checkpoint: a copy of the first save of the level (normally the level-start save) |
| +0x2A0 | last checkpoint: what a death / "restart checkpoint" loads |
| +0x2A4 | SaveID of the loaded / reached checkpoint (-1 after map load) |

`FCheckpointMemWriter` (vtable 0x10B77D4, 0x4C bytes): FArchive base, TArray<BYTE> at +0x3C (data) / +0x40 (count) / +0x44 (max). Ctor 0x79897C (reserves 0x40000), copy ctor 0x7989E1 (`__thiscall(mem, const writer&)`, ret 4; reads only src +0x3C/+0x40, so a fake 0x4C-byte source works), scalar deleting dtor = `vtbl[0](1)`. Allocate with `operator new` 0x40C477 (cdecl).

Checkpoints are deltas: load (vfunc +0x24C, 0x7A2016, `(data, size)`) first loads the baseline +0x298, then the delta, unless flag 0x100000 is set.

## Functions

| VA | What |
|---|---|
| 0x79B87C | `SaveCheckpoint(saveId, SpawnInfo*, 0)` thiscall, ret 0xC. Gate 0x7957D2; serialise (0x799FD1) into a temp writer; +0x29C = copy if 0; unless 0x100000: +0x2A0 = copy, vfunc +0x208 (profile write, 0x797234, with +0x2A4); +0x268 vfunc +0xCC (icon) |
| 0x7957D2 | CanCheckpoint: `[0x13A217C] == 0 && [0x13A234C] == 0 && !IsMenuMap` (vfunc +0x140 0x79B387 = map name is "menu"). True in **every** game mode |
| 0x79EFAB | level start (called from Tick 0x79F2FB): if +0x29C == 0, SaveCheckpoint(0, spawn of GameInfo controllers [0] and [1]) |
| 0x79C2DC | UGameEngine::Exec: `LOADLASTCHECKPOINT` (+0x1FC \|= 0x80000), `LOADINITIALCHECKPOINT` (\|= 0x40000), `SAVECHECKPOINT` (SaveCheckpoint(0, local pawn spawn)) |
| 0x79F0D9 | Tick (vtbl +0x5C). 0x79F7DD tests 0x40000 (+0x2A0 = copy of +0x29C, load), 0x79F879 tests 0x80000 (load +0x2A0; in a session first vfunc +0x1BC(0)) |
| 0x7974DD | RequestLoadLastCheckpoint (vtbl +0x258). Session (`[0x142DFC4]`): sync event 0x0D with the local player index, or 5 `?restartbb` if checkpoints are off. Offline: if `[0x14296A4]` set +0x1FC \|= 0x80000 |
| 0x7975A2 | RequestLoadInitialCheckpoint (vtbl +0x254): same, event 0x0C or 5 `?restart` |
| 0x79A270 | Continue from profile: +0x2A0 = writer with the saved data, +0x1FC \|= 0x100000. LoadMap (0x7A1D22) loads it after the baseline, sets +0x29C = copy if 0, clears 0x100000 |
| 0x795759 | ClearCheckpoints (from 0x79CF62): frees +0x298/+0x29C/+0x2A0, +0x2A4 = -1 |
| 0x5639A5 | co-op/solo death path (controller +0x38C bit 8): sets 0x80000 directly |
| 0x55E00E | hard checkpoint actor: SaveCheckpoint(`[this+0x3D4]` SaveID, spawn) at 0x55E1B5 (errors "HardCheckpoint SaveID not set" / "SpawnTarget(s) not set") |
| 0x560C63 | another scripted SaveCheckpoint (`[this+0x488]` as SaveID) |
| 0x796F8A | GetLocalPlayerController (vtbl +0x128): cached in level +0x254, else the first GameInfo controller without flag 0x10000000 at +0x64 |

SpawnInfo (0x30 bytes): player 1 location (3 floats, pawn +0x94), rotation (3 ints, pawn +0xA0), player 2 the same (zero from 0x1408050 / 0x140805C when absent).

## Sync events (SyncSim lockstep)

- Send: `controller->0x7D16A8(id, SyncBuf*)` (thiscall, ret 8; needs `[0x142DFC4]`) → controller +0x430 (UViewport) vfunc +0x64 0x849A93 → 0x7CB65D pushes (id byte, buffer) into the local station's SyncEventDataset.
- SyncBuf: `BYTE data[0x400]; int size (+0x400); int readPos (+0x404)`; vanilla init 0x84C185, copy 0x84C1F6 (copies size, readPos, data).
- Run: 0x7CACA1 pops each event and calls the dispatcher **0x7CA734** `(id, SyncBuf*)` (thiscall, ret 8; single call site 0x7CAD7D) on every machine at the same step, the sender included. Ids 1–0x13 are handled (`dec eax; cmp eax, 0x12; ja default`); any other id is ignored, so a mod can use its own id and unmodded peers skip it.
- Known ids: 1 (2 bytes → +0x28 vfunc +0x74), 2, 3 (string), 4, 5 (travel URL string → engine vfunc +0x90), 6, 7, 8 (sound?), 9 / 10 (local pawn vfunc +0x524 / +0x528), 0xB, 0xC / 0xD (load initial / last: dword player index → in-game menu manager `[0x85ADE9()+0xE0]` vfunc +0x4C(isLast, index)), 0xE, 0xF, 0x10–0x12 (fades), 0x13.

## ConvictionCheckpoints

Keys (defaults): F5 save, PageDown back, PageUp forward, Insert reload current. Back / forward work in game (Hunter).

- Wraps the four SaveCheckpoint call sites; after each successful save (flag 0x100000 clear) copies +0x2A0's bytes into its own list (kind from the return address). The first game save right after a respawn with the same SaveID replaces the current entry instead of appending (in case the trigger fires again).
- Respawn: `operator new` + copy ctor from a fake source holding the entry → +0x2A0 (old one deleted), then vfunc +0x258 offline. In a session it sends sync event **0x43** (`"CKPT"`, action, index, sender's count); the dispatcher wrapper on 0x7CAD7D runs the save / respawn on both machines (respawn sets 0x80000 like 0x5639A5).
- Manual save: SaveCheckpoint(max(+0x2A4, 0), spawn built like 0x79EFAB).
- List cleared at the baseline (0x7A1A6A) and ClearCheckpoints (0x79CF62). When the baseline sees 0x100000 (Continue), the first tick adds +0x2A0 as entry 1 ("loaded save").
- Keys polled on the game thread from the Tick wrapper (vtable slot; chains to another plugin's tick if one is already there).

Signatures are checked against the exe with `scripts/checkpoint-re/checksigs.py`. The log `scripts\.log\ConvictionCheckpoints.log` shows "Engine tick running", "Checkpoint 1/1 saved (level start …)", then each key line. Open questions: does a respawn while the mission-failed screen is up leave the menu open; does loading while paused keep the pause menu; do Deniable Ops modes (Hunter waves, Last Stand) restore their match manager state from a checkpoint; is the co-op event really run on the sender too (it must be, since vanilla 0x0D works that way).

## Unvisited-checkpoint cheat

`[Cheats] Unvisited` (default 0) / `[Keys] ToggleUnvisited` (default Home). When on, Forward at the end of the list jumps ahead instead of beeping (co-op: sync event 0x43 action 3, runs on both machines).

- **Co-op maps (gates):** match manager `[0x141E8FC]` (vtable one of the six AEMatchManager classes), gate list `mm+0x3AC` / count `+0x3B0`. Current black box `0x550A93()`. Pick the `AECoopGateBBLVolume` (0xFF65D4) whose side `+0x3A8`/`+0x3AC` hold id (`hold+0x488`) is the current BB and the other side's id is the smallest higher one. Set `gate+0x3B0` = that target hold and call the gate's switch **0x55E00E** (thiscall, no args, `ret`): match manager vf508 OnGateSwitched (area transition, ConvictionNoKill removes leftover guards), flips the gate (0x55DF54), gate events, and if `gate+0x3D4` SaveID != -1 and unused, SaveCheckpoint at spawn targets `+0x3D8`/`+0x3DC` (null = gate). If no checkpoint came out, the mod saves one at the targets (null → target hold volume). Then respawn.
- **Other levels:** nearest (to GameInfo controller 0's pawn) `AESaveTriggerVolume` (0xFF99BC; touch handler slot +0x498 = 0x560B1C) with SaveID `+0x488` != -1 not in the level's used-id TArray `ULevel+0x418` (contains 0x4C9EE6, add 0x87D941, both thiscall(list, int*) ret 4). Mark it used, save at `+0x48C`/`+0x490` (null = volume), respawn.
- Kinds: the 0x55E1B5 call site is the coop gate (renamed "area gate checkpoint"); 0x560C63 is the save trigger ("script checkpoint").
- Open questions: whether 0x55E00E is safe with no player in the hold volume, whether the checkpoint restores the new BB, and the save-trigger ordering (nearest-first) in story levels.
