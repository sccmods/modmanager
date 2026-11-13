# File formats

What is known about the game's packages and assets (from static parsing of the retail files).

## Packages

- Unreal Engine 2.5 derivative (LEAD): package version **100**, licensee **89**.
- FName references: 19-bit name index + 13-bit number.
- Map packages: `UMDS\<map>.umd` (e.g. the Banya level is `C01_MafiaClub.umd`).
- UModel `-game=scconv` only partly supports these packages.

## Meshes

- Vertex stride **40 bytes**, float XYZ position at offset 0.
- Skinned vertices: 4 joint indices (bytes) at offset 12, 4 weights (bytes) at offset 16; the weights sum to 255.
- Coordinate conversion to a Y-up, metre system: `(x, y, z)_unreal → (-Y, Z, -X) / 100`.

## Skeletons

- 173-joint character skeletons. Bone records are **Bone-v6**, stored **big-endian**.

## Textures

- Colour maps are BC1 (DXT1). Runtime texture handling: [textures.md](textures.md).

## UI / localisation

- `.ass` (localisation and menus): EPCK v2, flag 0x82 (vs 0xA2), XOR 0xB7. Use `scripts/rpc-re/epck.py`.
- `.gfx`: Scaleform; it references external `.dds` files.
- Videos: `data\Videos\*.bik`, 1040×576.

## Scene-node / renderer properties seen in level data

`bScreenCull`, `ScreenCullRadiusScale`, `CameraFadeMode`, `AnimLOD`, `DrawScale`, `DrawScale3D`, `bHidden`. The renderer's GeomNode bounds are at +0xC0 (centre) and +0xD0 (extents); see [lead3d-renderer.md](lead3d-renderer.md).
