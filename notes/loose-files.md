# Loose files (ConvictionLoose)

`mods\Loose`. Files in `scripts\Loose\` replace packed files, and linear reads that fall behind the stream are re-read instead of crashing. Steps aside when Fusion Fix is loaded.

## Layout
- `scripts\Loose\<packed name>`. The packed name is the request path with `/` → `\`, lower-cased, minus one leading `..\..\data\`, `data\`, `.\` or `..\` (FFileManagerArc's normaliser 0x4392BD). A bare name means `System\<name>`.
  - `Loose\System\AiConfig.ini`, `Loose\Flash\InGame\scope_viewport.gfx`, `Loose\Sequences\definitions.xml`, `Loose\Animations\movemgr.bin`, `Loose\Maps\<map>.unr`.
- Packages (`u unr uax ukx ulx usx utx`, the exe's list at 0x126590C) also match by file name anywhere under `Loose\`, because linear tables key them by bare name. With duplicate names, the first in sorted key order wins and the log says so.
- Not case sensitive. These are skipped: reparse points (junctions and links, including `Loose` itself), anything deeper than 16 levels, names that are not valid packed names (empty / `.` / `..` component, a trailing `.` or space, `: * ? " < > |`, control characters), keys of 400 characters or more, and anything past 100000 files.
- Requests are refused (they fall through to the packed file) when they are absolute or UNC, rooted (`\x`), contain a drive or ADS `:`, or have `..` left after the one prefix.
- The folder is created at startup. When it is empty no hook is installed, so it costs nothing.

## Hooks (vtable slots, signature-checked)
| Manager | Slots | Loose match |
|---|---|---|
| FFileManagerArc 0xF4009C | CreateFileReader +0x10, FileSize +0x18, FileExists +0x5C, IsAvailable +0xA0 | Windows manager with the disk path; exists/available = 1 |
| FFileManagerLinear 0xF4020C | +0x10, +0x18, +0x5C, ResolveAlias +0x4C | same; the alias returns the request unchanged |

- Disk access goes through GFileManagerWindows `[0x1394F30]` vtable 0xF3D5AC, with the request's flags. If the loose file fails to open, the packed one is used (logged).
- A request for a full path inside `scripts\Loose` that reaches the Linear manager goes straight to its next manager. Otherwise the bare-name package rule would hand back the packed package.
- If a slot already points outside the exe (another hook), that hook is chained. Any other mismatch turns the group off.
- Each loose file is logged once on first use: `override (open|size|exists): <request> -> Loose\<key> [local]`.

## Re-read fix
- The shared linear stream (0x4314F4, load mode `[0x13A2348]≠0`, `[0x13A234C]=0`, `[0x13A2354]=0`) only moves forward. A read with no chunk ahead that holds it discards the rest of the stream, then dereferences a null chunk (0x8C668D is a bare `ret`).
- Hook: FArchiveFileReaderLoadLinear 0xF3D7AC slot +8 (0x43186C).
  - Fast path: the current chunk holds `pos` (exactly at, or past, the current offset) and the whole read fits. Then the game handles it.
  - Otherwise, for each (manager, index), an index of the table is built: every chunk sorted by (hash, pos), with stream offsets = running sums of chunk sizes. The table's chunk `streamOff` field is off by 1–4 bytes in 41 of 32169 chunks of Conviction.umd, so it isn't used.
    - Data start = stream Tell (vf+0x34) − bytes passed. It must be 128 KB aligned, or the fix stays off for that table.
    - Table identity: table pointer, record array, count, first/last record.
  - If the same first chunk the game would pick is ahead and the read fits, the game handles it. If not every byte is in the table, the game handles it (logged). Otherwise the read is served from a private reader: Windows CreateFileReader(archive path `fm+0x8C+0x18·idx`, 0, GError, 64 KB) plus CreatePackReader 0x458A50. Each piece is Seek+Serialize, then XOR 0xB7, then reader pos +0x4C += len. The shared stream is not touched.
  - On a read error it returns zeros (logged). A fault inside the fix turns it off for that table.
