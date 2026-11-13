# Live settings and co-op settings sync (Conviction.Sync)

Source: `mods/Sync/`. Exe addresses are absolute VAs (base 0x400000). RE scripts: `scripts/sync-re/`.

## Game facts used

| What | Where |
|---|---|
| **IsHost** | `0x7C0C25` = `movzx eax, byte [0x142DB26]; ret`. Written only by 0x7C3D1E (session create, = 1) and 0x7C4D18 (session leave, = 0). Read by the menu's `GetIsHost` handler (0xD7D3F7, string 0x11AE0B8, which calls `setIsHost`) when `[obj+0x2C4]` != 0, else 1. RequestLoadInitialCheckpoint (0x7975E7) puts IsHost() in sync event 0x0C's dword, so that dword is "sender is host", not a player index |
| Networked session | `[0x142DFC4]` != 0 |
| SyncSim running | `g_SyncSim = [0x142DBA0]`, `[+0x7C] == 3` (0x7C0B5F) |
| Engine tick | UGameEngine vtable 0x10B7FEC slot +0x5C → 0x79F0D9 (others chain it) |
| Socket imports | ws2_32 IAT: sendto 0xF29ADC, WSASendTo 0xF29AAC, recvfrom 0xF29AD8, WSARecvFrom 0xF29AB4. Game traffic is UDP 9103 |
| kernel32 GetPrivateProfile{String,Int,Section,SectionNames}A | Win11 SysWOW64: all start `8B FF 55 8B EC` with 5×CC padding before them, so they can be hot-patched |

## How the plugin works

`mods/Sync`, installed as `scripts\Conviction.Sync.asi/.ini`. The leading "Conviction." sorts it before every other mod, so it loads first.

1. **Peer:** hooks the exe's sendto / WSASendTo imports. A unicast IPv4 destination on a game port (9103) is a peer.
2. **Talk:** opens its own UDP socket on port 9113 and sends a HELLO once a second to each peer: magic `CSYN`, ver 1, host flag, nonce, 8-byte digest.
   - The host builds a settings blob from its server mods: `M\t<stem>\t<asi sha256[0:8]>` lines, then `K\t<sec>\t<key>\t<value>` lines with only the synced keys.
   - It sends the blob in 1 KB DATA chunks to any guest whose HELLO digest differs, every 2 s, until the guest acks the new digest.
3. **Apply (guest, game thread, outside a match):**
   - **Which mods:** only mods with the same ASI hash get the host's values. A mod missing on either side, or a different version, is only logged.
   - **How:** the host's values become "pins". A pinned mod's INI reads are redirected to `scripts\.sync\<Mod>.ini`, the real file with the pinned synced values swapped in. A synced key the host doesn't have is commented out.
   - **Reload:** the mod's `ConvictionReload` export is then called.
   - **Restart-only values:** changed keys marked `restart`, and every changed key of a mod without the export, are logged as RESTART NEEDED (with a beep). They're saved to `scripts\.sync\HostSettings.txt` and applied from the next start, until you host a session yourself.
