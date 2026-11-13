# INI overrides without repacking (ConvictionINI)

One plugin, `scripts\ConvictionINI.asi`, overrides keys of any of the 86 INIs packed in `UMDS\Conviction.umd`. For `<Name>.ini` it applies `ConvictionINI_<Name>.ini`, looked up in `scripts\` first, then `scripts\UMDMods\` (Ultimate ASI Loader loads subfolders; `LoadRecursively` defaults to 1). The plugin's own settings are `ConvictionINI.ini` (`Enabled`, `Log`). Source: `mods/INI/`.

History: until v2 this was 86 plugins, `ConvictionINI_<Name>.asi`, each built from the same source with `/DTARGET_INI=<Name>` and applying only its own INI.

## Config cache (Conviction_game.exe)

| What | Address | Notes |
|---|---|---|
| GConfig | `[0x13A0FE0]` | TConfigCacheIni<char>, vtable **0xF40534**. Stored at 0x44552D, before Init. A second cache goes to `[0x13A0FE4]` |
| File map | cache+4 | TMap<FString, FConfigFile>. Pair 0x3C bytes, FConfigFile at pair+0x1C |
| Map lookup | 0x43DD0E | `FConfigFile* __thiscall(map, FString*)`, no side effects |
| Find | 0x43EBAB | `__thiscall(cache, file, create)`. Normalises the name (0x43BD78: adds `.ini`, User/System/Inputs aliases, `Localization\` prefix), adds an entry, then calls Read at 0x43EC94. **create=0 still loads the file if GFileManager has it** |
| FConfigFile::Read | **0x43E7B0** | `__thiscall(file, const char* name, FFileManager*)`, ret 8. Empties the file, loads the text (0x444DE4), parses it. Prologue `55 8D 6C 24 90` (position independent) |
| FConfigFile | +0x18 Dirty, +0x1C NoSave | The Preload loop sets NoSave (vf+0x48) |
| Section pairs | 0x34 bytes | key FString at +4, value FString at +0x1C |
| FString | 0x14 bytes | {data, num incl. NUL, max, ...}. Read-only fakes {data, len+1} work for lookups and as SetArray input |

Vtable slots:

| Slot | Function |
|---|---|
| +0x00 | GetBool |
| +0x04 | GetInt |
| +0x0C | GetFloat |
| +0x18 | GetString(char*, size) |
| +0x20 | GetArray |
| +0x24 | GetSection |
| +0x28 | GetSectionPrivate(sec, force, const, file) |
| +0x2C | EmptySection |
| +0x30 / +0x34 / +0x38 | SetBool / SetInt / SetFloat |
| **+0x3C** | **SetString(sec, key, value, file)** |
| **+0x40** | **SetArray(sec, key, TArray<FString>*, file)**: removes the key, then adds each value (stride 0x14) |
| +0x48 | SetNoSave(file) |
| +0x5C | IsLoaded(file) |

### How Read parses

- `;` and `//` lines are skipped.
- `[x]` is a section only when the line ends with `]`. barkevents.ini `[Civil_Angry] //...` is **not** a section.
- The key is the text before `=`, **untrimmed**. `m_iWaveNb = 1;` stores the key `m_iWaveNb `, which the game never finds.
- The value: quotes are stripped; otherwise it is cut at a `//` that follows a blank.
- Duplicate keys accumulate (TMultiMap).

## Plugin

- It puts a chained jmp on the entry of 0x43E7B0. If the entry already holds `E9`, it calls that hook as its original, so other plugins can sit on the same function.
- Chain order: the last ASI loaded (alphabetical) is outermost and sees the others' results. Read hooks, innermost first: ConvictionINI, ConvictionMaxQuality, ConvictionSights, ConvictionSmartAI. ConvictionSmartAI scales the values left by the ones before it.
- Only one copy hooks. A copy in `scripts\UMDMods\` stays off when `scripts\ConvictionINI.asi` exists; any further copy finds the per-process event `Local\ConvictionINI.Hook.<pid>` already created and stays off.
- When it loads, it lists both folders once (`ConvictionINI_*.ini` / `*.asi` names only), so the ~90 INI reads at start-up cost no disk access except for the override files that exist. Files added while the game runs are not seen.
- After Read, it takes the file's base name, checks which cache owns the file (map lookup == this), and applies the matching override file through SetString / SetArray / EmptySection, then restores Dirty so nothing is written back.
- If an old `ConvictionINI_<Name>.asi` is still installed, it leaves `<Name>.ini` to it and logs that: applying the file twice would duplicate every `+Key` line.
- Override syntax (`;`, `#`, `//` lines are comments):

  | Line | Effect |
  |---|---|
  | `Key=V` | Set the key. Several lines with the same key replace the whole list |
  | `+Key=V` | Add a value |
  | `-Key` | Remove the key |
  | `-Key=V` | Remove that one value |
  | `-*` | Empty the section first |

  Values are cut like the game does (quotes stripped, ` //` comment removed). A `[ConvictionINI]` section inside an override file holds that file's own `Enabled` / `Log` switches.
- Log: `scripts\.log\ConvictionINI.log` (with `Log=1`, and always for problems such as an old plugin still installed or an unknown game build).
- Verified at start-up (per the log): SetString (`m_fRespawnTime`), SetArray (a 2-value list), `+`, `-Key=V` and `-Key` all apply.

## Templates

`mods/INI/templates/` holds one `ConvictionINI_<Name>.ini` per packed INI: the **retail** INI with every line commented out, so a fresh install changes nothing. `mods/INI/tools/gen_templates.py <unpacked UMD> mods/INI` writes them and `names.txt`. The unpacked folder must come from the retail UMD (`bak\Conviction.umd`, md5 1878DB71F2C73B95E633BD9179651CDF), not a modded one. Offline parser / folder-index tests: build with `/DSCC_TEST` (`mods/INI/tests/test_ini.cpp`).
