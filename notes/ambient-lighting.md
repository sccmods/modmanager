# Ambient vs. real lighting (ConvictionDarkAmbient)

From the shaders embedded in LeadD3DRender.dll (timestamp 0x4C097A39) and Lead3DEngine.dll (0x4C09786A). Source of the mod: `mods/DarkAmbient/`.

## Where shaders live

- All 795 shaders are **embedded in LeadD3DRender.dll** as D3D9 bytecode with CTAB comments: 599 ps_3_0, 196 vs. The maps don't carry their own shaders.
- Dump them with `scripts/ambient-re/dumpall.py <dll> <outdir>` (D3DDisassemble from d3dcompiler_47). `ctaball.py` counts constant and sampler names across all CTABs.
- Every shader is created through **Lead3DEngine `l3d::Device::CreatePixelShader`** (export RVA 0x1541). Inside it, the device call `FF 91 A8 01 00 00` (`call [ecx+1A8h]`, IDirect3DDevice9::CreatePixelShader) is at **+0x155E**. CreateVertexShader is at 0x150D (device call +0x152A). Lead3DEngine is a static import of the exe, so it is mapped before ASIs run. LeadD3DRender is loaded later by Lead3DEngine.

## How a lit pixel is built (world ps_3_0, e.g. file offset 0xB0D38)

```
diffuse = v0 (0 from the world VS)
        + sum over bOmni0..3 / bSpot0..2 / bDir0 lights   (cOmniN, cSpotN with sSpotTexN shadow/cookie, cDir0)
        + texld(sLightingEnv, view-space normal * 0.5 + 0.5)   <- baked ambient / bounce
colour  = diffuse * albedo + spec * lights
        + bEnvPass: texldl(sEnvMap cube) (RGBM: xyz *= w, then squared) * gCubemapScale * cEnvCol   <- baked reflections
        + emissive (sEmissive * cEmsvCol)
then    * AO term (sAOCoeffMap s14, screen space) and fog (cFogCol, v6.z)
```

- **sLightingEnv** (usually s5, but always look it up in the CTAB) is the ambient. It is a per-object sphere-map texture: Conviction_game.exe / LeadD3DRender bind it per node (LeadD3DRender 0x73CF: node flag 0x40000, texture from node+0x158 via 0x1BFBF → stage 5). It comes from the level's VGraph ambient cells (`HGrid::GetVGraphAmbient`, `VGraph::GetNearestCell`). The exe's `LightUpdateAmbient` job suggests lights feed the ambient when they change (shooting a light out).
- **sEnvMap** = VGraph specular cubemaps (`GetVGraphSpecular`). 162 of its uses square the sample after the RGBM decode.
- 185 sLightingEnv samples in total. They are consumed linearly (`add` to the light sum) in nearly all shaders. Exceptions: ps 0x259D40 is a debug view (bAmbient / bNormals / bDiffuseDebug); ps 0x2D6E08 is a volume material.
- In shaders without sLightingEnv, the ambient comes from the VS as **v7 / o8** (texcoord6). The SH vertex shaders write `o8 = SH(cSHParams c16..c22) * cSHScale(c15).x`, or `o8 = cAmbientColor(c14)` when bUseSH is off. In the palette VS family (`bUseColorPalette`, cColorPalette c24x16), o8 is a **tint**, not ambient, and the world PS uses it in `mad_sat albedo`. So v7 can't be scaled blindly in the PS.
- The highest PS float register used by any retail shader is **c182**. c223 is free.

## Vertex-constant uploads (LeadD3DRender, SetVertexShaderConstantF = vtable +0x178)

| RVA | Reg | Value |
|---|---|---|
| **+0x9325** | c15 cSHScale | `Options+0xBC * Options+0xB8` (`l3d-sh-scale`), x only. Main pass. Bytes `8B 07 8B 08 6A 0F 50 FF 91 78 01 00 00` |
| +0x724B | c16 x7 cSHParams | from 0x7092 |
| **+0x1CA6B** | c14 cAmbientColor | view+0x62A4 (float4) |
| +0x1A8A0, +0x20E1D, +0x216F4 | c14 | (0,0,0,1) |
| +0x2C095 / +0x2C18E | c15 | 1.0 / Options+0xB8: SolidWirePass debug pass |