4. **Freeze:** while SyncSim runs and the session is networked (or a peer is known), every server mod is pinned to its values from the match start, on host and guest. INI edits wait until the match ends.
5. **Session over:** after 20 s with no game traffic to the host, outside a match, the host's pins are dropped and the mods reload.
6. **Live settings** (`[Live] Enabled`, works even with `[Sync] Enabled=0`): 3 s after start, every loaded `scripts\*.asi` that exports `ConvictionReload` is listed. A change notification on `scripts\` wakes the game-thread check; a mod's INI whose stamp changed and then stayed the same for 300 ms gets its `ConvictionReload` called (under SEH). Server mods still read through their overlay, so during a match (or as a guest) only their local keys change; the shared ones stay frozen / the host's.
7. **Status for the menu:** `scripts\.sync\Status.txt` is rewritten when it changes: `Pid`, `Live`, `Sync`, `Role` (solo/host/guest), `Match`, `Locked` (freeze active), `HostSettings` (mods with the host's values applied), `Restart` (mods whose host values need a restart). SCC Mod Menu only trusts it while that pid is a running game, and locks shared settings of server mods on `Locked=1` or for `HostSettings` mods as a guest; `solo` keys are locked in any session.

## Hardening against the other player

Everything the peer sends is untrusted:
- Packets only count from an address the game itself sends 9103 traffic to (at most 16 peers).
- DATA chunks must form a well-formed set: total at most 256 KB, chunk count = ceil(total / 1 KB), every chunk but the last exactly 1 KB, digest checked after assembly. Anything else is dropped before it allocates. "Damaged" is logged at most every 10 s.
- A blob holds at most 64 mods and 512 keys per mod; names over 64 and values over 4096 characters are skipped.
- A host value only lands if this PC's INI has that key as a shared setting (not `local`, not a key binding), the value has no control characters, and it fits the key's `;@` line: `0`/`1` for a switch, one of the listed values for a choice, clamped into `range="lo..hi"` for a number. A refused value keeps the guest's own (and is logged); the overlay and HostSettings.txt are written with the guest's own spelling of section and key, so nothing can add sections, keys or lines.
- Code is never synced: a mod whose ASI hash differs is not forced.

`test/sync_test.cpp` has a hostile-host case for each rule (switch 7, `\r` injection, local keys, key bindings, unknown keys and sections, oversized blobs) and a range clamp.

Synced key = not `local` (key or section) and not a `key` control (same rule as the mod manager fingerprint).

## ConvictionReload contract

```cpp
extern "C" __declspec(dllexport) int __cdecl ConvictionReload();  // re-read INI, apply what can change; returns 1
```

Called on the game thread, repeatedly: by the live-settings watcher whenever the mod's INI changes, and by the sync when the effective shared values change. Every mod has it except DesyncFix (math patches at load), FastLoad (archive decoder), ConvictionINI (engine INIs are read at start-up) and Conviction.Sync itself. Keys a reload can't apply are marked `restart`; `Log` keys are `restart` everywhere (the log is opened at start-up).

Startup-only keys marked `restart`:
- Cheats God/Invisible
- Checkpoints Unvisited
- CorpseHits Enabled
- DeniableOpsNPCs Enabled / ParseExtraBarkFamilies / BuildAllModeTextures
- NoMarkExecute WatchdogMs
- NonLethal SegregateAnimations (MoveMgr.bin is read once)
- Sights PelletSpread (WeaponTuning.ini is read at startup)
- SmartAI [Senses] [Search] [Combat] [Tactics] [Reactions] (the AI INIs are read about 1.3 s after start)
- MaxQuality [Limits] (pools, corpse limits, CitizenSimDistance)
- Sights ReticleX/ReticleY/HideReticle, BaseFOV/AimZoom/ScopeFOV/SplitscreenFOVMultiplier
- Windowed StartMode, RPC ClientId

## Tests

`mods/Sync/test/sync_test.cpp` uses host and guest copies of the installed INIs. It checks:
- the guest reads the host's synced values and keeps its own local ones
- host values for keys the guest's INI doesn't have are refused (the guest keeps its default)
- both blobs end with the same digest
- a local edit made while pinned shows up at once
- freeze and unfreeze
- the saved restart-only values come back after a restart

Run it with `mods\Sync\test\run.bat` after `build.bat` (it copies `out\scripts\*.asi` and the repo's INIs into host/guest folders under `out\obj\Sync-tests`). It passes; the open questions below need a two-PC co-op session.

## Open questions

- Is `[0x142DB26]` also set for LAN-created sessions? It's assumed to be the same path.
- Does the lobby send 9103 traffic before the map loads, so the settings arrive before the spawner init? If not, the log says "arrived after the match started".
- Is SyncSim also running in solo? Freeze also requires the session to be networked or a peer to be known, so it shouldn't trigger in solo.
- Firewall: the game exe needs inbound UDP 9113 (a program rule for Conviction_game.exe covers it).
