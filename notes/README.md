# Splinter Cell: Conviction — Modding Notes

Reverse-engineering notes for the PC version of Splinter Cell: Conviction (retail 1.04), written while building the ASI mods in `mods/`. They cover the exe and renderer internals each mod relies on: addresses, structures, hook sites, and the reasoning behind them. Every claim was checked against the retail binaries, but always check the bytes at an address (or use the AOB signatures given) before patching it.

## Build these notes apply to

| Module | Notes |
|---|---|
| `Conviction_game.exe` | 32-bit, image base **0x400000**, no ASLR. Exe addresses are absolute VAs. Retail 1.04: PE timestamp `0x4BF6EA5E`, SizeOfImage `0x1121000`. |
| `Lead3DEngine.dll` | Preferred base 0x10000000. Exports `?GetOptions@l3d@@YAPAUOptions@1@XZ`. |
| `LeadD3DRender.dll` | Timestamp **0x4C097A39**. **Relocated at runtime** (0x12F90000 was observed), so its addresses are **RVAs** (`LeadD3DRender+0x…`). In the raw disassembly dumps, `0x1003xxxx` = preferred base 0x10000000 + RVA. |
| Loader | Ultimate ASI Loader (`version.dll`) loads `src\system\scripts\*.asi`, including subfolders such as `scripts\UMDMods\`. |

ConvictionMaxQuality uses LeadD3DRender fields +0x117, +0x214, +0x218, +0x21C and `g_ScreenCullScale`.

## Topics

| File | What |
|---|---|
| [exe-addresses.md](exe-addresses.md) | `Conviction_game.exe`: GameInfo, Session, PlayerInfo, game modes, console command handler, video options, signatures |
| [lead3d-renderer.md](lead3d-renderer.md) | `l3d::Options` field table, bloom (`l3d::PostOptions` and pass constants), LOD selection, far fade, the GPU visibility-query cull, `g_ScreenCullScale`, patching LeadD3DRender from several plugins |
| [textures.md](textures.md) | TextureQuality → Options+0x214/+0x218, the load-time mip drop, l3d::TextureStreamer (does nothing on PC), AssetPack texture lists, sampler mip clamps |
| [ambient-lighting.md](ambient-lighting.md) | The 795 embedded shaders, how a world pixel is lit (sLightingEnv ambient, sEnvMap reflections), the SH / cAmbientColor VS path, free PS register c223, auto exposure |
| [emissive-glow.md](emissive-glow.md) | Glowing material types, the per-node emissive multiplier GeomNode +0x154, GeomNode / actor / level layout, the player's light state (+0xA3C bit 0x200) |
| [sonar.md](sonar.md) | Sonar state byte, the sonar overlay pass and its draw lists, PostOptions Sonar group, post composite constants, the water bug |
| [video-options-and-config.md](video-options-and-config.md) | `ConvictionUserPC.ini`, the `vidopt-*` console commands, CullDistance, window mode |
| [lan.md](lan.md) | ConvictionLAN: config server, broadcast, host-address rewrite, crash fixes, stepping aside, two-PC test checklist |
| [umd-ini-modding.md](umd-ini-modding.md) | UMD container format, repacking rules, `update\` loose overrides |
| [reference/umd-modding-workflow.md](reference/umd-modding-workflow.md) | Step-by-step unpack / edit / repack workflow with UMDModTemplate |
| [ini-overrides.md](ini-overrides.md) | GConfig / FConfigCacheIni internals (file map, Find, FConfigFile::Read, vtable slots, parse rules), ConvictionINI |
| [current-ini-edits.md](current-ini-edits.md) | A repacked Conviction.umd vs retail, and what the PC build reads |
| [archive-loading.md](archive-loading.md) | EPCK page codecs, FXCompressHelper / FPackArchiveReader, XMemDecompress and its frame format, decode cost per map |
| [loose-files.md](loose-files.md) | ConvictionLoose: packed-name layout, file manager hooks, linear-stream re-read fix, co-op fingerprint rule for loose files, test checklist |
| [file-formats.md](file-formats.md) | Package, mesh, skeleton, texture, `.ass` and `.gfx` format notes |
| [maps-modes-characters.md](maps-modes-characters.md) | Map file names → display names, game modes, characters |
| [audio-settings.md](audio-settings.md) | Audio Settings menu → engine (SetAudioSetting, Parse accepting NaN), Dare speaker mode, the main-menu 5.1 bug |
| [sights-accuracy-fov.md](sights-accuracy-fov.md) | Player spread pipeline (GetCurrentDispersion, recovery, `m_bDisableSpread`), fire and HUD call sites, ConvictionCamera.ini FOV / reticle keys |
| [magazines.md](magazines.md) | Weapon ammo fields, Capacity / ReloadAmount / CanReload and their vtable slots, the shotgun override |
| [bench-upgrades.md](bench-upgrades.md) | Weapon upgrade arrays, ApplyProfileUpgrades / GiveTo, inventory serialize, the weapon stash state |
| [tazer.md](tazer.md) | The cut taser (AGI_Gun_Tazer), the gun single-shot slot, aim traces, the light EMP receive path |
| [loud-takedowns.md](loud-takedowns.md) | The takedown BulletCount anim variable (0xA4), IsSilenced 0x53ED04, why unsilenced guns never get shooting takedowns |
| [non-lethal.md](non-lethal.md) | Knockout takedowns: IsNonLethalTarget (+0x730) and its callers, MoveMgrNamed.bin groups, melee input, OnKilled / bDieUnconscious |
| [mark-execute.md](mark-execute.md) | `UEPLMarkManager`: marks, execution tokens, vtable slots, retribution mode, the story sequences that need M&E |
| [cheats.md](cheats.md) | Native godmode / invisible flags, ammo / execute / gadget / P.E.C. cheats, gun-up override, weapon-raise inputs, Cheat Engine tables, unlock addresses |
| [corpse-ragdoll-collision.md](corpse-ragdoll-collision.md) | Bullet traces as Havok ray casts, the `hkEGroupFilter` layer table, weapon hit / impact gates, corpse ragdoll removal |
| [ragdoll-death.md](ragdoll-death.md) | Ragdoll modes 0-5, how a death clip hands over to the ragdoll, the damage reaction nerve, the hit impulse record |
| [stairs-height.md](stairs-height.md) | CSCAnimModel fields, update 0x83BE5C, the height spring 0x454FFD, why the mesh trails on stairs |
| [smart-ai.md](smart-ai.md) | Guard AI INI keys, the diversion (reaction) table, AEAIManager tick, perception fields, AI event ids, PostEvent, the squad coordinator |
| [radio-barks.md](radio-barks.md) | UEAIBarkManager radio relay, the ghost-radio bug, StopSound / IsPlaying, AI event delivery |
| [deniable-ops-npcs.md](deniable-ops-npcs.md) | Why solo Deniable Ops is English, bark bank loading, NPC / bark class enums, coop spawners, lego presets, Last Stand waves |
| [conversations.md](conversations.md) | LevelInfo.m_Conversations, conversation points, picker / shuffle, appRand and the co-op RNG, unused conversations per map |
| [splitscreen.md](splitscreen.md) | Split-screen session, second UInput, pad tables and gate, absolute viewport layout, split FOV |
| [whistle.md](whistle.md) | Sticky camera whistle (0x54C012), its sound and AI event, pawn PlaySound |
| [hunter-infiltration.md](hunter-infiltration.md) | Deniable Ops areas, gate locks, Hunter / PureStealth match managers, the match-start voice and banner, voice barks |
| [more-guards.md](more-guards.md) | Coop spawner count fields, the spawn-count formula, spawn point and group limits |
| [checkpoints.md](checkpoints.md) | UGameEngine checkpoint fields, SaveCheckpoint and its callers, the load path, SyncSim sync events |
| [coop-netcode.md](coop-netcode.md) | Quazal SyncSim lockstep, `[NetZ]` keys, co-op frame delta, cross-CPU desync causes, community LAN fixes |
| [coop-settings-sync.md](coop-settings-sync.md) | IsHost, session / SyncSim state, sending mod settings from host to guest |
| [frame-interpolation.md](frame-interpolation.md) | The SyncSim step-wait loop, the client draw path (Client Tick → Repaint → Draw → 0x789A6D), the view context, extra frames and camera smoothing between co-op steps |

Supporting material:

- [`raw/`](raw/): small disassembly excerpts (exe console handler, renderer vis-query setup) and the ConvictionMaxTextures research log ([textures.md](textures.md)).
- [`scripts/`](scripts/): the RE helpers behind the notes (see [Tools](#tools)).

## Mods → notes

Mod sources are in `mods/<Mod>/`; each builds `Conviction<Mod>.asi` unless its `mod.cfg` sets another `name`. The root `build.bat [Mod...]` builds every mod (or the ones named) into `out\scripts\` and `out\release\<Mod>.zip`, running `tools\check-ini.exe` on each INI first (INI keys carry `;@` annotations that the mod manager in `manager/` reads).

| Mod | What it does | Notes | Example of |
|---|---|---|---|
| BenchUpgrades | Field pickups have no attachments; a weapon stash adds them | [bench-upgrades.md](bench-upgrades.md) | |
| Bloom | Bloom intensity / threshold / blur weights per level, live-reloaded | [lead3d-renderer.md](lead3d-renderer.md#bloom-l3dpostoptions--bloom-pass) | |
| Chatter | Shuffled and extra guard conversations | [conversations.md](conversations.md) | Reading LevelInfo arrays, FName → string, deterministic hooks for co-op |
| Cheats | God mode (F10), invisibility (F12), unlimited ammo, no reload, execute ready, unlimited gadgets, undetectable, free upgrades, portable EMP key (F4), add P.E.C. points | [cheats.md](cheats.md) | Chained engine-tick hook; native flags + 3 atomic code patches; RTTI state-change logger |
| Checkpoints | Checkpoint anywhere, respawn back / forward through the level's checkpoints | [checkpoints.md](checkpoints.md) | Wrapping E8 call sites; a custom SyncSim sync event |
| CorpseHits | Settled corpses are shootable | [corpse-ragdoll-collision.md](corpse-ragdoll-collision.md) | AOB scan that redirects an instruction's memory operand |
| DarkAmbient | Darker baked ambient / reflections, lights untouched | [ambient-lighting.md](ambient-lighting.md) | Patching every pixel shader at creation |
| DeniableOpsNPCs | Native enemy voices in solo, per-map presets and Last Stand waves | [deniable-ops-npcs.md](deniable-ops-npcs.md) | Entry trampolines with post-call hooks; finding / loading UObjects by name |
| DesyncFix | Removes CPU-dependent float paths for cross-PC co-op | [coop-netcode.md](coop-netcode.md) | Generated trampoline tables for hundreds of sites; IAT hooks; self-test (`tests/`) |
| FastLoad | Faster LZX page decoder, byte-identical output | [archive-loading.md](archive-loading.md) | |
| INI (`ConvictionINI`) | Overrides keys of any packed INI, no repacking | [ini-overrides.md](ini-overrides.md) | One entry hook shared by several plugins |
| Loose | Files in `scripts\Loose` replace packed files; linear reads behind the stream are re-read | [loose-files.md](loose-files.md) | Vtable-slot hooks on the file manager chain; a self-test against a model of the game's code (`tests/`) |
| LevelFix | Per-map fixes for Deniable Ops level bugs: silence story ambience, move stray spawner templates | [level-fixes.md](level-fixes.md) | Post-hook on a vtable slot; actors by name; UProperty offsets read at run time |
| LoudTakedowns | Unsilenced pistol takedowns can shoot once reinforcements are called | [loud-takedowns.md](loud-takedowns.md) | Naked stub passing a callee-saved register to a fastcall hook |
| LAN | LAN co-op without Ubisoft: config server, every-adapter search, host address fix, crash fixes | [lan.md](lan.md) | Call-site hooks that call through the IAT; per-thread state bracketed by a wrapped call |
| Magazines | Whole-magazine reloads (Discard / Keep) | [magazines.md](magazines.md) | |
| MaxQuality | Forces LOD 0, no culls, full-res textures; effect pools and corpse limits | [lead3d-renderer.md](lead3d-renderer.md), [textures.md](textures.md), [current-ini-edits.md](current-ini-edits.md) | Pinning `l3d::Options`; patching a renderer global |
| MoreGuards | Higher Deniable Ops spawner counts | [more-guards.md](more-guards.md) | Wrapping one vtable slot in several classes |
| NoDebrief | Silences the match-start voice / banner, filters voice barks | [hunter-infiltration.md](hunter-infiltration.md) | Wrapping a by-value-FString thiscall slot |
| NoKill | Hunter / Infiltration areas open without kills when undetected | [hunter-infiltration.md](hunter-infiltration.md) | Replacing vtable slots of a native class, with byte checks |
| NoMarkExecute | Disables Mark & Execute outside the sequences that need it | [mark-execute.md](mark-execute.md) | Vtable plus entry gates enforced by a watchdog |
| NonLethal | Knockout takedown key, knockout noise, separate knockout clips | [non-lethal.md](non-lethal.md) | Vtable hook that sets a pawn flag; a hold / toggle key thread |
| RadioGhost | Stops a dead guard's radio line on the receiver too | [radio-barks.md](radio-barks.md) | Redirecting a call site; sending an AI event |
| Ragdoll | Instant ragdoll, no hit impulse, `[Physics]` fall feel | [ragdoll-death.md](ragdoll-death.md) | Chaining vtable slots another plugin may hold |
| RPC | Discord Rich Presence | [exe-addresses.md](exe-addresses.md) | AOB-resolving GameInfo / Session / PlayerInfo; CreateFile hook for map detection |
| ShadowGlow | The player's glowing parts go dark in light, glow in shadow | [emissive-glow.md](emissive-glow.md) | |
| Sights | One accuracy value, reticle, FOV | [sights-accuracy-fov.md](sights-accuracy-fov.md) | Entry hook plus a redirected call on the same function |
| SmartAI | Tuned senses, squad radio, native squad tactics | [smart-ai.md](smart-ai.md) | Generated INI targets; deterministic AI events from a tick hook |
| Smooth | Extra frames with a smoothed camera between co-op sim steps | [frame-interpolation.md](frame-interpolation.md) | Redirecting E8 calls in the lockstep wait loop; render-only changes restored around a call |
| Splitscreen | Local two-player split screen in one game (offline) | [splitscreen.md](splitscreen.md) | Mid-hook on a menu builder adding a list entry; IAT remap of XInput users |
| Sonar | Sonar highlight lists, night-vision levels, water / pulse | [sonar.md](sonar.md) | Naked stub handing a register to a device-method wrapper |
| Stairs | The character mesh follows the collision cylinder on stairs | [stairs-height.md](stairs-height.md) | One E8 call to a thiscall replacement returning a float in st0 |
| Surround | Main-menu Audio Settings keeps 5.1 | [audio-settings.md](audio-settings.md) | |
| Sync (`Conviction.Sync`) | Host's mod settings are used by the guest in co-op | [coop-settings-sync.md](coop-settings-sync.md) | |
| System (`mods/System/`) | Process priority, power throttling off, timer resolution, crash dumps, CPU cores, precise Sleep | [lan.md](lan.md) (`[CPU]`) | IAT hooks by import name |
| Taser | Taser mode: semi-auto darts that knock out lights | [tazer.md](tazer.md) | |
| Whistle | Whistle key that lures the nearest guard | [whistle.md](whistle.md) | |
| Widescreen | Hor+ HUD box and spread, PiP, cutscene bars and FOV, video aspect for 16:10 / 21:9 / 32:9 / 4:3 | [widescreen.md](widescreen.md) | GFx variables from a viewport hook; render-thread D3D clear inside the Flash pass |
| Windowed | Alt+Enter / F11 window toggle (DXVK-friendly) | [video-options-and-config.md](video-options-and-config.md#window-mode-convictionwindowed) | |

ConvictionMaxTextures was a research plugin, never shipped; see [textures.md](textures.md).

## Tools

Ghidra 12.2 headless decompiles: set `GHIDRA_HOME` (the Ghidra install) and `GHIDRA_PROJECTS` (a folder holding two projects: `quick` = `Conviction_game.exe` imported without analysis, `full` = auto-analysed, also holding Lead3DEngine.dll and LeadD3DRender.dll; run Decomp.java with `-process <dll>`). Then `scripts/nokill-re/dec.ps1 <va>...` writes the decompiles. Scripts that read the retail INIs or move graph need `VANILLA_UMD_SRC` = a folder with `bak\Conviction.umd` unpacked (see [umd-ini-modding.md](umd-ini-modding.md)). The Python helpers use `pefile` and `capstone`; `py.sh` runs `$PYTHON` (default `python`).

| Folder | What |
|---|---|
| `scripts/nokill-re/` | `pe.py` (RTTI vtable finder, function-start index, disassembly), `vtmap.py` (every RTTI vtable → class and slot owners), `checksigs.py` / `sigcheck.py` (check a mod's signature / patch tables against the exe), `dec.ps1` + `Decomp.java`, `seqdump.py` (sequence XML), `mvvc.py` (MoveMgrNamed.bin enums) |
| `scripts/checkpoint-re/`, `stairs-re/`, `ragdoll-re/`, `smartai-re/`, `sync-re/` | Per-topic copies of `pe.py` / `dec.ps1` plus `t_*.py` one-purpose scans (strings, fields, immediates, callers, vtable slots, byte dumps). `stairs-re/sim.py` simulates the stairs ramp offline; `smartai-re/evnames.txt` lists AI event ids, `divparse.py` parses the retail reaction table |
| `scripts/renderer-re/` | `xref.py`, `disx.py`, `imp.py` / `exp.py`, `rawref.py` / `scan*.py`, `ctab.py` + `vsdis.py` (shader constant tables and disassembly via d3dcompiler_47), `umddiff*.py` / `inidiff.py` |
| `scripts/maxquality-re/` | `fieldscan.py` (instructions using `[reg+disp]`), `xref.py` |
| `scripts/ambient-re/`, `sonar-re/`, `heat-re/` | Embedded shader dumps and CTAB scans (`ctaball.py`, `ctab2.py`), shader constant call sites (`psc.py`), `hdis.py` (LeadD3DRender range disassembly) |
| `scripts/emissive-re/` | Property-table decoding, RTTI, a read-only live-memory helper (`mem.py`) and node / player dumps |
| `scripts/inflate-re/` | zlib stream bench, function-start / caller lookup |
| `scripts/movegraph-re/` | Move graph (MoveMgr.bin) tools behind NonLethal's `segregate_table.h` |
| `scripts/barks-re/` | Whisper batch transcription, two-intruder classifier and the `[SoloExcludeBarks]` list builder |
| `scripts/conversations-re/`, `whistle-re/`, `tazer-re/`, `surround-re/` | Displacement / string-ref scans, broadcast-call finder, RTTI diff and signature check, AVM1 disassembler |
| `scripts/rpc-re/` | `epck.py` (EPCK `.ass`), `gfx_bitmaps.py`, loading-video frame grabs, `xref.py` |

## External references

| Project | Use |
|---|---|
| [ThirteenAG/WidescreenFixesPack](https://github.com/ThirteenAG/WidescreenFixesPack/releases/tag/scc) | Fusion Fix compatibility and installation |
| [wcolding/UMDModTemplate](https://github.com/wcolding/UMDModTemplate) | Unpacks, edits and repacks `Conviction.umd`: [umd-ini-modding.md](umd-ini-modding.md) |
| [ThirteenAG/Ultimate-ASI-Loader](https://github.com/ThirteenAG/Ultimate-ASI-Loader) | `version.dll` that loads the `.asi` plugins |
| [doitsujin/dxvk](https://github.com/doitsujin/dxvk) | D3D9 → Vulkan; its FPU setup matters for co-op determinism ([coop-netcode.md](coop-netcode.md)) |
| [samuelgr/Xidi](https://github.com/samuelgr/Xidi) | DirectInput wrapper for XInput controllers, used by FusionFix for controller support |
| [Maksidrol/scc-lan-fix](https://github.com/Maksidrol/scc-lan-fix) | Community LAN fix ([coop-netcode.md](coop-netcode.md)) |
| [Ododo/scc-lan-restore](https://github.com/Ododo/scc-lan-restore) | Community LAN restore ([coop-netcode.md](coop-netcode.md)) |
| [NationalSecurityAgency/ghidra](https://github.com/NationalSecurityAgency/ghidra) | Decompiler used for the notes ([Tools](#tools)) |
