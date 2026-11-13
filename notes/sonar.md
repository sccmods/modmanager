# Sonar goggles (renderer side)

LeadD3DRender.dll timestamp 0x4C097A39. Addresses are RVAs (the DLL is relocated at runtime). Lead3DEngine addresses use its preferred base 0x10000000.

## Sonar state

- `byte [[view]+0x6198]+0x1B4` = sonar on. Read by `+0x2C382` (`mov eax,[ecx]; mov eax,[eax+0x6198]; mov al,[eax+0x1B4]`), and copied to `view+0x642C` at `+0x2CC0` (function `+0x2B3E`).
- Read the source byte for compatibility with other sonar effects.
- Pass objects keep the view pointer at +0 (`[pass]` = view). In the post composite, the pass is in `esi`.

## Sonar overlay pass `+0x2E3E7`

It skips itself when `[[view]+0x6198]+0x148 & 0x1B` is set or `view+0x6410 == 0`. It draws named object lists through thiscall **`+0x2DF62`** `(list, name, a, b)`, `ret 0x10`. The name argument isn't read.

| Call | Name (string RVA) | List | Probably |
|---|---|---|---|
| `+0x2E4E1` (`+0x2DD62`) | DrawVisibleOpaque (0x4A0FC) | |  |
| `+0x2E545` (`+0x2DE4B`) | DrawVisibleTransparent (0x4A0E4) | | |
| `+0x2E5AF` (`+0x2DF34`) | DrawBlockers (0x4A0D4) | | |
| `+0x2E637` | DrawSonarVisible (0x4A0C0) | this+0x24 | character silhouettes (through walls) |
| `+0x2E752` | DrawGlowingNpc (0x4A0B0) | this+0x30 | enemy glow, colour/intensity at this+0x70 / +0xA0 |
| `+0x2E788` | DrawGlowingCiv (0x4A0A0) | this+0x3C | civilian glow |
| `+0x2E7BE` | DrawGlowingObj (0x4A090) | this+0x48 | object glow |
| `+0x2E90E` | DrawAlwaysGlowingObj (0x4A078) | this+0x60 | |

Each list call is `68 <abs32 name> 8D 43 <list> 50 8B CB E8 <rel32>`. The `push` operand is relocated, so compare it with `base + string RVA`.

The "Probably" column comes from the names. In game, hiding DrawSonarVisible + DrawGlowingNpc still left guns glowing, so the guns are in DrawGlowingObj or DrawAlwaysGlowingObj (not yet narrowed down).

## PostOptions "Sonar" group (Lead3DEngine reflection 0x1000CFE0–0x1000D800)

Colours are 3 bytes. Floats otherwise.

| Off | Field | Off | Field |
|---|---|---|---|
| 0x10C | Sonar wave speed | 0x138 | Visible wave intensity |
| 0x110 | Sonar wave noise size | 0x13C | Visible wave width |
| 0x114 | Sonar wave noise speed | 0x140 | Invisible persistence color |
| 0x118 | Sonar wave range | 0x144 | Invisible persistence intensity |
| 0x11C | Sonar wave width scale | 0x148 | Invisible persistence duration |
| 0x120 | Sonar view distance (read at `+0x2E644`) | 0x14C | Invisible wave color |
| 0x124 | Sonar fog color | 0x150 | Invisible wave intensity |
| 0x127 | Visible normal color | 0x154 | Invisible wave width |
| 0x12C | Visible normal intensity | 0x158 / 0x15C | Glow color / intensity |
| 0x130 | Visible texture factor | 0x160 / 0x164 | Glow color / intensity for civilians |
| 0x134 | Visible wave color | 0x168 / 0x16C | Glow color / intensity for objects |
| | | 0x170 | Glow duration |

The full PostOptions table (Color Controls, Fog Override, DoF, Tonemapping, Bloom, Prototype Exposure 0xB4, Wave, Noise) is in [lead3d-renderer.md](lead3d-renderer.md) "Bloom". This file only adds the Sonar group.

## Post composite constants (function around `+0x25400`)

Composite shaders' CTAB: `cTexelSize` c0, `cExtractTerms` c2, `cMiscTerms` c8, `cTint` c9, `cMaskColor` c10, `cBloomWeights` c11, `cNoiseTerms` c22, `cNoiseOffsets` c23, `cLevelsScale/Bias/Gamma` c25/c26/c27, `cBloomSettings` c31, `gColorControl` c32, `cHdrControl` c160; `bPost` b0, `bBloom` b1, `bNoise` b2, `bNoiseLum` b3, `bWaves` b4.

