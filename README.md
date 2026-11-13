# SCC Mod Manager

ASI mods for **Splinter Cell: Conviction** (PC, `Conviction_game.exe` 1.04), and **SCC Mod Manager**: a
pause-menu-styled manager that edits the mods' settings, turns mods on and off, launches the game,
and downloads and updates mods and tools from GitHub.

## Install

1. Download `SCCModManager.exe` from the [latest release](../../releases/latest) and run it. If the game isn't in
   `C:\Games\Splinter Cell Conviction`, start it with the game's `src\system` folder as its argument,
   or put `[Game]` `SystemDir=<...>\src\system` in `SCCModManager.ini` beside the exe.
2. Press **+** under the mod list and install **ASI LOADER** first, then any mods and tools you want.
   Every download comes from the GitHub releases of the repos in [`catalog.json`](catalog.json), and
   you choose which version.
3. Updates show up on the **+** row. **UPDATE ALL** keeps your settings: INI files are merged, not
   replaced, and mods you've switched off stay off.
4. **MOD MENU**, at the top of the mod list, has every setting that changes while you play, from all
   your switched-on mods, on one page (sliders for numbers with a range). With **LIVE SETTINGS & CO-OP
   SYNC** installed, a change reaches the running game at once. In a co-op match the shared settings
   of server mods are locked so both PCs stay the same, a guest sees the host's values, and settings
   that only work solo are locked. Settings the game only reads at start-up say **NEXT START**.

While this repo is private, the picker needs a GitHub token with read access to it. Copy one, then
press **PASTE TOKEN** in the picker. It's saved to `SCCModManager.ini` and only ever sent to `api.github.com`.

### Third-party packages in the picker