`calls.txt`-style listing: `scripts/ambient-re/vsc.py <dll>` (VS + PS constant call sites with pushes), `stc.py <dll> 0x104` (SetTexture sites).

## Stealth light level

The player's light level is sampled on the CPU: Lead3DEngine `mt::SampleBoneLighting` / `IssueBoneLightingUpdates` (EvaluateSH + lights), with its own `l3d-bl-ambient-fix` (Options +0x125). GPU-side ambient scaling doesn't feed it, so it shouldn't change detection (not confirmed in game).

## ConvictionDarkAmbient

- Lead3DEngine +0x155E → `call Stub_CreatePixelShader; nop`. Each ps_3_0 that samples sLightingEnv / sEnvMap gets `mul rN.<mask∩xyz>, rN, c223.x` / `.y` after every texld / texldl / texldd from it (`src/PsPatch.h`; predicated or relative-dst samples are skipped). The patched shader goes to the real CreatePixelShader. If that fails, the original is used.
- `mods/DarkAmbient/tests/pstest.cpp` patches all 599 retail ps_3_0 and creates each one on a real D3D9 HAL device: **341 patched (185 env + 270 reflection muls), 0 rejected**.
- IDirect3DDevice9::SetPixelShader (vtable +0x1AC) is wrapped on the device seen in the first CreatePixelShader. Binding a patched shader (lock-free pointer set) uploads `c223 = (World, sqrt(Reflections), 0, 1)`. The square root undoes the squaring in most env-map uses. Values are live (INI reload).
- LeadD3DRender +0x9325 (c15) and +0x1CA6B (c14) are redirected to stubs that scale by `Characters`.
- INI `[Ambient] Enable / World (0.4) / Characters (0.4) / Reflections (0.6)`.
- Characters vs. world balance is set by the two factors separately.

## Auto exposure

In game the hooks work (599 created, 341 patched), but scaling the ambient alone (World 0.2) leaves the scene evenly dim, not dark: the histogram auto exposure brightens it back up.

- Pass: ps file 0x25CCA8 (`sTex` s0, `sTonemapOld` s1, `sCumulative` s2; VS 0x809B8 builds the histogram with `cLumHist` c214). It binary-searches the cumulative histogram for the percentile `c3.y`, gets L = pos · c3.z (min with sTex.z), clamps it to **[c4.x, c4.y]**, lerps with last frame's L by c4.z, and outputs **exposure = 1 / (1 + c3.x · (L − 1))**, clamped to [0.1, c2.w]. L < 1 brightens.
- Constants (LeadD3DRender, PostOptions* at this+0xB8): c3 at **+0x275CD** = (g(Tonemap Factor +0xBC), g(Luminance Percentage +0x74), range, 0). c4 at **+0x27654** = (max(Level Min +0x68, k), max(Level Max +0x6C, k), blend from Speed +0x78, 0), with k = float at VA 0x10049E24. Call bytes `8B 07 8B 08 6A 04 50 FF 91 B4 01 00 00`.
- ConvictionDarkAmbient `AutoBrighten` (default 0) raises c4.x toward 1, `x += (1 − x)(1 − AutoBrighten)`, so dark scenes can't be brightened back up. Bright scenes (L > 1) still adapt down. The stub logs the level's own min / max (first 40 changes).

## NoCharacterLight

- LeadD3DRender **+0x1C402** `0F 84 E8 00 00 00` (je +0x1C4F0) after `8B 40 08 80 78 44 00 8D 70 48 F3 0F 11 45 68 89 75 44` (+0x1C3F0: `cmp byte [eax+44h],0`, the `l3d-char-lighting` byte; eax = `[[ebx]+8]`) in function 0x1C2C4. The block it skips (+0x1C408..+0x1C4F0) builds a per-character light (0x1BA7F, 0x1C060).
- ConvictionDarkAmbient `[Ambient] NoCharacterLight` (default 0, live) writes `E9 E9 00 00 00 90` (jmp +0x1C4F0), i.e. the result of `l3d-char-lighting 0`, whatever the byte holds. Restores the original 6 bytes when switched off. `WriteCodeAtomic`, shared patch lock.
- In-game test: NoCharacterLight on/off live in a dark area and in a lit one (characters lose their extra light, no flicker); with World / Characters 1.0 and at defaults; cutscenes and the main-menu character.