| Call | Register | Value |
|---|---|---|
| `+0x25478` | c8 | (Saturation+1, Contrast+1, 0.5 − 0.5·(Contrast+1), PostOptions+0xE0 / view+0x6230) |
| `+0x255BB` / `+0x255CE` / `+0x255E1` | c25 / c26 / c27 | levels scale (1) / bias (0) / gamma, built from PostOptions +0x90 / +0x9C / +0xA8 by `+0x2501B` when the levels flag is set |
| `+0x25689` | c9 | Tint (PostOptions+0x2C bytes, converted) · Exposure (+0xB4), alpha |
| `+0x256E0` | c10 | mask colour bytes +0x30 / +0x31 ·(1/255), +0x34, +0x38 |
| `+0x25728` | c22 | noise (+0x104, +0x108, +0x100, 0) |

The c8, c9 and c22 calls are `8B 03 8B 08 6A <reg> 50 FF 91 B4 01 00 00`. The levels calls are `8B 03 8B 08 6A 01 8D 55 <x> 52 6A <reg> 50 FF 91 B4 01 00 00`.

End of the composite pixel shader (ps_3_0, disassembled with `scripts/sonar-re/psdis.py`):

```
x = min(c2.w, scene * tonemap)            // plus bloom when b1
if (b0 bPost) {
  if (b2) x += noise * c22.z              // film grain, added before the tint
  x = lerp(dot(x, (0.3, 0.6, 0.1)), x, c8.x) * c8.y + c8.z
  x *= c9                                 // tint * exposure
}
out = pow(saturate(x * c25 + c26), c27)   // levels: always applied
```

So c9 only applies when the level's post filters are on, and it scales the noise too. A gain on c25 always applies, and gamma (c27) is what brightens dark areas.

## Overlay pass render-state sequence (for a future heat / thermal highlight)

Decoded from the `+0x2E3E7` disassembly (`scripts/heat-re/hdis.py <dll> <startRVA> <endRVA>`). Device vtable: `+0xE4` SetRenderState, `+0xAC` Clear, `+0x178` SetVertexShaderConstantF, `+0x1B4` SetPixelShaderConstantF. `[ebx+4]` is a material/technique context; its bytes +0x4C..+0x4F pick shader variants.

1. VS c214 `gSonarDrawScale` = (1,1,1,1). `view+0x631C` = 1 while the pass runs.
2. **DrawVisibleOpaque** (`+0x2DD62`, list this+0x0C): ALPHABLEND 0, ZWRITE 1, COLORWRITE 7. Ctx 4C=0 4D=0 4E=1. .
3. **DrawVisibleTransparent** (`+0x2DE4B`, this+0x18): ZWRITE 0, ALPHABLEND 1, SRC=SRCALPHA, DEST=INVSRCALPHA. Ctx 4C=1 4E=0.
4. Steps 4 and 5 only run when `[[view]+0x6198]+0x1CC` is set. Clear Z+stencil, then **DrawBlockers** (`+0x2DF34`, this+0x54): depth only (COLORWRITE 0, ZWRITE 1).
5. **DrawSonarVisible** (`+0x2DF62`, this+0x24): ZWRITE 0, COLORWRITE 7, ALPHABLEND 1, **SRC=DESTCOLOR, DEST=ONE**, so out = dest·(1+src). Ctx 4C=0 4D=1 4E=1, `[ebx+4]+0x2C` = 0. `+0x2C3D8(this+0x1E4)` runs before it, and `+0x2C3D8(this+0xE4)` runs before step 2.
6. PS c13..c15 `cGlobalParams` ← this+0xB4 (3 regs, `+0x2E6E9`). Built from the PostOptions Sonar view distance (+0x120, clamped) via `+0x2C273` into this+0xD4.
7. Glow lists: SRC=ONE, DEST=ONE (additive). Ctx 4D=0 4E=0 **4F=1** (glow variant). Each list first calls `+0x2D01A(this+0x264, colour, intensity)` (colour/intensity: NPC this+0x70/+0xA0, civilian +0x80/+0xA4, object +0x90/+0xA8; always-glowing uses a built table and intensity 1).
8. Restore: COLORWRITE 0xF, ZWRITE 1, ALPHABLEND 0, `view+0x631C` = 0, then `+0x2C391`.

Per-object draw inside `+0x2DF62`: the optional `+0x2D140(obj)` (arg b ≠ 0), `+0x2D0C8(a, 1 − obj+0x178)` when a ≠ 0 and `obj+0x24 & 0x40` is clear, then `+0x2DC73([this], obj)` if `obj+0x24 & 0x10`, else `+0x2DA52([this], obj, [this+4])`.