| Package | Repo | Notes |
| --- | --- | --- |
| ASI LOADER | [ThirteenAG/Ultimate-ASI-Loader](https://github.com/ThirteenAG/Ultimate-ASI-Loader) | Installed as `version.dll` (Fusion Fix uses `dinput8.dll`) |
| FUSION FIX | [ThirteenAG/WidescreenFixesPack](https://github.com/ThirteenAG/WidescreenFixesPack/releases/tag/scc) | Widescreen, windowed, skip intros, all cores, DLC, LAN; bundles Xidi |
| DXVK | [doitsujin/dxvk](https://github.com/doitsujin/dxvk) | `x32/d3d9.dll` only |
| LAN FIX | [Maksidrol/scc-lan-fix](https://github.com/Maksidrol/scc-lan-fix) | Replaces `systemdetection.dll` (backed up) and sets Fusion Fix `FixLAN=0` |

Left out because they duplicate the above: scc-lan-restore (Fusion Fix and LAN FIX cover it),
standalone Xidi (bundled with Fusion Fix), and the dinput8 controller fix (conflicts with Fusion Fix's
`dinput8.dll`). Removing a package puts back whatever it replaced.

## Mods

Each mod is one `Conviction<Name>.asi` plus its `.ini` in the game's `src\system\scripts\`. Mods marked
**server** change the co-op simulation: both players need the same build and settings. The footer
fingerprint in the manager compares them.

| Folder | Title | What it does | Server |
| --- | --- | --- | --- |
| `mods/BenchUpgrades` | STASH-ONLY ATTACHMENTS | Guns you pick up in the field have no attachments. Use a weapon stash to put them on. | yes |
| `mods/Bloom` | BLOOM | Glow around bright lights. | |
| `mods/Chatter` | GUARD CONVERSATIONS | Guards have more, less repetitive conversations. | yes |
| `mods/Cheats` | CHEATS | God mode and invisibility keys. | yes |
| `mods/Checkpoints` | CHECKPOINTS | Save, reload and jump between checkpoints. | yes |
| `mods/CorpseHits` | SHOOTABLE BODIES | Bullets hit bodies on the floor. | yes |
| `mods/DarkAmbient` | DARK AMBIENT | Darker shadows; lamps stay as bright. | |
| `mods/DeniableOpsNPCs` | ENEMY VARIETY | New enemy looks and voices in Deniable Ops. | yes |
| `mods/DesyncFix` | CO-OP DESYNC FIX | Stops co-op games falling out of sync. | yes |
| `mods/FastLoad` | FAST LOAD | Levels load a little faster. | |
| `mods/INI` | ENGINE INI OVERRIDES | Changes the game's own INI settings from ConvictionINI_<Name>.ini files. | yes |
| `mods/LoudTakedowns` | LOUD TAKEDOWNS | Once reinforcements are called in, takedowns with an unsilenced pistol can shoot the guard. | yes |
| `mods/Magazines` | REAL MAGAZINES | Reloading drops the old magazine instead of keeping its rounds. | yes |
| `mods/MaxQuality` | MAX QUALITY | Highest detail, no pop-in, more effects. | yes |
| `mods/MoreGuards` | MORE GUARDS | More enemies in Deniable Ops. | yes |
| `mods/NoDebrief` | VOICES & BANNERS | Turn off match voices, banners and stats panels. | yes |
| `mods/NoKill` | NO KILL REQUIRED | Pass areas without killing everyone. | yes |
| `mods/NoMarkExecute` | NO MARK & EXECUTE | Removes Mark & Execute. | yes |
| `mods/NonLethal` | KNOCKOUTS | Knock guards out instead of killing them. | yes |
| `mods/RPC` | DISCORD STATUS | Shows what you're playing on Discord. | |
| `mods/RadioGhost` | DEAD GUARD RADIO FIX | No radio voice from guards you just killed. | yes |
| `mods/Ragdoll` | INSTANT RAGDOLL | Guards go limp the moment they die. Optionally no bullet push. | yes |
| `mods/ShadowGlow` | SHADOW GLOW | Your goggle and suit lights go dark in light and glow when you're hidden. | |
| `mods/Sights` | AIM & FOV | Accuracy, crosshair and field of view. | yes |
| `mods/SmartAI` | SMARTER ENEMIES | Enemies see, search and fight smarter. | yes |
| `mods/Sonar` | SONAR VISION | Sonar goggles show the world, not enemies. | |
| `mods/Stairs` | SMOOTH STAIRS | Characters walk smoothly up and down stairs. | yes |
| `mods/Surround` | 5.1 SURROUND FIX | Makes the main menu remember 5.1 Surround. | |
| `mods/Sync` | CO-OP SETTINGS SYNC | In co-op, the guest uses the host's settings for the mods that must match. | |
| `mods/System` | SYSTEM | Higher game priority, a precise timer, no power throttling and crash dumps. | |
| `mods/Taser` | TASER | A key that switches your gun to taser darts: a dart shorts out the light it hits for a while. | yes |
| `mods/Whistle` | WHISTLE | A key that makes Sam whistle to lure the nearest guard. | yes |
| `mods/Windowed` | WINDOWED | Play in a window; switch with Alt+Enter or F11. | |

## Layout

```
build.bat            build every mod (or: build.bat Sights Taser) -> out\scripts\, out\release\<Stem>.zip
install.bat          copy out\scripts\ into the game (refuses while it runs)
catalog.json         what the manager's download picker offers
common\              msvc.bat (finds Visual Studio), scc.h (helpers shared by the mods)
mods\<Name>\         src\, <Stem>.ini, optional mod.cfg (build options), re\ (reverse-engineering scripts), tests\
manager\             SCC Mod Manager (Rust + GPUI) and check-ini
notes\               reverse-engineering notes: start at notes\README.md
.github\workflows\   tag v* -> build and publish a release
```

## Building

- Mods: Visual Studio 2022 or newer with the x86 C++ toolset, then `build.bat`. The ASIs are built
  for size (`/O1`, LTCG, static vcruntime with the Windows UCRT) and only import system DLLs.
- Manager: Rust stable, `cargo build --release --manifest-path manager\Cargo.toml`. That gives
  `SCCModManager.exe` and `check-ini.exe`; copy `check-ini.exe` to `tools\`, where `build.bat` expects it.
  `SCCModManager.exe --dump <file> [--desc]` writes every settings screen out as text.
- Every mod INI carries `;@` annotation lines that the manager reads. The format is at the top of
  `manager\src\schema.rs`. `build.bat` refuses an INI that lacks them.
- Release: push a tag `vX.Y.Z`. The workflow builds everything and publishes the release the manager reads.

Exe addresses in the sources are absolute (image base 0x400000). LeadD3DRender addresses are RVAs,
because that DLL is relocated.
