# Split screen (ConvictionSplitscreen)

Local two-player split screen in one game, offline. Targets retail 1.04 only. Source: `mods/Splitscreen/`. **Nothing here has run in game yet.**

## Design

- **Start.** CO-OP gets a SPLIT SCREEN connection type (id 2). The game's own `InitMPConnection TYPE=SPLIT` branch sets the pre-game manager's split flags. The mod watches those flags after every menu command and starts or ends its session.
- **Session start.** If the net flag is set, the session is refused. Otherwise:
  - P2's profile is signed in to slot 1 (`pm+0x234`).
  - vp1 gets a real second UInput at `+0x60`, built the way the UViewport ctor builds its own.
  - Input ids are set: P1 = 0, P2 = 1.
  - From here the game's 360 lobby code runs as is.
- **Session end.** It ends on UnInit or another InitMPConnection (split flag cleared), on a networked LoadMap, or on a story map (mode 0).
  - vp1 vtbl+0xE4 removes the second input.
  - The ids go back to -1 and the pad tables are restored.
- **Input.** Every split player's input carries its virtual pad id, the same as its profile slot (the PEC at 0x5189A5 uses the id as the profile index).
  - XInputGetState/SetState (IAT) map virtual id → `Player1`/`Player2` XInput user. KB/M gets "not connected".
  - `is-XInput[id]` is forced on. The acquired byte is cleared when there is no DI device (avoids a null Unacquire).
  - The pad gate passes while the window is foreground.
  - The DI poll is skipped.
  - In game the lobby's second input on vp1 is skipped, because P2 reads through vp2's own input.
  - Keyboard and mouse stay with vp1.
- **Pause.** P2's START edge, in game, posts Esc (WM_KEYDOWN/UP) to the game window and is masked from P2's state.
- **Layout.** The call to the game's halving (0x798577) is replaced with an absolute layout from GetClientRect of the game window:
  - Side by side (`Vertical`) or top / bottom (`Horizontal`).
  - It is re-checked every 250 ms from P1's input read. A window, resize or Alt+Enter change re-lays out, and there is no width creep.
  - The menu-size doubling at 0x858E1D follows the layout (`+4` width / `+8` height).
- **Map URL.** During a session the LoadMap `?splitscreen` test returns 1 for non-entry, non-story maps, so the split survives map changes inside co-op. A story map ends the session.
- **FOV.** The split multiplier (0x51AF67) has three cases:
  - `FOVMultiplier` > 0: that value.
  - AUTO side by side: the game's value. This is ConvictionCamera.ini `m_splitscreenFOVmultiplier`, which Sights edits.
  - AUTO top / bottom: the game's value / 0.7.
- **Safety.**
  - Every site is byte-checked.
  - Core hooks install all or nothing.
  - The menu entry, FOV and menu height hooks are optional.
  - Nothing acts while `0x142DFC4` != 0.
  - The mod steps aside when `scripts\SplinterCellConviction.FusionFix.asi` exists and its INI has `[SPLITSCREEN] Enable` != 0.
  - `ConvictionReload` re-reads everything but `Enabled` (restart).

## Addresses (1.04)

| What | Address | Notes |
|---|---|---|
| Pre-game menu command | vtbl 0x11ACE64 +0x2C → 0xD7C2EA | thiscall(mgr, cmd, args, int) ret 0xC; split flags mgr+0x2F8 / +0x300 (set 0xD7CF10, cleared 0xD7CE78 / 0xD7CDB7) |
| GetConnectionTypes | 0xD7E679; mid-hook 0xD7E83C `68 D4 DA 1A 01` → 0xD7E841 | labels TArray<FString> ebp+0x44 (AddItem 0x444F8B), ids ebp+4 / availability ebp+0x34 (AddItem 0x457A2D), PLAYERMATCH ebp+0x7C |
| Localize | 0x445AEA cdecl(sect, key, "Localization\\Menus", 0, 0) | `CONNECTIONTYPE.SplitScreen` |
| UWindowsViewport vtbl | 0x10EAB3C | +0x60 rumble 0x8EFD29, +0x68 ReadInput 0x8F0A90, +0x8C fullscreen, +0x90 resize, +0xD0 main-pad assign 0x8EFE6D, +0xE4 remove 2nd input, +0xE8 init |
| UViewport fields | | +0x54 input class, +0x58/+0x5C input, +0x60 2nd input, +0x64 inputs TArray, +0xD8/+0xDC size, +0xE8/+0xEC origin, +0xF0/+0xF4 full size, +0x3F4 window (+4 HWND), +0x414 focus |
| UInput | vtbl 0x10C195C | +0x60 Init(vp), +0xA4 / +0xA8 get / set pad id (+0x52CC) |
| Input construction | StaticConstructObject 0x44D2AC, transient package 0x4489DE, warn device [0x1265ED8] | as in the UViewport ctor 0x84AB58 (0x84AC4D) |
| Pad gate | 0x8F0009 (callers 0x8F0B7C, 0x8F1090 keep edx) | replaced by a jmp to a stub |
| DI poll | call 0x8F0BB7 → 0x8EFE88 | non-zero → XInput read |
| Pad tables | 0x1430E34 is-XInput[2], 0x1430E28 DI device[2], 0x1430E18 acquired[2], 0x1430E4C pad count, 0x1430E1A main pad | only 2 slots |
| XInput IAT | 0xF29B20 GetState (ord 2), 0xF29B24 SetState (ord 3) | XINPUT1_3 |
| Engine | GetEngine 0x792C63; +0x44 client (+0x2C viewports), +0x1FC & 0x100 split, +0x210 vp2, vtbl+0x1F0 profile manager, +0x128 local controller 0x796F8A | |
| Layout | call 0x7A187A → 0x798577 | client vtbl+0x7C new viewport, TArray remove 0x824DB6, resize 0x849ACC |
| LoadMap split option | call 0x7A083F → HasOption 0x871DFB; IsEntry 0x872422 | |
| Session mode | Session::GetInt 0x845154 (idx 3), g_pSession [0x142DFB8] | 0 = story |
| Profiles | pm vtbl 0xF3BD9C +0x14 SignIn(FString*, slot, 0); GetProfile 0x790A89; slots pm+0x230 / +0x234 | |
| Split FOV | 0x51AF67, calls 0x5B3312 / 0x5BA3F4 | cam+0x25AD8 != 0 = not split |
| Menu size | 0x858E1D `D1 66 04` | `D1 66 08` doubles height |
| Selector owner | UPlayerActionSelector +0x44 = controller (init 0x765143) | used by NonLethal |

