# Offline harness

Loads built mod ASIs into a process that has the game's `Conviction_game.exe`, `Lead3DEngine.dll` and
`LeadD3DRender.dll` mapped at their real addresses, **without running any game code**, and prints what
each mod logged. It answers "does my mod load, find its bytes, pick the right build, and not crash"
without a game. It does not answer "does the patch work in game": nothing calls the game's code, so hooks
are installed but never hit, and threads that wait for a level / the renderer / a player just keep waiting.

## Run

```
harness\run.bat <Mod> [<Mod> ...]                 rem mods by folder name (mods\<Mod>), built with build.bat
harness\run.bat all                              rem every built package under out\obj\*\package
harness\run.bat path\to\ConvictionFoo.asi        rem any ASI (+ ConvictionFoo*.ini next to it)
```

From bash: `cmd //c "$(cygpath -w "$ROOT")\\harness\\run.bat" Bloom`.

Options (before the mod names):

| option | |
|---|---|
| `--exe <file or folder>` | game exe to map (default `%SCC_GAME_EXE%`, else the Ubisoft Connect install `C:\Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games\Splinter Cell Conviction\src\system\Conviction_game.exe`). Lead DLLs are taken from the same folder. |
| `--wait <s>` | seconds the mods get after loading before the host ends (default 5) |
| `--render-late <ms>` | map LeadD3DRender.dll that long *after* the ASIs, like the game (Lead3DEngine loads it after the ASI loader ran). Default: mapped before them. |
| `--no-render` | never map LeadD3DRender.dll |
| `--keep-log-off` | leave `Log=0` in the INIs (by default the run copy is switched to `Log=1`) |

The first run builds `out\obj\harness\harness.exe` (MSVC x86 via `common\msvc.bat`); it is rebuilt when
`harness\host.cpp` changes. Rebuild your mod first (`build.bat <Mod>`): the harness takes
`out\obj\<Mod>\package` (the ASI and every file shipped with it, UMDMods\ included).

Exit code: 0 ok, 3 crash, 4 hang, 1 child failed, 2 usage / setup error.

## Reading the output

```
game exe : ...\Conviction_game.exe (TimeDateStamp 55DC9376, SizeOfImage 1122000)
run dir  : ROOT\out\obj\harness\runs\20261121-133525-20460
--- host ---
MAP   ...            where the game images landed, imports resolved / unresolved
CHECK ...            what the mods will see: GetModuleHandle(NULL)=00400000, the exe's module name
LOAD  X.asi OK ...   LoadLibrary of each ASI (its DllMain ran)
FAULT first-chance   an exception at module+offset. Often harmless: CheckBytes / BuildOf read inside
                     __try and fault on purpose. Each address is shown once.
CRASH ...            an unhandled exception: module+offset, fault address, thread, return addresses
                     found on the stack. The host dies right there (later logs may be short).
--- scripts\.log\X.log ---   each log file, in full
--- summary (ok | HOST CRASHED | HOST HUNG) ---
ConvictionBloom   loaded   partial   8 log line(s)   <last log line>
RESULT ok run=<run dir>
```

The summary's middle column is a keyword guess from the log (`installed` / `partial` / `stepped-aside` /
`see log` / `no log`); read the log itself. `CRASH-IN-MOD` marks the mod a crash happened in.

