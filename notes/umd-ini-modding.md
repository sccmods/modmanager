# UMD / INI modding

The repacking workflow (UMDModTemplate, size rules, deploy, conventions) is in [reference/umd-modding-workflow.md](reference/umd-modding-workflow.md). To change INI keys without repacking, use ConvictionINI ([ini-overrides.md](ini-overrides.md)).

## Conviction.umd

- Location: `src\system\UMDS\Conviction.umd`. Retail backup: `bak\Conviction.umd` (4,031,069 bytes, md5 1878DB71F2C73B95E633BD9179651CDF).
- The container is EPCK, tag `PC_CODE_423`.
- Retail layout:
  - a zlib-compressed page table
  - an XMem-framed LZX payload (128 KiB window), XOR 0xB7
  - 140 pages, 18,307,541 bytes decompressed
- The game also accepts the **uncompressed XOR'd form**; a UMD repacked with UMDModTemplate is in that form.
- **Every file must keep its exact original byte size** when repacking. The template's `conform.py` pads or trims `//` comment lines to make this work. Keep edits size-neutral, or leave comment lines spare for it to remove.
- `scripts/renderer-re/umddiff.py` / `umddiff2.py` unpack two UMDs and diff their contents; `inidiff.py` produces a semantic, key-level INI diff.

Page format and decoding cost of the EPCK archives in general: [archive-loading.md](archive-loading.md).

## Loose overrides

`src\system\update\` holds loose INI overrides, which load without repacking: `weapontuning.ini`, `actionscheme.ini`, `blacklist.ini`, `convictionsettings.ini`.

These come from **Fusion Fix**:
- `update\weapontuning.ini` disables the unlimited ammo; delete it to restore the original behaviour.
- `update\convictionsettings.ini` raises the co-op frame-rate cap to 60 (`SyncMaxStepFrequency`).
- Fusion Fix supports loose files; follow its user documentation.

## Retail backups in `bak\`

| File | Contains |
|---|---|
| `Conviction.umd` | retail UMD |
| `Conviction_game.exe.bak` | retail exe (1.04, PE timestamp 0x4BF6EA5E) |

## Other encrypted assets

- Localisation and menu `.ass` files use **EPCK v2** (flag 0x82 vs 0xA2) with XOR 0xB7. `scripts/rpc-re/epck.py` reads them.
- The Flash UI `.gfx` files (Scaleform) reference external `.dds` files. `scripts/rpc-re/gfx_bitmaps.py` lists them; JPEXS ffdec opens the `.gfx`.
- Loading videos: `data\Videos\*.bik`, 1040×576.
