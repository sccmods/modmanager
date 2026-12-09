## What this changes

<!-- What and why, in a few lines. -->

## Checks

- [ ] `cargo test --locked --manifest-path manager/Cargo.toml` passes
- [ ] `build.bat` builds every mod and `python tools/audit-mods.py` reports no problems
- [ ] New manager text has every language in `manager/lang/manager.lang`
- [ ] Tested in the game (which build, solo or co-op), or explained why not
- [ ] Anything not fully tested is marked `experimental`
- [ ] Manager version bump only when the manager should be released; mods go out with the mod pack ([RELEASING.md](../RELEASING.md))