Sonar vertex shaders (CTAB contains `gSonarDrawScale` c214; static 0x9CF28, skinned 0x9D238, morph+skinned 0x9D838, wind 0x9E078, and others at 0x9E608 / 0x9E928 / 0x9EF60 / 0x9F818). They scale the local position by c214·c4 (gDrawScale), skin with gBones c44+, and output only:
- `o1` texcoord = (uv0, uv1) · c0
- `o2` texcoord1 = **world position** (c5..c7 = gLocalToWorld), w = 1
- `o3` texcoord2 = screen-projected position (for sSceneDepth lookups)

They output **no normal**. A fresnel/rim term therefore needs either a replacement VS that also outputs the skinned normal (the skinned VS reads `dcl_tangent v3` / `dcl_binormal v4`, but those `.w` components feed the wind/cloth offset, c23 gForces), or a face normal from `normalize(cross(ddx(o2), ddy(o2)))` in a replacement PS. That PS would also need distance = `|cViewPos(c33) − o2.xyz|` to cool the colour with range. The world sonar PS (0x2CAB78, `cWaveParams` c22×8, sNoiseTex s1, sSceneDepth s2) already computes that distance.

Not found yet: which pixel shader the characters use in DrawSonarVisible. No embedded PS CTAB names it, so the next step is a runtime log of `SetPixelShader` / `GetFunction` while the list draws. A heat / thermal highlight was not pursued past this point.

## Sonar pulse (Conviction_game.exe, base 0x400000)

The goggles are script class `GI_SonarGoggles` (echelon.u export 8336, ScriptText stripped), native `AGI_SonarGoggles` (vtable **0xFC863C**). Export names are packed FNames (19-bit index + 13-bit number), so a naive int32 name read breaks on numbered names.

Class defaults: m_fSonarRadius 30, m_fFullEnergyLevel 30, m_fUsingEnergyRate 3, m_fRechargingEnergyRate 1, m_fInitialUsageEnergy 9, m_fInitialUsageTime 3, **m_fSonarFXInterval 1.0**, m_sSonarWaveSound = `Play_sfx_sonic_goggles_scans`, six m_arSonarHitsSounds.

| Address | What |
|---|---|
| vt +0xA4 **0x545F73** | Tick `thiscall(float dt, int)`, ret 8. When on (+0x7EC bit 0), it drains energy (+0x84C, rate +0x808, delay +0x800), then calls **0x545B40(dt)** at **0x546021** |
| **0x545B40** | Sonar FX, `thiscall(float dt)`, ret 4. Viewer = `[pawn+0xA24]+0x430` (or 0x797DB0 in co-op), state `[viewer+0x164]`: +0x30 wave active, +0x1C, +0x34 range. While a wave runs or timer +0x80C > 0: the timer counts down, radius +0x850 = min(range, 0x84933B(viewer)), and pawns in `[[pawn+0x130]+0xC64]` (count +0xC68) inside the ring get 0x87D941 (sonar mark) plus hit sound `[+0x824 + i*4]` (up to 6 hits, count +0x840). Otherwise it starts a new wave: emission = pawn location → +0x858, **0x8490F1(&emission, …, viewer)**, plays **m_sSonarWaveSound +0x820** via vt +0x320 (unless pawn+0x64 bit 28), timer = interval +0x810, hits = 0 |
| 0x545E55 | Toggle `thiscall(byte on)`: energy check (+0x7F4 vs +0x84C), sounds +0x814/+0x818/+0x81C, then 0x545DD9 (on) / 0x545A90 (off), then vt +0x6B8 (GOGGLE_ON / GOGGLE_OFF event) |
| 0x545DD9 | Activate: pushes PostOptions layer "Gadget_SonarGoogle" (0x833357), 0x848FF7(1, viewer) sets sonar mode, timer = 0, and calls **0x545B40(1.0)** at **0x545E4D**, so the first pulse fires immediately |

The ~10 s period is the wave's travel time (PostOptions Sonar wave range / speed) plus the 1 s interval.

The water bug (MafiaClub canal): with sonar on, water showed as a flat bright sheet with the white wave arc on it. That is the overlay pass's **DrawVisibleTransparent** (+0x2E545 → +0x2DE4B) repainting transparent surfaces with the sonar view material (PS 0x2CAB78: distance shading, wave ring, alpha from the diffuse texture, sSceneDepth texkill) over the normal render.

## ConvictionSonar

Source: `mods/Sonar/`.

