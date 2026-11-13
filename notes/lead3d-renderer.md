# LEAD 3D engine / renderer (Lead3DEngine.dll, LeadD3DRender.dll)

LeadD3DRender.dll timestamp 0x4C097A39. It is **relocated**, so the addresses below are RVAs. Raw dumps use preferred base 0x10000000 (`0x10032AAD` = `+0x32AAD`).

## Getting the options block

```cpp
auto GetOptions = (unsigned char*(__cdecl*)())GetProcAddress(
    GetModuleHandleA("Lead3DEngine.dll"), "?GetOptions@l3d@@YAPAUOptions@1@XZ");
unsigned char* opt = GetOptions();   // = [ResourceDB global 0x10055948] + 8
```

It crashes if called before the ResourceDB exists, so wrap the first calls in SEH (see ConvictionMaxQuality's `SafeGetOptions`, `mods/MaxQuality/src/`). The constructor is at about Lead3DEngine `0x10026BB8`. Its defaults: +0x2D=1, +0x2E=1, +0x116=1, +0x117=1, +0x118=0.18f, +0x11C=0.045f.

## l3d::Options field table

These offsets come from the exe console handler (0x78C675). "toggle" means the command xors the byte with 1; "=" means the command parses a value.

| Offset | Type | Console command | Meaning / notes |
|---|---|---|---|
| +0x1C | byte | `l3d-thread` | render thread (xor) |
| +0x1F | | `l3d-tile-vert=` | |
| +0x20 | | `l3d-msaa=` | |
| +0x24 | byte | `l3d-occlude` | occlusion culling |
| +0x25 | byte | `l3d-all-occlude` | |
| +0x26 | byte | `l3d-show-occluded` | debug view |
| +0x27 | byte | `l3d-solid-occluders` | |
| +0x28 | byte | `l3d-skel-bounds` | debug |
| +0x29 | byte | `l3d-decal-bounds` | debug |
| +0x2B | byte | `l3d-coverage` | |
| +0x2C | byte | `l3d-floatz` | |
| +0x2D | byte | `l3d-camera-fade` | fade of objects between camera and player (default 1) |
| +0x2E | byte | `l3d-distance-fade` | **gates the whole per-object opacity block, camera fade included** (default 1). Do not clear it to remove far fade; use +0x21C = 0 |
| +0x30 | float | `l3d-exp=` | exposure |
| +0x34 | byte | `l3d-specialized-shaders` | |
| +0x35 | byte | `l3d-debug` | |
| +0x40 | | (capture images) | |
| +0x44 | byte | `l3d-char-lighting` | |
| +0xA0 | byte | `l3d-char-wind-anim` | |
| +0xA4/+0xA8/+0xAC/+0xB0 | float | `l3d-char-wind-speed= / phase= / offset= / strength=` | |
| +0xB4 | byte | `l3d-sh-lighting` | |
| +0xB8 | float | `l3d-sh-scale` | |
| +0xD0 | | (capture sets 0) | |
| +0xD4 | byte | `l3d-multipass-light` | |
| +0xD5 | byte | `l3d-shadows` | |
| +0xD6 | byte | `l3d-pre-z` | |
| +0xD7 | byte | `l3d-overlay` | |
| +0xD8 | byte | `l3d-post` | post-processing |
| +0xDA | byte | `l3d-tonemap` | |
| +0x105/+0x106 | | (capture images, name) | |
| +0x116 | byte | | default 1 |
| **+0x117** | byte | `l3d-toggle-lod` | **mesh LOD enabled**. 0 = always LOD 0 (full detail) |
| **+0x118** | float | `l3d-lod-size1=` | LOD1 screen-size threshold (0.18) |
| **+0x11C** | float | `l3d-lod-size2=` | LOD2 screen-size threshold (0.045) |
| +0x120 | | (capture sets 0) | |
| +0x124 | byte | `l3d-mirrors` | |
| +0x125 | byte | `l3d-bl-ambient-fix` | |
| +0x168 | byte | `l3d-shadow-blur` | |
| +0x174 | byte | `l3d-toggle-particle-camera-fade` | |
| +0x178 | float | `l3d-debug-light-scale=` | |
| +0x17C | byte | `l3d-transparent-dof` | |
| +0x180 | float | `l3d-shadedbrightness` | |
| +0x184 | byte | `l3d-toggle-shadedbrightness` | |
| +0x185 | byte | `l3d-dump-moving` | |
| +0x186 | byte | `l3d-node-cache` | |
| +0x187 | byte | `l3d-skel-vis` | |
| +0x188 | byte | `l3d-z-partition` | |
| +0x1A0 | byte | `perf-skip-alpha` | |
| +0x1F8 | byte | | multi-monitor HUD rect enable; the Flash pass restricts its viewport to the rect when set (pattern `38 98 F8 01 00 00 74`) |
| +0x1FC | rect | | multi-monitor HUD rect |
| +0x20C / +0x210 | int | Conviction.ini `[l3d] BudgetCoopSpots` / `BudgetCoopOmnis` (2 / 3) | only read by a debug light-count colour view (LeadD3DRender `+0x126F8`), not a light limit |
| +0x214 / +0x218 | int | TextureQuality | mips dropped at load / minimum texture size for the drop. See [textures.md](textures.md). ConvictionMaxQuality `FullResTextures` pins 0 / 4096 |
| **+0x21C** | int (cm) | video option CullDistance | far-fade / far-cull distance. **0 = unlimited** |

## LOD selection — LeadD3DRender+0x824F

```
if (!opt[+0x117]) lod = 0;
else lod = screenSize < opt[+0x11C] ? 2 : screenSize < opt[+0x118] ? 1 : 0;
```
Signatures: `+0x8266 F3 0F 10 80 18 01 00 00` (movss xmm0,[eax+118h]), `+0x8312 38 81 17 01 00 00` (cmp [ecx+117h],al).

## CPU distance fade — LeadD3DRender+0x312A1

- `opt+0x2E` gates the whole per-object opacity block, including camera fade.
- `+0x3132B 8B 80 1C 02 00 00` reads `opt+0x21C`. A value of 0 skips the far-fade.
- Fade band = 1/700 (constant at preferred VA 0x1004A11C).
- Scene-node flag `0x40000000` = "fade with far distance".

## GPU visibility-query cull

A vertex shader runs one "point" per object and writes visibility. The CPU then reads the results back.

**Per-object input** (0x30 bytes, as vertex streams) is built by Lead3DEngine `VisQueryManager::UpdateQuery(GeomNode*)` at `0x1001EE00`:

| Reg | x / y / z | w |
|---|---|---|
| v1 | node+0xC0 (bounds centre) | far-fade flag |
| v2 | node+0xD0 (extents) | node+0xE4 |
| v3 | type (0/1/2), node[0xF0] × node[0xE4], far-cull enable = (flags bit13 == 0), flags bit0 | |

**Shader test**:
```
visible = frustum * (c228[type].x != 0) * (projSize >= z^2 * c228[type].y) * farCull
```
- `c255` = `cFarCullDistance` = `opt+0x21C`, or FLT_MAX when it is 0 (set at `+0x32969 8B 80 1C 02 00 00`).
- `c228..c232` = `cScreenCull` (5 registers), set at `+0x32AAD`:
  - `.x` = view-flags bits 15/16/17 (per-type enable)
  - `.y` = `view[0x6234] * g_ScreenCullScale` (minimum screen size)
  - `.z` = `.y * 1.5`
  - `.w` = 400 or 150

### g_ScreenCullScale

- A float in `.data` at **LeadD3DRender+0x2E5750**, default **1.0**. Nothing in the game writes it.
- It is read by `mulss xmm0,[g]` at `+0x32AAD` (`F3 0F 59 05 <abs32>`, main pass) and `mulss xmm1,[g]` at `+0x30EA0` (`F3 0F 59 0D <abs32>`, second pass).
- Read the address from the instruction operand at RVA+4: it is an absolute, relocated address.
- **Setting it to 0 removes the small-object pop-in** (e.g. the pipe-holder ring in C01_MafiaClub). Frustum and occlusion culling stay active.

`SphereScreenSize` is exported but unused.

## Not yet investigated

Animation LOD (`AnimLOD` actor property, aiconfig `m_bAllowLODNoRoot` / `m_fLODNoRootDistThreshold`), particle `EmitterLODDistance`, shadow `ShadowDistanceFadeStart`.

## Bloom (l3d::PostOptions → bloom pass)

`l3d::PostOptions` (Lead3DEngine, size 0x17C, reflection registered around `0x1000BF00`–`0x1000D400`) is the per-level post-process preset. The exe blends a base preset plus up to 24 volume layers into an output `PostOptions` every frame (`Conviction_game.exe 0x832A1E`, cdecl `(?, float dt, owner)`, output = `[[owner+0x164]+4]`, rebuilt from the base with `operator=` each call; caller `0x78C061`).

| Offset | Group | Field | Default |
|---|---|---|---|
| +0x7C / +0x80 / +0x84 | Bloom | Small / Medium / Large Factor | 1.0 / 0.3 / 0.2 |
| +0x88 / +0x8C | Bloom | Luminance Start / End (bright-pass threshold) | 1.5 / 1.6 |
| +0xC0 | hidden ("JS dances to YMCA") | Bloom Factor (overall strength) | 1.0 |
| +0x68..+0x78 | Tonemapping | Level Min/Max, Luminance Threshold/Percentage, Speed | |

Bloom pass in LeadD3DRender (around `+0x27200`, `PostOptions*` at `this+0xB8`, exposure-ish term from `view+0x6360`). Shader registers come from the shaders' CTAB:

- c2 `cExtractTerms` = (LumStart·e, LumEnd·e, 0.25 or 3.0, view+0x6370): `SetPixelShaderConstantF` at **+0x273F1**. When the flag at `[ebp+7Bh]` is set, x/y come from a clamped value (0.6–0.95) instead of +0x88/+0x8C.
- c45 `cBloomExtractTerms` = 0 (+0x2740C). c44 = (0, 0.6, 0.4, 1). c31 `cBloomSettings` = (e, 8, 16, 16) (+0x27539).
- c11 `cBloomWeights` = (S, M, L)·BloomFactor/(S+M+L), x also ·e, w = 1: **+0x274AF**.
- Composite shaders: `bBloom` = b1, samplers `sBloom0..2` = s1..s3, `sBloomMasks` = s6.

Both marked calls are `8B 07 8B 08 6A <reg> 50 FF 91 B4 01 00 00`. ConvictionBloom swaps the trailing 6-byte call for `call stub; nop`.

## Bloom [Post]

- **RVA 0x177B7 = cdecl SetPixelShaderByIndex(pass, index, 0)** (`FF 74 24 0C FF 74 24 0C E8`): 0x33028(index, flags) looks the shader up in the registry filled by the 0x33097 calls (0x33500..0x37D30), then 0x1777E calls the device SetPixelShader (cached at pass+0x50). 0x1779D is the vertex-shader twin. The helper only binds a PS: skipping it leaves the previous PS bound for the draw.
- **+0x24E5F** in 0x24CDD: `6A 00 6A 47 56 E8 <0x177B7> 8B 06 8B 08 83 C4 18 6A 00 68`. PS 0x47 (blob RVA 0x17D630: sMedBlur + sSceneDepth, texkill mask from cTerms c5). `DisableDOF` skips the bind in a stub.
- **+0x24ABB** in 0x247C1: `6A 00 6A 3C 56 E8 <0x177B7> 8B 06 8B 08 83 C4 34`. PS 0x3C (blob 0x133F38) is the bloom bright-pass + DOF CoC extract (sSceneTex, sTransparentCoC; x = max(scene.w · cBloomSettings.x, CoC.y), y = luminance smoothstep between cBloomExtractTerms.x/y, z = near mask). The PS bound before it is 0x53 (+0x2494E, blob 0x18C8D8, a plain `texld sTex` copy). When the bind is skipped, the raw scene feeds the bloom / DOF chain and the picture glows.
- **Exe 0x8333E0** = cdecl(float target, float fade, obj) → 0x833357(slot 3, …): the B&W filter blend. It applies only when obj && obj+0x164. Callers: 0x56B233 passes **1.0** with the fade-in time +0x1108 (filter on = hidden), 0x56B326 passes 0 (+0x110C), 0x518AFB passes 0 (reset), 0x833437 re-applies the current value. So 1.0 = hidden. Not confirmed in game.
- The four calls (each target checked = 0x8333E0) go to one stub. It records the target, then forwards it, or 0 with `DisableBWFilter` (so a live switch fades the filter out on the next call instead of leaving it stuck). All four are hooked or none.
- Every [Post] hook is installed unless Fusion Fix is present; each option reads live. Writes go through `WriteCodeAtomic` (shared `Local\ConvictionCodePatch` lock). Bloom's own c2 / c11 sites are untouched.
- In-game test: DisableDOF removes background blur in levels and cutscenes without black or garbage frames; DisableBWFilter keeps colour when hidden (also after toggling while hidden) and guard detection is unchanged; GlowCue 1 and 2 (does the glow follow the B&W state); bloom strength still works with all three on.

## MaxQuality: LODDistance, ShadowDistance, NearEffects

- `LODDistance` f (1..4, live): pins Options +0x118 / +0x11C to (LODSize1/2, or the game's value) / f². Only matters with `ForceMaxLOD = 0`. No code patch: site +0x827B is inside the 0x8266 signature MaxQuality already checks.
- `ShadowDistance` f (1..4, live): pins +0x1D0 = q / f² (minimum screen coverage of a shadowed light) and +0x1D4 = q · f (shadow distance, also the sun cascade range). q = what the video-options apply (exe 0x78D5F0) wrote: Shadow Quality 2 sets both to [0x10DD3C4], otherwise +0x1D0 = [0xF3BB40] and +0x1D4 = [0x1005464]. All paths reach 0x78D82B (`F3 0F 11 87 CC 01 00 00 C6 87 68 01 00 00 01`). It's a poller only, so nothing touches the CullDistance copy at 0x78D83A. A new q from the game is re-captured because it differs from the value written.
- `NearEffects` (live): exe **0x85E79D** `8A 80 00 01 00 00` (mov al,[GetEngine()+100h], environment detail) ↔ `32 C0 90 90 90 90`, anchor `E8 ?? ?? ?? ?? 8A 80 00 01 00 00 88 45 FF E8` at 0x85E798. The byte goes to [ebp-1], which is read only at 0x85E907 (`cmp [ebp-1],1`) and 0x85E91B (`cmp [ebp-1],0`): an effect class inside its distance is culled when detail > 1 / > 0. Forced 0 means never culled by detail. The distance test is per camera, so this code already differs between co-op PCs: local.
- Open: which menu value is detail 0 (not checked).
- In-game test: ShadowDistance 2 and 4 at each Shadow Quality (far shadows, small lights keep shadows, FPS cost); change Shadow Quality while playing (new q picked up, no stacking); LODDistance 2 with ForceMaxLOD 0; NearEffects on at Medium / High shows casings and impact debris, and goes off again live; all of it with sonar on (MaxQuality never-cull).

## Patching LeadD3DRender from several plugins

LeadD3DRender is loaded by Lead3DEngine after the ASIs, so plugins that patch it (ConvictionBloom, ConvictionDarkAmbient, ConvictionSonar, ConvictionShadowGlow) wait for it on their own threads. Several of them then call `VirtualProtect` / write / restore on the same code pages at the same moment, and one restoring the page protection while another is mid-write crashes at startup (access violation). Every such plugin therefore takes the named mutex **`Local\ConvictionCodePatch`** (`CreateMutexA` + `WaitForSingleObject`, 5 s timeout) around each patch (ConvictionTaser uses it for its exe vtable writes too). A new plugin that patches shared code should do the same.

`[XboxDrv.XboxClient] BloomThreshold` (convictionxbox.ini) is dead on PC: no binary contains the string. `healthtuning.ini [HUD] BloomStart/End` is the low-health screen effect.
