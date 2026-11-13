# Texture resolution: TextureQuality, mip drop, texture streamer

Lead3DEngine.dll timestamp **0x4C09786A** (addresses are RVAs or preferred-base VAs `0x1000xxxx`). Found with a research plugin (ConvictionMaxTextures: patched out the mip drop and logged asset-pack / streamer stats). It showed that at High nothing changes, so it was dropped; its `FullResTextures` part lives on in ConvictionMaxQuality. Its main-menu log is `raw/maxtextures-menu-log.txt` (the "partial mip chain" count only means chains stop before 1x1; it says nothing about the top mip).

## Verdict

At **TextureQuality = High (2)** every texture already loads its full stored top mip. Nothing streams on PC. No sampler clamps the top mip of world materials. Only Medium and Low lower resolution, and only for textures flagged for it.

## TextureQuality → l3d::Options

Exe `0x78D83A` (the video-options apply, same block that copies CullDistance to Options+0x21C). The value is read from the INI at `0x78D16D` and stored at `0x127CC30+0x2C`; `vidopt-texture` clamps it to 0..2 (`0x78E20D`).

| TextureQuality | Options+0x214 (mips to drop) | Options+0x218 (min size) |
|---|---|---|
| 0 Low | 2 | 512 |
| 1 Medium | 1 | 512 |
| 2 High | 0 | 4096 (Options constructor default too, `0x10026DBC`) |

Nothing else reads +0x214 / +0x218.

## Load-time mip drop: Lead3DEngine+0x2792E

Called for each texture as an asset pack loads (from `+0x27A27` and `+0x28181`).
```
if (GetMipSkip() > 0 && tex[+0x54]) {
  drop = 0;
  if (tex.mips > 1 && tex.w >= opt[+0x218] && tex.h >= opt[+0x218]) {
    drop = opt[+0x214];
    if (drop >= 2 && (tex.w >> drop < 256 || tex.h >> drop < 256)) drop--;
  }
  repeat drop times: mips--, w >>= 1, h >>= 1 (and skip the bytes)
}
```
- `l3d::GetMipSkip/SetMipSkip` = global `0x100527D0`, **initial value 1**. The exe wrapper `0x78A2CD(x)` calls `SetMipSkip(x == 0)`. `0x4FF600` (the coop character preload) sets it to 0 for the preload and back to 1 at the end. So it is normally on, and Options+0x214 decides.
- Texture +0x38 mips, +0x3C width, +0x40 height, +0x34 format, +0x51 streamable, +0x54 mip drop allowed.
- At runtime only **1 texture per menu pack** has +0x54 set (it's under 512 px), so even Low barely changes the menu. Level packs are not measured yet.
- To disable it, patch `+0x27933` (`E8 rel32` call GetMipSkip) to `31 C0 90 90 90`. Signature at `+0x2792E`: `55 8B EC 51 51 E8 DF 7C FE FF 85 C0 0F 8E`.

## l3d::TextureStreamer

`[ResourceDB+0xC]`, ResourceDB = `[0x10055948]` (`?Get@ResourceDB@l3d@@SAPAV12@XZ`).

| Offset | Meaning |
|---|---|
| +0x08/+0x0C | StreamTexture records (0x30 bytes: tex, TextureInfo*, …, +0x24 unload flag) |
| +0x14/+0x18 | resident list |
| +0x20/+0x24 | pending list |
| +0x2C | hash of records |
| +0x40/+0x44 | free I/O slots (2) |
| +0x58/+0x5C | opened packs `{HANDLE, AssetPack*}` (Init opens `AssetPack::GetPath()` with CreateFileA) |
| +0x64, +0x78 | node hashes (active / inactive) |
| +0x8C | bytes in use |
| +0x90 | budget, 0x3000000 (48 MB) |
| +0x94 | enabled (default 1) |
| +0x95 | skip-mip. SetSkipMip(true) also clears enabled; SetEnabled is ignored while it is set |
| +0x96 | force. SetForce(true) clears skip-mip |

- Update = `+0x1E7B9` (Load/Unload by node type) → `+0x1D559` (free entries flagged unload) → `+0x1E27A` (collect finished reads) → `+0x1DFE5` (budget eviction `+0x1DF6B`, issue reads). Reader thread `LEAD::Stream` (`+0x1D4DE`) does a raw `ReadFile` at TextureInfo+0x24, size +0x28.
- The renderer calls AddNode for each node in view list `view+0x623C` (LeadD3DRender `+0x28A5`). ActiveNode is only used by two debug colour views.
- AssetPack load: `pack+0x1FD = SkipMip && !Force` (`+0x13317`), which makes the pack leave out the streamed top mip.
- SaveStream (`+0x1363E` / `+0x136B5`, offline) writes mip 0 of each texture with +0x51 set, swizzled (Xenon), as stream data.
- Exe: `0x873456(enable, skipMip)` → SetEnabled(enable && !skipMip), SetSkipMip(skipMip). Called from the LeadOptions reader (`0x78A884`, enable=1 skip=0) and from `FLeadInitStreamingTask` slot 0 (`0x795DD8`, skip = task+0x21, set by `0x79514E` from `0x7A067F` with 0). `0x873485(b)` = Init/Reset at level load. `l3d-streaming` toggles enabled. `l3d-stream-stats` → DumpStats, which is an empty function in retail.
- **Measured on PC (main menu)**: enabled=1, skipMip=0, 2 packs, 0 records, **0 streamable textures, 0 stream infos with data**. The `.ass` packs are fully zlib-compressed EPCK containers, so the raw-offset streamer could not read them anyway. Streaming is effectively dead on PC: all mips are resident.

## AssetPack (the `UMDS\<map>.ass` files)

- Path built by exe `0x7C8FC2` (`UMDs\` + name + `.ass`), loaded by `0x7C9242` → `0x7C8D52` (version check, AssetPack::Load, LoadMips), then SetPath.
- +0xE0/+0xE4 textures (0x14-byte entries, [0] = Texture*, [1] NameCRC, [3] property size, [4] game-mode mask), created in LoadMips (`+0x12798`) **only if the mask matches `SetCurrentGameMode`** (test +0x11C81, global +0x529CC; see [deniable-ops-npcs.md](deniable-ops-npcs.md)). ConvictionDeniableOpsNPCs nops that skip (+0x12811).
- +0x98, +0xB0, +0xC8: three TextureInfo lists (0x34 bytes; +0x24 stream offset, +0x28 stream size), hashed into +0x124 (GetTextureInfo). +0x8C (0x14 bytes) → +0x138 GeomUsage.
- Measured: menu packs hold 539 textures (largest 2048×2048) and 1770 textures (largest 1024×1024).

## Samplers

`D3DSAMP_MAXMIPLEVEL` is only set from LeadD3DRender `+0x62FD` (a blit / quad pass using per-pass `+0x10`; it resets to 0 afterwards) and to 0 elsewhere. `MIPMAPLODBIAS` is never set. MaxAnisotropy is a separate video option. The exe has no Unreal-side texture LOD (no LODBias / LODGroup). It does have the command-line flags `skip_cubemaps` (Options+0x104) and `skip_aux_textures` (`0x14291C0`).
