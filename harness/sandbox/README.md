# Sandbox product validation

`ui.ps1` is a test-only helper for inspecting windows, capturing the desktop and
sending input **inside** a disposable Windows Sandbox. It refuses to run without
`C:\SCC-Test\sandbox.marker`. Map a dedicated scratch folder there; do not create
that marker on the host.

Use `wsb exec --id <id> --run-as ExistingLogin` to run the helper in the guest.
Screenshots and window inventories go into the mapped scratch folder. Native
input stays in the guest, so host window focus and monitor power are unaffected.
Keep any game source and package mappings read-only and copy them into the guest
before testing. Never map live saves for writing.

These helpers are not packaged with the manager or mods. A successful Sandbox
test covers its Windows image and the available game build, not other game
executables, physical hardware or a real WAN connection.

`feed.ps1 -Configure` sets up an HTTPS fixture feed in that guest only. It creates
a guest certificate and hosts-file entry for `api.github.com`; never run it on the
host. Run it once, and wait for `feed-ready.txt` before refreshing the manager.
It serves `feed/<generation>/routes.json` from the scratch folder, with generation
`1` or `2` in `feed-generation.txt`. It never calls GitHub or publishes anything.
Use only synthetic tokens. Request logs record whether authentication was present,
never its value. `feed-fault.json` can select `Authentication`, or an asset filename
with `Slow`/`Truncate`, to test real download cancellation and failure recovery.
Creating `feed.stop` stops the listener; destroying the Sandbox removes its trust
and network configuration. These fixture tests are separate from real GitHub
downloads and real WAN testing.

`xinput-probe.bat` builds a test-only 32-bit `xinput1_3.dll` under
`out/sandbox-prod-validation/xinput-probe/`. It never deploys the DLL. Inside the
marked guest only, the DLL can be copied to the test game's `src/system` folder
to simulate player 2's controller. Activation needs both the Sandbox marker and
the 16-byte `xinput-state.bin`; the format is documented in `xinput-probe.cpp`.
Overwrite that file in place when changing input. Without the marker/state it
forwards the real system DLL, and users 1-3 always use the real DLL. Remove the
probe DLL after testing. It checks XInput integration, not physical devices, and
its file reads make it unsuitable for performance measurement or production.

## Local validation, 2026-12-03

The fresh Windows 11 Sandbox used the Ubisoft Connect 2015 executable and copied
saves. Source game and package mappings were read-only; all installation, registry,
runtime, controller-network and firewall changes stayed in the disposable guest.
The host's original three saves, game executable and user INI remained byte-identical.

| Area | Observed result |
| --- | --- |
| Installation | Fresh per-user install, reinstall over the running app, shortcuts, App Paths and uninstall registration worked. Uninstall preserved all 68 recorded game, mod, settings and save files and kept shared runtimes. |
| Downloads | A real GitHub ASI Loader install/removal restored the original DLL. Guest HTTPS fixtures exercised mod install, Update All, disabled-state/custom-setting preservation, cancellation, truncated-response rejection, retry and invalid-token anonymous fallback. |
| Manager update | Fixture-only versions 1.0.1/1.0.2 replaced and restarted the installed executable, preserved settings bytes and removed staged/old executables. These versions were never published. Production sources stay at 1.0.0. |
| Profiles and recovery | Profile/name/search spaces, distinct settings and on/off states, locked-INI rollback/retry, separate delete confirmation, save restore with a safety backup and corrupt-backup refusal passed through the UI. The 4 GB toggle returned the executable to the same hash. |
| Window and font | Browse opened at the registered Ubisoft location and at `C:\` without it. Selecting a game applied Zekton in the same process by the first 439 ms capture. The initial window fitted the work area; native maximize/restore worked. The caption stayed black with light text across dark/light theme changes. |
| ZeroTier | The signed MSI, service, guest firewall rules, private local-controller network, address assignment, authorization wait, join and leave worked. This exercised one endpoint, not WAN transport. |
| Game | All 48 genuine ASIs loaded. With split screen disabled, solo Hunter loaded with active AI; movement, firing, reload, whistle, checkpoint save/reload and a manager Bloom edit reaching the same running game worked. A failed player-name write to a read-only INI showed its warning and still launched the game without changing the file. Split-screen story maps loaded with separate views, live layout changes and resize. |
| Split-screen lifecycle | The final fix signed in Player2, created its separate save, loaded two maps, returned twice with newly created lobby inputs, and left the session. A guest-only simulated controller independently moved/turned P2, opened pause and edited P2's equipment after return. Native B/X controls restored P1, and subsequent solo Hunter used one viewport. The original Microsoft XInput DLL was restored byte-for-byte afterward. |

The run found and fixed fresh-machine install-folder resolution, missing spaces
in editors, a self-update cleanup race and missed front-end menu hooks. In particular,
split-screen's derived menu manager bypassed the base command hook, leaving player 2
not signed in; the corrected Ubisoft hook signs in Player2 and creates its separate save.
Activating that previously missed code also exposed a second lobby input lifetime
failure on return from a match; a diagnostic run omitting that input returned safely.
The final fix detaches that input before a map load, re-creates it in the lobby
and checks stale pointers before cleanup. Return/reload, P2's lobby controls and
leaving split screen passed before merge. In the native lobby, Change Character
selects the player; B backs out of an equipment row before X switches to P1.
The separate startup-screen hook fix reached the main menu without input and
exited normally through the native menu.

Coverage is a smoke and recovery pass, not exhaustive gameplay. No full campaign or
mission completion, physical controller/rumble, other graphics hardware, retail/Steam
executable or real WAN connection was validated. Loading a DLL does not exercise every
feature; Media Mix, Stairs and Taser retained their shipped defaults. The earlier
desktop-to-Sandbox seven-mod LAN session is recorded separately in `harness/README.md`.
Only one simultaneous Sandbox was supported on this host. Injected Alt+Space did not
open a popup in either idle or edit state; the edited value stayed unchanged and a
direct native system-menu command displayed the menu. Modifier regression tests cover
the space fallback without claiming that injected shortcut check passed.

Per-case JSON, transcripts, hashes and screenshots are retained locally under
`out/sandbox-prod-validation/`, outside version control. The first validation run is
[47203686516](https://github.com/sccmods/modmanager/actions/runs/47203686516):
115 manager tests passed (2 ignored), all 48 mods built, 1,092 settings audited with
zero problems, and the native Sync/NoConnect tests passed.
[Final validation 47219812524](https://github.com/sccmods/modmanager/actions/runs/47219812524)
passed the same checks with the final manager code and the updated System/Splitscreen
main branches. No release, version tag or visibility change was made.
