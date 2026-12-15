![SCC Mod Manager](.github/assets/banner.png)

# SCC Mod Manager

Everything you need to play **Splinter Cell: Conviction** on a modern PC, in one small app.
Download it, point it at the game, pick what you want. Done.

- Fixes for modern PCs, widescreen, windowed mode, controllers
- 49 mods: knockouts, smarter enemies, better visuals, cheats, checkpoints and more
- Change settings while you play, with no restart for most of them
- Play co-op with a friend over the internet (experimental)
- Your saves are backed up automatically
- Updates itself, and finds more mods from anyone who publishes `scc-*` repos on GitHub

![One-click mods, live settings, saves backed up, automatic updates](.github/assets/features.png)

Questions, bug reports, finding co-op partners: join the [SCC Mods Discord](https://sccmods.cc/discord)
(also the Discord icon at the top of the manager).

For troubleshooting, press **COPY LOGS** at the bottom of the manager and paste the report into
your support conversation (on Discord: the #logs channel). It includes the game build, mod states,
co-op state, recent logs and crash reports. **COPY LOGS** is new in manager 1.1.0-rc.2: until it is
in a regular release, turn on **TEST VERSIONS** under **+ → MOD MANAGER** to get it. Every **▶** or
**RESTART** moves the last game's mod logs to `scripts\.log\previous\` (the last three are kept), so
the report still has a failed game after you start the game again.

## Get started

1. Download **`SCCModManager-Setup.exe`** from the [latest release](../../releases/latest) and run it.
   It installs in one go (no admin, no questions), adds Start menu and desktop shortcuts and opens
   the manager. If the PC lacks the game's Microsoft runtimes (Visual C++ 2005, DirectX June 2010)
   it offers to install them. Prefer no install? The bare **`SCCModManager.exe`** runs from anywhere.
   The files aren't code-signed yet, so your browser or Windows SmartScreen may warn about them:
   choose **Keep**, or **More info → Run anyway**.

   To uninstall: **Settings → Apps** (or Control Panel → Programs) → **SCC Mod Manager** →
   **Uninstall**. That removes the manager, its settings and shortcuts. The game, its mods and your
   saves stay; Visual C++ 2005 has its own entry in Apps, DirectX can't be uninstalled.
2. Press **+** at the bottom of the mod list and pick the mods and tools you like. Every mod needs
   **ASI LOADER**; your first mod installs it too.
3. Press **▶** to play.

The manager finds the game in `C:\Games\Splinter Cell Conviction` or where Ubisoft Connect or
Steam installed it; otherwise it asks where it is. On a Steam copy, **▶** starts the game through
Steam; on a Ubisoft Connect copy, through Ubisoft Connect. **SAVES → GAME VERSION** shows which exe
you have. Steam support is new: CHECKPOINTS and SKIP UBISOFT CONNECT don't work on Steam yet.
The separate experimental **SKIP STEAM** mod uses a direct launch with local profile
and save callbacks for the Steam copy, skipping both launchers. It needs an ASI
Loader with early-plugin support. Disable it to return to normal launcher startup.

The manager updates itself when it starts. Under **+ → MOD MANAGER** you can switch that off
(**UPDATE AUTOMATICALLY**), try **TEST VERSIONS**, or go back to an older version (which switches
automatic updates off, so it stays there). Mod updates show up on the **+** row. **UPDATE ALL**
keeps your settings and leaves switched-off mods off.

## More mods from GitHub

Any GitHub repo whose name starts with `scc-` is a mod. Under **+ → SOURCES**, press **PASTE SOURCE**
with a GitHub user or organization (or a link to it) on the clipboard: every `scc-*` repo of theirs
whose release has a mods list (`mods.json`) shows up in **+** like the built-in mods, with updates.
`sccmods` is built in. Only add people you trust: mods run inside the game. To make your own, start
from the example mod [sccmods/scc-hello](https://github.com/sccmods/scc-hello).

## Using it

- **Tick a mod** to switch it on or off. Click its name to see its settings.
- **PRESET** at the top of a mod's settings sets them all at once (e.g. RELAXED / REALISTIC / HARDCORE enemies).
- **MOD MENU** (top of the list) shows every setting you can change while the game is running, on one page.
- Hover anything for a short explanation.
- Settings marked **NEXT START** apply the next time the game starts.

**PROFILES** also keeps a **USERNAME** for each mod setup. Click it to edit; Enter saves,
Escape cancels. Usernames are limited to 24 ASCII letters, digits, spaces, `_` and `-`;
other characters are removed and repeated spaces collapse. Leave it empty to keep the name
already in your game settings; existing profiles without a username also keep that name.
The selected name is applied to the game's `[DefaultPlayer] Name` at the next PLAY or
RESTART, preserving the original settings as `.ini.username-original`. It does not rename
your Ubisoft account or move your saves. Ubisoft services may still use the account's name.

The local **SKIP UBISOFT CONNECT** mod uses direct launch when its checkbox and
Enabled setting are on. It supplies local profile/save callbacks using the existing
save directory and the profile's username. Turning it off restores the normal launch
path through Connect, including its cloud sync. The mod supports the Ubisoft Connect
2015 executable; it backs up save files before replacing them.

## Playing with a friend

Co-op is **experimental**. LAN co-op, reconnects and split screen passed tests between one PC and a Windows Sandbox running on it, but no real internet match over ZeroTier has been tested yet. Expect rough edges and report problems.

Open **MOD MENU → PLAY WITH A FRIEND**.

1. Both players install **LAN CO-OP** and **LIVE SETTINGS & CO-OP SYNC** from **+**, and
   **ZEROTIER** from the card (one admin prompt, free, no account).
2. One player presses **HOST** and sends the **NETWORK ID** it shows.
3. The other copies it (a whole chat message with the ID in it works too), clicks the
   **NETWORK ID** field to paste it, presses **JOIN** and waits until the card says **CONNECTED**.
4. The host creates a match in the game's **LAN** menu; the friend opens **LAN** and joins it.

Both players need the same game version: a Steam copy and a Ubisoft Connect copy are different
builds and can't play together. **SAVES → GAME VERSION** shows yours.
The **CO-OP CODE** in the corner must be the same on both PCs: that means you have the same game
version and mods.
During a match, settings that must match are locked, and the guest uses the host's values.

If the game says the connection was lost (or that the other player aborted) as the mission
starts, the mission started before co-op sync had confirmed both setups, so it held the match
back. The co-op card says why (**THE LAST CO-OP MATCH LOST ITS CONNECTION ...**), and so do
`Conviction.Sync.log` and **COPY LOGS**. Fix that, restart the game on both PCs and try again.

## Saves

Before every play, install, update or removal, your saves and game settings are copied to a backup
when they have changed (the newest 20 are kept). To restore: **SAVES → RESTORE**.
Close Ubisoft Connect first so its cloud sync doesn't overwrite the restore.
The manager verifies a backup's recorded contents before restoring it. A damaged backup is
left alone, and the current saves stay in place.

## 4 GB memory

The manager sets the large address aware flag in `Conviction_game.exe`, so the game can use 4 GB
instead of 2 GB. The original is kept as `Conviction_game.exe.orig`. It is set again at every PLAY
(a game update or file check, such as Ubisoft Connect's **VERIFY FILES**, undoes it). To turn it
off: **SAVES → 4 GB MEMORY**. Not on the Steam version: Steam checks its exe at startup, so it is
left unchanged.

## Problems?

| Problem | Fix |
|---|---|
| Game closes right away | Install **SYSTEM** with **NO HARDWARE POPUP** on: it skips the system check that crashes on new PCs. |
| Controller doesn't work, or its buttons are wrong | Press **▶** in the manager once with the controller plugged in; it fixes the saved controller type. The game reads Xbox-style pads only: for a PlayStation or other pad on the Steam copy, turn on Steam Input for the game (**Properties → Controller**). |
| Mouse or pad camera far too slow | Install **INPUT**: raw mouse input without the game's deceleration and smoothing, and a pad camera speed setting. |
| Stutter | Install **DXVK** from **+**. |
| A mod does nothing | Make sure **ASI LOADER** is installed and the mod is ticked. Mod logs are in `src\system\scripts\.log\`. |
| Friend can't join | Both of you must use the same code in **PLAY WITH A FRIEND**, the same **CO-OP CODE** and the same game version (Steam or Ubisoft Connect). |
| Connection lost as a co-op mission starts | The two setups didn't match yet: see the reason on the co-op card (above, **Playing with a friend**). |
| ZeroTier download fails with 451 | ZeroTier's server refused the manager's download for your region. Download the Windows installer from [zerotier.com](https://www.zerotier.com/download/) in your browser, install it, then press **FINISH SETUP**. |
| **CLASH** on Fusion Fix, or on LAN CO-OP | Fusion Fix and LAN fixes such as scc-lan-fix aren't needed: the mods do their work. Turn Fusion Fix off. For a LAN fix's `systemdetection.dll`, verify the game files in your launcher to put the game's own back. |

Public catalog and release downloads work without a login. An optional GitHub token in **PASTE TOKEN** in the **+** panel raises the rate limit and permits access to private releases. A rejected token falls back to anonymous access for public downloads.
It is saved next to the exe and only sent to `api.github.com`.

The current **LIVE SETTINGS & CO-OP SYNC** mod checks missing/extra gameplay mods, full binary hashes, game builds and running settings before confirming compatibility. Guests inherit shared host settings by default; local effects, keys and solo-only options stay personal. Restart-only changes must be applied before compatibility is confirmed. Both managers show the reason when a setup cannot match. See the [Sync behavior and testing limits](https://github.com/sccmods/scc-sync#install).

Shipped defaults: Media Mix, Smooth Stairs and Taser are off; bloom and sound propagation use SUBTLE (sound: walls 6 dB, muffling and air 20%), aim uses REALISTIC; Windowed starts borderless, Smooth Co-op aims for 120 FPS and System allows all CPU cores. Tinnitus starts faint (0.2 sensitivity, 8% ringing, 5% muffling, 4-second fade, silenced shots ignored, explosions worth two shots). Existing custom profiles keep their values.

`python tools/audit-mods.py` checks every shipped mod INI for repeated sections/keys and redundant shared-mod flags, and verifies the co-op classification used by both the manager and Sync. `check-ini` additionally validates presets, metadata and translations. Repeated hidden LiveReload options are intentional standalone fallbacks; `common/scc.h` coordinates the hooks mods share.

## What's included

✔ = both players need it in co-op (the CO-OP CODE checks this). *Experimental* = shipped and loading, but not fully tested yet; the manager shows a yellow EXPERIMENTAL tag.

**Gameplay**

| Mod | What it does | Co-op |
|---|---|---|
| KNOCKOUTS | Knock guards out instead of killing them. | ✔ |
| NO KILL REQUIRED | Pass areas without killing everyone. | ✔ |
| NO MARK & EXECUTE | Removes Mark & Execute. | ✔ |
| LOUD TAKEDOWNS | Once reinforcements are called, unsilenced pistol takedowns can shoot. | ✔ |
| REAL MAGAZINES | Reloading drops the old magazine and its rounds. | ✔ |
| STASH-ONLY ATTACHMENTS | Guns picked up in the field have no attachments. | ✔ |
| REMOVABLE ATTACHMENTS | Take bought attachments off at a weapon stash, and put them back on. Solo only. | |
| SHOOTABLE BODIES | Bullets hit bodies on the floor. Offline only. | ✔ |
| INSTANT RAGDOLL | Guards go limp the moment they die. | ✔ |
| SMOOTH STAIRS *(experimental)* | Characters walk smoothly on stairs. | ✔ |
| AIM & FOV | Accuracy, crosshair and field of view. | ✔ |
| SOUND MASKING | Explosions, enemy gunfire and alarms drown out the noise you make. | ✔ |
| TASER *(experimental)* | A key that turns your gun into a taser that shorts out lights. Solo only. | |
| WHISTLE | A key that makes Sam whistle to lure the nearest guard. Solo only. | |
| SPLIT SCREEN *(experimental)* | Two players on one PC in co-op, each with half the screen. Offline only. | |

**Enemies**

| Mod | What it does | Co-op |
|---|---|---|
| SMARTER ENEMIES | Enemies see, search and fight smarter. | ✔ |
| MORE GUARDS | More enemies in Deniable Ops. | ✔ |
| ENEMY VARIETY | New enemy looks, voices and guns in Deniable Ops. | ✔ |
| GUARD ATTACHMENTS | Guards' guns get attachments, more of them the further you are in the campaign. | ✔ |
| GUARD CONVERSATIONS | More, less repetitive guard conversations. | ✔ |
| DEAD GUARD RADIO | Kill a guard mid radio call: his line stops, and the guard on the other end comes to check. | ✔ |
| VOICES & BANNERS | Turn off match voices, banners and stat panels. | ✔ |

**Looks**

| Mod | What it does | Co-op |
|---|---|---|
| MAX QUALITY | Highest detail, no pop-in, more effects. | ✔ |
| BLOOM | Glow around bright lights. | |
| DARK AMBIENT | Darker shadows; lamps stay as bright. | |
| SHADOW GLOW | Your goggle lights glow when you're hidden. | |
| SONAR VISION | Sonar goggles show the world, not enemies. | |
| WIDESCREEN | HUD, cutscenes and videos fit any screen shape. | |

**Fixes**

| Mod | What it does | Co-op |
|---|---|---|
| CO-OP DESYNC FIX *(experimental)* | Stops co-op games falling out of sync. | ✔ |
| FAST LOAD | Levels load a little faster. | |
| LEVEL FIXES | Fixes level bugs: Deniable Ops leftovers, doubled and floating meshes. | ✔ |
| INPUT | Raw mouse input, no mouse deceleration or smoothing, pad camera speed. | ✔ |
| LAN CO-OP *(experimental)* | LAN co-op without Ubisoft's servers, at home or over ZeroTier; fixes two co-op crashes. | |
| SMOOTH CO-OP *(experimental)* | Higher frame rate in co-op and LAN; the game's own timing is left alone. | |
| WINDOWED | Borderless or windowed play, a frame limiter, pause when you switch away. | |
| SYSTEM | Quick start (no intro, no Press Start), DLC unlocked, Xbox pad layout, steadier frame pacing, more CPU cores, crash dumps. | ✔ |

**Sound**

| Mod | What it does | Co-op |
|---|---|---|
| SOUND PROPAGATION | Walls muffle sounds, distance dulls them, far sounds arrive late. | |
| TINNITUS | Gunfire near you makes your ears ring and muffles the sound. | |
| MEDIA MIX *(experimental)* | Your own music follows the action and can replace the game's soundtrack. | |
| 5.1 SURROUND FIX | The main menu remembers 5.1 surround. | |

**Tools**

| Mod | What it does | Co-op |
|---|---|---|
| LIVE SETTINGS & CO-OP SYNC *(experimental)* | Settings apply while you play; co-op guests use the host's settings. | |
| CHECKPOINTS | Save, reload and jump between checkpoints. | ✔ |
| CHEATS | God mode, invisibility, unlimited ammo and gadgets, points. Solo only. | |
| ENGINE INI OVERRIDES | Change the game's own INI settings. | ✔ |
| LOOSE FILES | Files in scripts\Loose replace the game's packed files; fixes a crash on files read out of order. | |
| DISCORD STATUS | Shows what you're playing on Discord. | |
| CRASH & CLASH CHECK | Tells you which mod crashed the game, or changes the same code as another mod. | |
| SKIP UBISOFT CONNECT | Ubisoft Connect copy only: starts without Ubisoft Connect, using your existing local saves and the username from your mod profile. | |

**Other tools in +**

| Tool | From | What it does |
|---|---|---|
| ASI LOADER | [ThirteenAG](https://github.com/ThirteenAG/Ultimate-ASI-Loader) | Loads the mods. Needed. |
| DXVK | [doitsujin](https://github.com/doitsujin/dxvk) | Smoother frame pacing on modern GPUs. Your `dxvk.conf` is kept. |
| ZEROTIER | [zerotier.com](https://www.zerotier.com) | Virtual LAN for playing over the internet (official installer). |

Removing a tool puts back whatever it replaced.

---

## For modders

Each mod has its own repo (`sccmods/scc-<name>`, listed in `repos.txt`); the notes are in `sccmods/notes`.
Those repos hold the source; their builds ship together as this repo's mod pack release.
Clone this repo, then run `clone.bat` to put them in `mods\` and `notes\`.

```
clone.bat            clone or pull every mod and the notes
build.bat            build every mod (or: build.bat Sights Taser) -> out\scripts\, out\release\<Stem>.zip
install.bat          copy out\scripts\ into the game (refuses while it runs)
catalog.json         what the + panel offers
common\              msvc.bat (finds Visual Studio), scc.h (shared helpers)
repos.txt            mod folder -> repo
mods\<Name>\         src\, <Stem>.ini, optional mod.cfg, tests\ (own repo)
manager\             SCC Mod Manager (Rust + GPUI) and check-ini
notes\               reverse-engineering notes: start at notes\README.md
```

- **Mods:** Visual Studio 2022+ with the x86 C++ toolset, then `build.bat`. Built for size, system DLLs only.
- **Manager:** Rust stable, `cargo build --release --manifest-path manager\Cargo.toml`, then copy
  `check-ini.exe` to `tools\`.
- **INIs:** every key has a `;@` annotation line the manager reads, and `;@preset` lines give
  presets (format at the top of `manager\src\schema.rs`). `build.bat` refuses INIs without them.
  Mods export `ConvictionReload` to apply changes live.
- **Release:** the manager and the mods are released apart. Raise the version in
  `manager/Cargo.toml` (and `manager/Cargo.lock`) on `main`; the release workflow builds, tests and
  publishes the manager as `vX.Y.Z`. The mods workflow publishes the mod pack (`mods-YYYY.MM.DD`) by
  itself when a mod repo's build changes. Versions, test versions and what may ship are in
  [RELEASING.md](RELEASING.md).

### Validate locally

Run these from the manager checkout; they build into `out\` without installing mods or starting the game:

```powershell
cargo test --locked --manifest-path manager/Cargo.toml
cargo build --release --locked --manifest-path manager/Cargo.toml
Copy-Item manager/target/release/check-ini.exe tools/check-ini.exe
python tools/audit-mods.py
.\build.bat
.\mods\Sync\test\run.bat
.\mods\NoConnect\tests\run.bat
.\tools\check-ini.exe --manifest out/release/mods.json out/scripts repos.txt
```

The **validate** workflow runs these checks for pull requests and manual runs with read-only
repository permissions. It does not publish a release. The release and mods workflows run the
same checks before they publish.

Offline tests cover settings, file recovery and compatibility logic. Before a production
release, test the manager's main flows on a clean Windows account and co-op with two PCs,
including lobby entry, restart-only settings, disconnect and reconnect. Those checks need
the actual game and are not covered by the offline suite. The [local VM test record](harness/README.md#local-vm-result-2026-12-02)
covers the Ubisoft Connect 2015 lobby, gameplay, settings cleanup and reconnect. Full missions,
WAN transport, retail runtime signatures and different hardware remain separate checks.

Exe addresses are absolute (image base 0x400000); LeadD3DRender addresses are RVAs (it is relocated).

## License

MIT ([LICENSE](LICENSE)); so is each mod in its own repo. The licences of the crates built into the
manager come with each release as `THIRD-PARTY-NOTICES.txt`. Splinter Cell: Conviction and its files
are Ubisoft's and not covered.