## Other mods with two players

Done:
- **NonLethal**: in split screen the knockout key goes only to the selector whose controller is GetLocalController (player 1). Solo is unchanged.

Already fine:
- **Cheats, Taser, Whistle**: they act on GetLocalController, so only player 1 gets them. Split screen is offline, so there is no desync.
- **ShadowGlow**: it handles every player pawn.
- **Sights**: its `SplitscreenFOVMultiplier` is what AUTO uses side by side.
- **Windowed**: resizes are re-laid out by this mod.

Checklist (not changed):
- **Sonar**: renderer-global. Both views get one player's sonar state; check which.
- **NoMarkExecute**: the HUD counters are hidden per call. Check that both HUDs hide them.
- **Cheats, Taser, Whistle, NonLethal keys for player 2**: a pad binding or a second key set would be needed.
- **Checkpoints**: the reload keys act on the whole game. Fine, but both players respawn.
- **Smooth / frame interpolation**: only one camera is smoothed per frame. Check both views.
- **RPC**: shows one player.

## In-game test checklist

1. Log: `Core hooks installed`, `Menu entry hook installed`, `FOV multiplier hook installed`, no `Unexpected code`.
2. CO-OP shows SPLIT SCREEN; the log shows `Connection type SplitScreen (id 2) added`.
3. Pick it: `Split session started`, `Player 2 profile ... signed in to slot 1 (ok)`, `Lobby inputs: ...`. P2's pad navigates the lobby. P1 KB/M still works.
4. Start a mission or Deniable Ops map: `Layout (map load): side by side ...`, `Split match: both viewports active`. Each pad moves only its own Sam. P1 KB/M moves P1.
5. Rumble: each pad rumbles only for its own player.
6. P2 START opens the pause menu; P1 Esc / START too. Can P2 navigate the pause menu?
7. Alt+Enter / F11 (Windowed) and a resolution change: halves stay exact (log `Layout (size changed)`).
8. `Layout=Horizontal` live (mod menu): top / bottom, menus scaled, FOV wider.
9. HUD: both split HUD movies in both layouts (top / bottom is the risky one).
10. Back to the menu, start another split map: `New menu manager ...: split flags restored` if needed, the split still works.
11. Leave split, play online or LAN: no split, `Split session ended`.
12. Challenges / Deniable Ops with P2's profile: no crash at challenge map start (0x580F8C).
13. A story map from the split lobby: it loads single and the session ends.
14. P2's profile file `<Player2Profile>@profile.sav` is created and saved.

## Open questions / assumptions

- Can P2 navigate the pause menu? Only START → Esc is wired, and pause input may only read vp1's main input.
- Pad vs KB/M HUD prompts per player (PC+0x604 & 2) are not handled.
- SignIn of slot 1 is called directly. Its UI events, and whether P2's profile is saved at the end, are unknown.
- Re-arming a new pre-game manager after a split match is a guess (the flags start at 0 on a new manager).
- Re-layout runs inside P1's ReadInput. The game itself lays out only at LoadMap.
- Esc through WM_KEYDOWN assumes the game's key-down path takes posted messages for vp1.
- vp2+0x388 (the gate's second test) is not set by us, and the gate stub doesn't need it.
- No story-map split. No KB/M for P2. No challenge-map guard.
