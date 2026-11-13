# UMD repacking workflow (UMDModTemplate)

[UMDModTemplate](https://github.com/wcolding/UMDModTemplate) (wcolding) unpacks, edits and repacks `Conviction.umd` (the INI configs of this Unreal Engine 2.5-era Ubisoft package) for **Splinter Cell: Conviction**. `unpack.py` extracts to `src/`, you edit the extracted `.ini` / config files, and `pack.py` patches the changes back into `Build/Conviction.umd`.

For most INI edits, repacking is no longer needed: ConvictionINI overrides keys as the game reads them ([../ini-overrides.md](../ini-overrides.md)). This workflow is still the way to change the packed files themselves.

## Game folders

| Folder | What |
|---|---|
| `<game>\src\system\UMDS` | Where the game loads `Conviction.umd` and every per-level `.umd` / `.ass` from at runtime (**not** `<game>\src\system` itself) |
| `<game>\src\system\update` | Loose INI overrides (see "weapontuning.ini" below) |
| `<game>\bak\Conviction.umd` | The untouched **retail UMD** (~4 MB, dated 2010-04-02). Never overwrite it; keep dated / labelled `.umd.bak` copies next to it instead |

## Deploy

```
python pack.py                                                   # writes Build\Conviction.umd
copy Build\Conviction.umd "<game>\src\system\UMDS\Conviction.umd"   # live copy
copy Build\Conviction.umd "<game>\bak\Conviction_<label>.umd.bak"   # backup snapshot
```

Always read `pack.py`'s console output. It lists every file it changed *and* any it silently dropped; check both before assuming the build is complete.

## Gotcha 1: files must keep their byte size, and not every file can be resized

`manifest.txt` records an exact byte size per file (captured at unpack time). `pack.py` refuses to patch a file whose size changed unless `conform.py`'s `TryResize()` can pad or trim it back to the target size, and that function **only grows or shrinks `//` comment lines**. If a file has no comment lines (e.g. `convictionxbox.ini`), any edit that changes its byte count makes `pack.py` print `<file> failed resize attempt and cannot be packed` and **silently leaves that file out of the build**: no error, no non-zero exit.

Before editing a number in a file with no comments, check that the replacement has the same length (`4` → `8` is safe, `4` → `64` is not). Compare `wc -c file.ini` with the size in `manifest.txt` before running `pack.py`.

If a file *does* have comment lines, `pack.py` pads or trims one of them and rewrites the file in place. That is expected; don't "fix" the shortened comment.

## Gotcha 2: `weapontuning.ini` has a loose-file override

`<game>\src\system\update\weapontuning.ini` is a **loose override** read at startup, which wins over the copy packed in `Conviction.umd`. Editing `src\weapontuning.ini` and repacking has **no effect in game** unless the same change is also made in `update\weapontuning.ini`. (In this install the `update\` files come from Fusion Fix; see [../umd-ini-modding.md](../umd-ini-modding.md).)

Only `weapontuning.ini`, `actionscheme.ini`, `blacklist.ini` and `convictionsettings.ini` have such a loose override. Every other file needs the full unpack / edit / pack / deploy cycle (or ConvictionINI).

## Conventions

- **32-bit process.** Stay conservative with anything that grows in-process memory (cache sizes, pool counts): modest bumps only, whatever the machine has.
- **Keep powers of two.** If an original value is a power of two, keep the new value a power of two.
- **Leave values the INI comments flag as risky**, e.g. `aiconfig.ini`'s `m_fSimDistThreshold` / `m_fLODNoRootDistThreshold` (`// DO NOT TOUCH UNLESS YOU KNOW WHAT YOU'RE DOING`). Rooms are segmented and the engine does its own draw / sim culling.
- **Respect structural ceilings.** `threadconfig.ini`'s per-bucket thread counts (`PCSingle` / `PCDual` / `PCTri` / `PCQuad` / `XENON`) only mean something up to the number of named thread slots in that file's `[Game_PCQuad]` / `[Loading_PCQuad]`-style affinity sections (e.g. `AnimThread1..4`, `CQThread1..4`, `Havok::WorkerThread1..2`). A count above that adds no threads.
- **Don't enable `bThreadPhys`.** Co-op relies on checksummed lockstep simulation (`[NetZ]` in `convictionsettings.ini`, see [../coop-netcode.md](../coop-netcode.md)); changing physics threading could desync it.
