# Conviction_game.exe — addresses and structures

Image base 0x400000, no ASLR. CE-style `Conviction_game.exe+X` = `0x400000 + X`.

## Global objects and getters

| What | Address | Signature / notes |
|---|---|---|
| `GetGameInfo()` | `sub_592735` (cdecl, returns GameInfo* or null) | Call site AOB: `E8 ?? ?? ?? ?? 85 C0 74 0C 8B 10 8B C8 FF 92 04 01 00 00` (resolve the E8 rel32) |
| GameInfo difficulty | `[GameInfo+0x68C]` (byte/int) | 0 Rookie, 1 Normal, 2 Realistic (loc keys ROOKIE / NORMAL / REALISTIC; RPC icons MISC_LEVEL1–3) |
| `g_pSession` | `[0x0142DFB8]` | Found via `8B 0D B8 DF 42 01` at 0x7C5C25 (inside sub_7C5C22, which builds the travel URL) |
| `Session::GetInt(idx)` | `0x845154` (thiscall, ecx = session) | AOB `8B 41 28 85 C0 74 18 8B 40 5C 8B 4C 24 04`. Index 0 = map, 3 = EGameMode, 8 = difficulty |
| `GetPlayerInfo(primary)` | `sub_D79BD1` (ecx unused, one stack arg) | AOB `56 57 E8 ?? ?? ?? ?? 8B F0 8B 06 8B CE FF 90 F0 01 00 00` |
| PlayerInfo character | `[PlayerInfo+0x101]` byte | 0 = Archer (US), 1 = Kestrel (RU). Confirmed by 0x4F14EA `8A 81 01 01 00 00 33 D2 3A C2` |
| PlayerInfo class names | FStrings from `+0x30`, stride 0x14 | e.g. "FaceFx_Archer.Archer" |
| `l3d::GetOptions` import | IAT `0xF2959C` | Used by the console handler; see [lead3d-renderer.md](lead3d-renderer.md) |
| GConfig | `[0x13A0FE0]` | |
| Video options global | `0x127CC30`, 0x54 bytes | CullDistance at `+0x44`; copied into `Options+0x21C` at 0x78D83A |
| `m_byLastSelectedDifficulty` | referenced at 0x790D4E | Per-profile struct 0x148 bytes, difficulty at +0x140 |
| GetEngine | `sub_792C63` | |

Travel URL format: `open %s?#%u?GameMode=%s` (built by sub_7C5C22).

Additional retail exe addresses:

| What | Address |
|---|---|
| GFileManager | `0x1265EE4` (vtbl+0x10 = CreateFileReader) |
| GError | `0x1265EDC` |
| GFileManagerWindows | `0x1394F30` |
| Gamepad count | `0x1430E4C`; XInput pad entries at `0x1430E34` |
| D3DPRESENT_PARAMETERS store | `0x141DB68` |
| Engine vtbl+0x1F0 | GetProfileManager (called by GetPlayerInfo) |


### EGameMode (Session index 3)

| Value | Mode |
|---|---|
| 0 | SinglePlayer (story) |
| 1 | Hunter |
| 2 | CoopStory |
| 3 | LastStand |
| 4 | FaceOff |
| 5 | PureStealth ("Infiltration") |

### Other

- Game window class: `ConvictionUnrealWWindowsViewportWindow`
- Map detection without memory reads: hook `CreateFileA/W` in the exe's IAT and watch for `UMDS\<map>.umd` (used by ConvictionRPC, see `mods/RPC/src/ConvictionRPC.cpp`)
- Character models: `CHARM-COOP-scUSA.coop_AmericanSplinter`, `CHARM-COOP-scRU.coop_RussianSplinter`

## Console command handler (`l3d-*`)

The handler is at **0x78C675**; it sets `esi = l3d::GetOptions()`. Each command toggles (xor 1) a byte or parses a value into an Options field. Full table: [lead3d-renderer.md](lead3d-renderer.md#l3doptions-field-table).

- `l3d-toggle-ao` calls `0x787601` with argument 2
- `l3d-stream-stats` string at 0x10B6254
- The capture-images function at **0x78A6CF** sets Options +0x105, +0x106 (name), +0x40, +0xD5=1, +0xD8=1, +0x117=0, +0x2E=0, +0xD0=0, +0x120=0, so it renders full LOD with no distance fade.

## Debug key bindings (via `convictioninputsretail.ini` in the UMD)

These console commands work when bound (an input-INI edit; see [current-ini-edits.md](current-ini-edits.md)): `l3d-post`, `Invisible`, `Invincibility`, `LOADINITIALCHECKPOINT`, `ToggleFreeFixCam`, `FIXCAM`, `CycleTestCameras`, and any `l3d-*` / `vidopt-*` command.

## Cheat-table offsets

See [cheats.md](cheats.md#cheat-engine-table-offsets) for health (`[[pawn+0x668]+0x50]`), ammo (`+0x82C`), recoil (`+0xCA0`), AI detection branches and the challenge struct.
