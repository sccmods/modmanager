# Widescreen (ConvictionWidescreen)

HUD, PiP, cutscenes and videos for 16:10, 21:9, 32:9 and 4:3 screens. View only: the INI is all `local`, and nothing touches sim ticks, input or RNG.

**Status: built, not tested in game.**

## Design

| Part | What | Live |
|---|---|---|
| HUD box | The device's multi-monitor mode is always on. The HUD rect (+0x114 x, +0x118 y, +0x11C w, +0x120 h) becomes a centred 16:9 box, so the 3D view fills the backbuffer while Flash keeps an undistorted 16:9 stage. Before the setup runs, the triple-screen INI fields are neutralised (+0x104 = 0, +0x108 = 99.0, +0x10C = 0). Fullscreen no longer boxes the backbuffer to the desktop aspect (0x46E582). The generic viewport remap into the HUD rect is off (0x789E1A). The rect is re-checked every Flash frame (window resizes, split screen). | on/off: restart |
| HUD spread | HUD movies (`HUD_Single`, `HUD_Multi`) get a full-screen GViewport (ExactFit). `_root` is then scaled and moved so root units land on the old 16:9 box again (`_xscale = w/BW`, `_x = L·SW/BW`). Edge clips move out by the distance between the box edge and the HudAspect area. Full-screen effects (BlackFlash, SuppressionHalo, HealthFeedback) are scaled about the screen centre by BW/w, BH/h. Bookkeeping lives in our memory: a value the game rewrote (it differs from the one we last wrote) becomes the new original. | yes |
| PiP | After either PiP setup (vtbl 0x10A9A18 hidden, 0x10A9A1C shown), the native layout (7.5 % / 7.2 % offset, 20 % size, relative to the whole viewport) is mapped into the HudAspect area. The slide distance is the new width + 4, and the hidden x is −width, as the game does it. PiP_Bar follows it with anchor (−1, −1). | next PiP |
| FOV | Projection call 0x87C271. Above 16:9 the native Hor+ is used. Below 16:9: during cutscenes with bit 1 the 16:9 horizontal FOV is kept (letterbox), otherwise with HorPlus the result is `atan(tan(a/2)·0.5625·aspect)` (the game's own formula, now also below 16:9), else vanilla. | yes |
| Cutscene detect | Camera mode step call 0x5BA5A4. After it, camera+0x28 → entity+8 == 7 means a cinematic. A shot stays active for 250 ms after it was last seen, and is reset when `3d_sp_pause` / `3d_mainmenu_1024` get a viewport. | — |
| Bars | LeadD3DRender Flash pass +0x2620. `cmp byte [Options+1F8h],0 / je` becomes `call stub / jmp +0x2656`. The pass is never clipped to the HUD rect, and during a cutscene the stub clears the letterbox (bit 1, below 16:9) or pillarbox (bit 2, above) rects of the current render target to black. It runs on the render thread after the 3D frame and before the HUD, so subtitles stay visible. | yes |
| Boot videos | Call 0x411B5D to the boot/loading video draw 0x4117DC, cdecl `(dev, a2, videoW, videoH, x, y, sx, sy, 1.0, 0)`. x/y/sx/sy are refitted to the whole backbuffer with the video's own aspect. The caller clears the screen first, so the bars are black. | yes |
| In-game videos | LeadD3DRender +0x3E5A (D3DVideoRenderer draw, thiscall `(r, float* quad)`), 11-byte prologue trampoline. When quad[5] (target) is null, the clip-space quad is shrunk about its centre to the video aspect (r+0x1C / +0x20), then restored after the draw. | yes |

Split screen (mods\Splitscreen): when engine+0x210 (second viewport) or the engine flag 0x1FC & 0x100 is set, the HUD box goes off (+0x110 = 0, rect = whole backbuffer), the FOV hook calls the original, and bars and spread pass through. Splitscreen's own layout, FOV multiplier and menu-width patch stay untouched (no shared sites: it uses 0x5B3312 inside the camera step, we use the call to it at 0x5BA5A4).

Windowed (mods\Windowed): a resize goes through SetRes → 0x46ED4D, so the box is rebuilt. Windowed wraps the SetRes vtable slot and 0x46ED09. We never touch either.

DesyncFix patches the x87 trig inside 0x87B6B6. We only redirect the call to it and still call it above 16:9.

Fusion Fix installed (`scc::FusionFixPresent`): nothing is installed (log line).

## Addresses (retail 1.04, bytes checked before each patch)

| Site | Bytes checked | Change |
|---|---|---|
| 0x46ED4D call SetupMM 0x46E1DF | `E8 8D F4 FF FF`; fn `55 8B EC 83 EC 20 53 56 8B F1 8B 86 D4 00 00 00 33 DB` | call → wrapper |
| 0x46E582 fullscreen aspect (fn 0x46E571) | `74 73 39 3D 7C 21 3A 01 F3 0F 2A 86` | 74 → EB |
| 0x789E1A call IsMultiMon 0x787857 | `E8 38 DA FF FF 3B C3 89 45 3C 0F 84` | `33 C0 90 90 90` |
| 0x87C271 call FOV 0x87B6B6 | `FF B0 DC 00 00 00 D9 45 28 FF B0 D8 00 00 00 51 D9 1C 24 E8 40 F4 FF FF` at 0x87C25E; fn `55 8B EC F3 0F 2A 45 0C …` | call → Hook_Fov |
| 0x5BA5A4 call camera step 0x5B32D0 | `8B CB E8 27 8D FF FF` at 0x5BA5A2; fn `55 8B EC 83 EC 1C 53 8B D9 8B 4B 28 8B 01 FF 90 B4 00 00 00 83 F8 01` | call → wrapper |
| 0x858F12 GViewport ctor (render loop 0x858E9D) | `8D 4D C0 E8 4D F3 FF FF 8B 4F 28 8B 01 8D 55 C0 52 FF 50 50` at 0x858F0F | call → stub (saves edi = movie) |
| 0x858FB8 GViewport ctor (one movie 0x858F56) | `8D 4D C4 E8 A7 F2 FF FF 8B 4F 28 8B 01 6A 02 FF 50 58` at 0x858FB5 | same |
| 0x85830D / 0x858342 Flash lock / unlock | `56 57 33 FF 8B F1 FF B6 2C 01 00 00` / `FF B1 2C 01 00 00 FF 89 30 01 00 00` | called around GFx access (manager = engine+0x58) |
| 0x10A9A18 / 0x10A9A1C PiP setup slots | `34 BF 76 00` / `D3 C0 76 00`; fns 0x76BF34 / 0x76C0D3 `55 8B EC 51 51 53 56 57 8B F1 E8` | slot → wrapper |
| 0x411B5D call boot video draw 0x4117DC | `FF 35 90 3D 38 01 E8 7A FC FF FF` at 0x411B57; fn `55 8B EC F3 0F 10 4D 28 83 EC 70 53 56 57 8B 7D 2C 85 FF 74 05` | call → wrapper |
| LeadD3DRender+0x2620 Flash pass | `38 98 F8 01 00 00 74 2E D9 E8` | `E8 <stub> EB 2F 90` |
| LeadD3DRender+0x3E5A video draw | `55 8D 6C 24 8C 81 EC 74 01 00 00 53 56 57 89 4D 28 E8` | jmp → hook, 11-byte trampoline |

Other facts used (read-only):

| What | Value |
|---|---|
| UD3DRenderDevice* | `[0x14291C8]`; vtbl 0xF4979C: +0x7C safe rect (+0xF4..+0x100), +0x8C IsMultiMon (+0x110), +0x90 HUD rect (+0x114..+0x120) |
| Backbuffer size | device +0xD4 / +0xD8 |
| Flash size helper 0x8588BF | multi-mon → HUD rect size, else safe rect; GViewport = that size centred in the buffer |
| GViewport | {BufferW, BufferH, Left, Top, W, H, scissor ×4, Scale, Aspect, Flags}, ctor 0x858264 `ret 1Ch` |
| Game Flash movie | +4 path (char*), +0x20 desc (+8 stage w, +0xC stage h, ints), +0x28 GFxMovieView*; wrapper vtbl 0x10DE5D4 (+0x68 get float, +0x7C set float) |
| GFxMovieView | vtbl +0x2C SetVariable(path, const GFxValue*, 1), +0x30 GetVariable(GFxValue* out, path); GFxValue {type, pad, double}, type 3 = number, the game asks with 0x13 |
| PiP | mgr +0x4BC vp (engine+0x214), +0x4D0 slide (= w + 4), +0x4D4 h, +0x4D8 y, +0x4DC shown x, +0x4A8 progress; slide x = p·(shown + d) − d (0x76EC1F) |
| D3D device | IDirect3DDevice9 vtbl: +0x98 GetRenderTarget, +0xAC Clear, +0xBC SetViewport, +0xC0 GetViewport |
| Constants | 0xF3B9D8 = 16/9, 0xF3BB3C = 0.5625, 0x1001CC8 = π/360, 0x10DFBAC = 360/π, 0x10D8A50 = 4.0 |

## In-game test checklist

Nothing below has run in game.

1. Log `scripts\.log\ConvictionWidescreen.log`: every hook line says installed, with no "differs" lines. Two lines come from LeadD3DRender.
2. 16:9: everything looks vanilla, with no HUD rect log line except `box 0,0 WxH`.
3. 21:9 and 32:9: the 3D view fills the screen. HUD corners sit at the screen edges (HudAspect=Auto), or in a centred 21:9 / 16:9 area. No stretched text. Mark/LKP chevrons sit over their targets.
4. 16:10 and 4:3: no black bars in gameplay, and the view height matches 16:9 (HorPlus=1). The HUD reaches the top and bottom edges.
5. Damage vignette, flash-bang and suppression cover the whole screen (StretchEffects=1) and stay inside the box with 0.
6. Sticky cam / camera remote PiP: it slides in from the left edge and stays inside the HUD area. The PiP bar sits on the PiP.
7. Cutscenes: black bars at the sides (wide screens) or top and bottom (narrow ones), with the framing as on 16:9. Subtitles stay visible. The bars disappear in gameplay and in the pause menu.
8. Boot logos and loading videos: correct shape, black bars. In-game videos (TV screens, briefings): correct shape.
9. Change HudAspect, StretchEffects, CutsceneBorders and VideoFit while playing. Each applies within a second.
10. Windowed: resize the window between 16:9 and 21:9. The HUD follows.
11. Split screen (ConvictionSplitscreen): both halves look as without this mod. The log says `off (split)`.
12. Co-op: two PCs with different screens and settings stay in sync through a whole map.
13. Menus: mouse clicks still hit their buttons.
14. With Fusion Fix installed, the log says this mod steps aside.

## Open questions

- Hidden off-stage clips: with the full-screen HUD viewport, a clip the game parks just outside the stage could show up in the side areas. The mitigation would be a per-clip list, not a blanket viewport.
- Clip names: the `_root.<name>` paths identify HUD clips. If a name differs in the shipped .gfx, that clip just stays in the box (lookups fail quietly). A HUD .gfx dump would confirm them.
- Menu background stretch (`_root.Background.BG`, the FlashMenuRenderer dim tile 0x8D735B, BeginDisplay 0x8D721D) is not done. Menus stay in the 16:9 box as in vanilla, because a full-screen menu viewport would need the mouse mapping changed too.
- Does the bar clear see the backbuffer? The stub clears the current render target before the Flash pass. If a mode composites Flash from an offscreen target, the bars land there instead (still black, but maybe scaled).
- The cinematic test is entity+8 == 7. Interrogations and scripted cameras may or may not count as type 7.
- PiP layout reads the client's first viewport. It isn't re-laid when HudAspect changes while the PiP is open.
- The x87 projection path (0x87B6B6) is patched by DesyncFix for determinism. Our Hor+ below 16:9 uses CRT tan/atan. This is view only, and vanilla already gives each screen shape its own FOV.