- In recording mode, contiguous reads extend one chunk, so a read in recorded order always fits one chunk and never reaches the fix.
- Pack reader reads decode pages through FastLoad's decoder when that is installed.

## Settings (ConvictionLoose.ini, `local`)
- `Enabled` (master). `ReopenFix` (adv). `Log` (hidden).
- ConvictionReload re-reads the INI and lists the folder again, but not while networked (`[0x142DFC4]`, anchor 0x7975B5). New files only take effect when the game next opens that file. INIs packed in Conviction.umd are read at startup, so a changed loose INI needs a restart (or use ConvictionINI for live keys).

## Co-op fingerprint (manager side, not implemented)
The ASI is `local`, but gameplay files must match between players. The manager should add this to the co-op fingerprint when `ConvictionLoose.asi` is enabled and `[Loose] Enabled` ≠ 0:
1. Walk `scripts\Loose` recursively. Skip reparse points (and stop if `Loose` itself is one), depth > 16, and names that would not be valid keys (rules above).
2. Key = path relative to `Loose`, lower-cased ASCII, `\` separators.
3. Drop keys whose extension is local: `gfx locinfo swf dds tga bmp png jpg jpeg bik ttf otf`. Everything else counts (ini, utx, uax, u, unr, usx, ukx, ulx, txt, xml, bin, crv, and unknown extensions).
4. Sort keys bytewise. BLAKE3 over `"loose\0"`, then per file `key \0 blake3(file bytes)` (32 raw bytes).
5. Feed the 32-byte result into the fingerprint like a server mod's settings hash. With no synced files, add nothing, so vanilla stays compatible.
- The mod logs the same list at startup (`[local]` marks the ones left out).
- Conviction.Sync does not transfer loose files: guests must copy them.

## Overlaps
- ConvictionINI hooks FConfigFile::Read and applies its keys after the read. It works on top of a loose INI.
- FastLoad: no conflict.
- Fusion Fix: does both itself (its `update` folder). This mod stays off when it is present.
- Not covered:
  - FindFiles listings (a new loose file the game finds only by listing a folder won't appear)
  - the `.umd` archives themselves
- Open: part-read requests (flag 0x200, normally `Sparse.<map>.umd`) for a loose file go to the Windows manager with 0x200 unchanged. This is expected to give a plain reader over the whole file, but it has not been checked in game.

## Out-of-game test
`mods\Loose\tests\run.bat [decoded linear .umd]` covers:
- packed-name rules and refusals
- scan of a temp tree: case, nesting, duplicate packages, a junction, too deep
- lookups and synced/local classification
- the re-read fix against a model of 0x4314F4 (synthetic tables)
- with an archive: the full recorded replay in uneven reads with forward skips (never served by the fix, no crash), re-reads halfway and after the end compared with every replayed copy, and whole INIs re-read as text

2026-11-13: 58/58 with `bak\Conviction_BeforeLOD.umd.bak` (39720 reads, 32169 re-reads, 16.2 MB compared). Nothing has run in game.

## In-game checklist
- [ ] Empty `Loose\`: the log says 0 files and no hooks; the game loads normally.
- [ ] `Loose\System\AiConfig.ini` (edited copy from `bak\Conviction.umd`): the log has `override (open)` at start-up and the change shows in game.
- [ ] A `.gfx` (e.g. a menu) replaced: it loads, and the log marks it `[local]`.
- [ ] A package (`.utx`) placed in some subfolder: it matches by name and the map loads.
- [ ] `Loose\Maps\<map>.unr` (copy of the packed one): the map loads.
- [ ] A junction inside `Loose\`: skipped (log).
- [ ] ConvictionReload after adding a file: listed again, used on the next open. While networked: not re-listed (log).
- [ ] Re-read fix: play through several maps and reload checkpoints. No `faulted`/`failed` lines; any `re-read` lines and no crash where vanilla crashed.
- [ ] `ReopenFix=0`: no Serialize hook (log).
- [ ] With Fusion Fix installed: the log says it stays off.
- [ ] Co-op: once the manager hashes `Loose\`, a host and a guest with different synced files get different codes, and `.gfx`-only differences don't change the code.