Everything of a run stays in its run dir: `harness.txt` (the host lines), `scripts\` (the copies, logs in
`scripts\.log\`, crash dumps from Guard / System there too). Run dirs are never cleaned up automatically;
delete `out\obj\harness\runs\` when you like. Several harness runs at once are fine (one run dir each).

## What the host does

- The parent (`harness.exe`) makes the run dir, copies itself there as **`Conviction_game.exe`**
  (so `scc::IsGameProcess()` is true) and the mods' packages into `scripts\`, and starts that copy
  suspended with the exe's address range (and 0x10000000) reserved. The host is linked at fixed
  0x20000000, out of the game's way.
- The child maps the game exe with `LoadLibraryExW(DONT_RESOLVE_DLL_REFERENCES)` at its ImageBase
  0x400000 (the exe has no relocations), then Lead3DEngine.dll (gets 0x10000000, as in game) and
  LeadD3DRender.dll (relocated, as in game). That loader mode runs no DllMain and no TLS callback
  (the Ubisoft exe's TLS callback array is empty anyway).
  The harness fills their import tables itself: system DLLs come from System32 / SysWOW64 (their own
  init runs, as in game), DLLs from the game folder (Lead3DOffline, binkw32, LeadD3DXenonR, ...) are
  mapped the same inert way. So IAT reads give real function addresses, and `GetModuleHandle("LeadD3DRender.dll")`,
  `GetModuleHandleEx(FROM_ADDRESS)`, `VirtualQuery(...).Type == MEM_IMAGE` behave like in game.
  `LoadLibrary` on an already mapped game DLL (e.g. `scc::WaitModuleReady`) returns it and runs nothing.
- It then makes the mapped exe the process image: PEB ImageBaseAddress = 0x400000 and its loader entry's
  name = the run dir's `Conviction_game.exe`; the host's own entry is renamed `harness-host.exe`.
  So `GetModuleHandle(NULL)`, `GetModuleHandle("Conviction_game.exe")` and the owner of an exe
  address are all 0x400000, and `GetModuleFileName(NULL)` / `scc::ExeDir()` point at the run dir,
  **never the game folder**; the host refuses to load any ASI if one of these checks fails.
  Crash locations in the host itself read `harness-host+0x...`.
- Then `LoadLibraryW` on each ASI in the order given (like the ASI loader), sleeps `--wait`, and
  terminates itself (no DLL_PROCESS_DETACH). A vectored handler records first-chance faults; the
  top-level filter prints the crash (it also notices when Guard / System sit on top of it). The parent
  kills a child that is still alive 30 s after `--wait` (hang).

The game's user config is copied to `<run dir>\ProgramData\Ubisoft\Conviction\ConvictionUserPC.ini` and
the child gets `SCC_PROGRAMDATA=<run dir>\ProgramData`; a mod that writes that file (MAX QUALITY
[Video]) uses it instead of the real `C:\ProgramData`.

The game folder is only opened for reading. Nothing of the game runs: no entry point, no DllMain of a
game DLL. Only the mods' DllMain and their threads run.

## Limits

- No game code runs, so: hooks are never called, game globals stay at their file values (zero / static
  init only, no constructors ran), `LevelInfo` / player / renderer objects don't exist. Mods that read
  game globals at load time see file values, not run-time ones. A mod that calls a game function at
  load time will run game code on uninitialised state; if that crashes, the crash is real only in the
  sense that the mod calls the game too early.
- The DirectX June 2010 redist DLLs (d3dx9_41, d3dx10_41, xinput1_3, X3DAudio1_6) must be installed for
  the imports that need them (they are on this machine); missing ones show as `unresolved` and are
  left as name RVAs.
- Mods that hook window messages, D3D devices or input never get there.
- A mod may call game code itself: MaxQuality calls Lead3DEngine's `l3d::GetOptions` export at load
  (inside its own `__try`); with no engine it faults in `l3d::ResourceDB::GetOptions`
  (Lead3DEngine+0x18BD4, null `this`), shown as a first-chance fault. That is the mod's doing, on an
  uninitialised engine.
- Mods with outside effects do them for real: RPC connects to the running Discord client and sets
  a "Starting up" presence for the few seconds of the run.

## Typical results on the Ubisoft Connect exe before porting

`Unsupported game build; nothing was changed`, `Signature mismatch at <retail VA> (...)`,
`Not retail 1.04: nothing installed`: the mod saw the other build and stepped aside (good).
`Hooked LeadD3DRender+0x...` with `timestamp 55DB6413 (expected 4C097A39); relying on byte checks`:
renderer hooks whose retail RVA bytes still match. After porting, look for the mod's build line
(`scc::BuildName`) and its sites installing at the Ubisoft addresses.
- Named objects (`Local\ConvictionCodePatch`) are per session, so concurrent runs share that mutex;
  it is only held around writes, so this only serialises them. `Local\SccLevel.<pid>` is per process.

## Interactive VM co-op tests

`coop\` contains test-only helpers for running a real game copy on the desktop and another in
Windows Sandbox. These helpers are not mod packages and are never included by `build.bat`.

Use separate, writable **copies** of the installed game and separate copies of its save files.
The test root must contain `scc-coop-test.marker`, with the game at `src\system\Conviction_game.exe`.
Compile `coop\isolate.cpp` as an x86 DLL with the static CRT and place it in the copied game's
`scripts\000CoopTestIsolation.asi`. It redirects the executable's `SHGetFolderPathA` request for
common application data into `<test root>\ProgramData`. Copy the video settings into that tree
before starting. `isolate-test.cpp`, compiled as a fake `src\system\Conviction_game.exe` in a
separate marked scratch root, verifies the redirection without starting game code.

`coop\launch.ps1` requires the marked copy, the isolation ASI, the No Connect ASI, a display name,
a test save-account UUID and a local adapter IP. It passes the test paths only to the launched
process. Give the two test players different UUIDs; seed saves go in `<test root>\seed-saves`.
The supported game still needs Ubisoft's `Launcher\InstallDir` registry entry in a clean guest.
For VM setup, use the same isolated launcher metadata the installed game expects; no account
credentials or launcher process are needed by the local adapter. The guest also needs the legacy x86
DirectX audio runtime registered: the game creates XAudio 2.4 through COM. The imported graphics
and input DLLs alone are insufficient. Missing XAudio registration caused a startup fault even
with Sync removed; provisioning the guest runtime fixed startup. Use Microsoft's full runtime
installer for ordinary installations.

`coop\control.ps1` finds only the process launched from the marked copy. `MessageKey` and
`MessageClick` send menu input directly to that window without moving desktop focus.
`WindowCapture` can capture the desktop game's window; avoid it in the GPU-virtualized guest,
where a synchronous window capture or restore can hang rendering. Capture the guest desktop
from inside the VM instead. The normal `Key`, `Click` and `Screenshot` actions refuse to proceed
unless the test game actually has focus. Native input may wake the physical monitors; when
they must stay off, use message input and VM captures instead. Allow a frame for the Flash menu
to update hover before clicking. Desktop window captures may remain stale with the monitors off.

The host's copied executable may need a firewall exception. `coop\firewall-lease.ps1` requires
Windows administrator consent. It temporarily suspends only that executable's existing inbound
block rules, then allows its co-op UDP ports from one guest IP on the specified virtual adapter.
It restores those rules and removes the exception when `<StatePath>.stop` appears, or when the
lease expires (20 minutes by default). It never disables a firewall profile.

A successful VM boot, rendered menu, or hosted lobby is not a multiplayer pass. Record discovery,
both players joining the same lobby, compatibility acknowledgement, actual gameplay, leaving and
rejoining separately. Keep VM-specific failures distinct from game/mod failures. A guest sharing
the host's GPU and CPU also cannot establish compatibility across different GPU/CPU vendors.

### Local VM result, 2026-12-02

Tested the Ubisoft Connect 2015 executable on the desktop and in Windows Sandbox, with separate
game copies, settings trees and save-account UUIDs. Both used System, LAN, Sync, No Connect,
Windowed, Desync Fix and Guard. A temporary inbound rule allowed only the guest IP over the
Default Switch adapter. The test isolation module and diagnostic builds are never packaged.

| Check | Observed result |
| --- | --- |
| Native LAN discovery and join | Both players visible in the same lobby |
| Sync preflight before loading | Host and guest both reported CompatReady=1 |
| Quiet lobby | Still compatible after more than a minute with membership tied to native game traffic |
| Mission | Both loaded St Petersburg Banya / Canal Entrance; actual movement observed on both players |
| Return to the same lobby | Match=0 and the agreed settings remained locked |
| Leave | Role=solo, Locked=0, empty HostSettings; personal settings restored |
| Reconnect without restarting either game | Recreated the game's story lobby, joined again, and both confirmed compatibility |
| Load after reconnect | Both reached the mission again with Match=1 and CompatReady=1 |
| Abrupt host disconnect | Remaining player returned to solo; lock and saved host overrides cleared |
| Missing gameplay mod | Guest missing Desync Fix stayed at CompatReady=0 with a specific install/restart message |
| Solo Deniable Ops | Hunter mission ran with Role=solo and Locked=0 |
| Friendly player names | Native lobby showed SCCPCHost and SCCVMGuest; existing copied saves stayed byte-identical through login/join |
| Rename matching another save prefix | Existing profile4 loaded; real mission saving allocated slot6 while protected slot5 stayed unchanged |
| Same name on both players | Both SCCSame players joined and loaded the mission; VM movement passed while both remained compatible |

The original Sync lifecycle began negotiation only when the native networked-level flag became
true. On this build that happens inside a blocking LoadMap wait, preventing the Tick hook from
making progress while the send barrier waits for compatibility. Sync now negotiates using the
native joined-lobby flag, resolved from agreeing create/join writers anchored to IsHost. The
transport barrier remains tied to the narrower networked-level flag, and negotiation continues
through teardown until both flags clear. Departed peers require recent native game traffic;
HELLO packets cannot keep unrelated old lobbies connected.

Earlier runs had two independent failures. Broken advertised address lists and startup crashes
were confounded by a missing legacy audio COM registration in the guest; a no-Sync startup
comparison reproduced the fault. After the guest runtime was provisioned, both advertised the
normal two-address list, then the Sync blocking-load issue reproduced and was fixed. The old
bypass builds and their logs remain historical diagnostics, not product candidates or current
failures.

The final native offline suites also cover missing/extra mods, binary/build/protocol mismatch,
restart-only inheritance, malformed manifests, failed reloads and settings recovery. Retail
session signatures have fixture coverage but were not checked against a retail executable.
This local VM run does not establish full-mission, WAN/ZeroTier, mixed-release or cross-vendor
hardware compatibility. Those remain separate validation limits.

Local evidence is under `out\vm-coop\patched-sync`, `final-sync`, `final-current` and
`test-results.json`. The original game files, three save files and installed video settings are
outside both writable test roots. The cleanup record verifies their hashes and temporary rule
restoration after the test. Nothing is published by this harness.