- `[Highlight]`: redirects the five list calls to stubs that skip a list when it is hidden. By default it hides the silhouettes, enemy glow, DrawGlowingObj and DrawAlwaysGlowingObj (the last two because of the glowing guns, see above).
- `[NightVision]`: while sonar is on (faded over `FadeTime`), it changes these uploads:
  - c25 rgb scaled by `Exposure · (Red, Green, Blue)`
  - c26 rgb plus `Lift · colour`
  - c27 rgb scaled by `Gamma`
  - c22.z scaled by `Noise`
  - c8.x scaled by `Saturation`, c8.y scaled by `Contrast`, c8.z recomputed
  - One naked stub serves all five sites.
  - Scaling c9 (tint · exposure) instead barely brightens the scene and amplifies the grain, because c9 applies after the noise (see the shader above).
- Night-vision bloom: c11 `cBloomWeights` at `+0x274AF` × `BloomIntensity · (BloomSmall, BloomMedium, BloomLarge)` (defaults 1.5 · (1, 0.5, 0.25)), so lights get a stronger but tighter glow and less wide haze. ConvictionBloom hooks the same call. ConvictionSonar waits up to 10 s for it to patch first (when `ConvictionBloom.asi` is loaded), then points the call at its own stub and forwards to ConvictionBloom's stub. The bloom stub uses the blend from the composite hook, which can be one frame old.
- `[Sonar]`:
  - `HideSonarMaterial` (default 1) skips DrawVisibleTransparent (+0x2E545, its own stub because that call has 3 args).
  - `DisablePulse` (default 1) redirects exe calls 0x546021 and 0x545E4D to a stub that skips 0x545B40. That removes the wave, the scan sound and the hit pings, and the wave no longer sonar-marks enemies. It's installed in DllMain, checked against the 0x545B40 prologue `55 8B EC 83 EC 18 53 8B D9`.
  - Both keys live-reload.

- `[Sonar] EnhancedVision` (default 0, live). Compared first: HideSonarMaterial skips DrawVisibleTransparent and DisablePulse the exe pulse, so nothing here duplicates them. Four single-caller calls become stubs (each prefix and callee verified, all four or none):
  - +0x2781A (`83 C4 1C 8B CE E8` → +0x2581C, thiscall, plain ret): movement distortion, skipped.
  - +0x2CB8 (`8D 8E BC 6D 00 00 E8` → +0x2C382 = `8B 01 8B 80 98 61 00 00 8A 80 B4 01 00 00 C3`): the sonar byte stored at view+0x642C (read at +0x18CE, +0x214C2, +0x21514, +0x2670E, +0x268CE). Recorded, 0 returned.
  - +0x3643 (`8D 8F BC 6D 00 00 E8` → +0x2E3E7): the overlay pass runs only while the recorded byte is set. The call is skipped unless the byte is set; the pass still checks +0x6410.
  - +0x2E4E1 (`push "DrawVisibleOpaque"` (RVA 0x4A0FC) `57 8D 43 0C 50 8B CB E8` → +0x2DD62, ret 0xC): the opaque sonar repaint, skipped. It's the twin of HideSonarMaterial's transparent list.
  - view+0x6410 is the vision-mode byte the material setups read (+0x1A4A3 … +0x2F527, 56 readers); it is not touched.
- `[Highlight] HideLastKnownPosition` (default 0, live): entry hook on exe **0x57102A** (`53 56 8B F1 F6 86 98 0A 00 00 10 57 74 18`, 11-byte trampoline), thiscall(pawn, int visible), ret 4; always passes visible = 0. Callers 0x5710E4, 0x58C1DF, 0x58FEBE, 0x58FF1D. On a change the function sends `LKP_VISIBLE` / `LKP_HIDDEN` (0x100B19C / 0x100B190) via 0x7E3358 to the controller at pawn+0xA24, and flips pawn+0xA8C bit 0x40. Those events may reach game script, so it is not proven local: the key is `solo` and the hook passes the call through while networked (0x0142DFC4), so Sonar stays a per-player mod. It is read outside the DisableEnemyHighlight gate. A ghost already on screen stays until the game next calls the function.
- In-game test: EnhancedVision on/off live with sonar on (no warping when moving, no sonar paint on walls, highlights still follow [Highlight], night-vision tint still works; check the water fix with both on); sonar off has no side effects; with MaxQuality never-cull. HideLastKnownPosition: get spotted and break line of sight (no ghost); in co-op the ghost shows even with the key on (log), and the CO-OP CODE ignores the key.

The INI is live-reloaded. Log: `scripts\.log\ConvictionSonar.log`. It logs each sonar on / off change, and for the first 3 uses of sonar per session it logs the level's own c8 / c22 / c25 / c26 / c27 values.

Verified in game: the hooks install, and the sonar state byte toggles with the goggles.

Open questions:

- Without FusionFix EnhancedSonarVision, characters may only be drawn by DrawSonarVisible in sonar mode. In that case HideSilhouettes would make them invisible.
- Whether the composite runs, and applies cTint, while sonar is on in vanilla mode.
