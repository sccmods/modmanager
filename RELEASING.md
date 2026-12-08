# Releasing

One version covers the manager and every bundled mod: a release of this repo is the whole pack.
The manager reads its releases to install mods and to update itself, so the tag, the exe's own
version and the files in a release follow fixed rules.

## Versions

Tags are `vMAJOR.MINOR.PATCH` ([Semantic Versioning](https://semver.org)); the version lives in
`manager/Cargo.toml`.

| Part | Raise it for | Example |
|---|---|---|
| PATCH | Fixes only. No new settings, nothing removed. | `v1.0.1` |
| MINOR | New mods, settings, features or sources; INI keys are only added. | `v1.1.0` |
| MAJOR | Anything an older setup can't take: removed or renamed INI keys or files, settings or profile formats older managers can't read, a game build no longer supported. | `v2.0.0` |

Co-op needs both players on matching mods (the CO-OP CODE shows a mismatch), so release notes say
when a release changes a `server` mod.

**Test versions** are `vX.Y.Z-rc.N` (or `-beta.N`) and are published as GitHub pre-releases. Only
managers with **+ → MOD MANAGER → TEST VERSIONS** on install them; `rc.1` < `rc.2` < the release.

## What players get

- **Automatic updates.** The manager checks GitHub when it starts and installs a newer release
  (a test version only with TEST VERSIONS on), then restarts. It doesn't while the game runs.
  **UPDATE AUTOMATICALLY** under **+ → MOD MANAGER** switches this off.
- **Going back.** Any listed version can be picked under **+ → MOD MANAGER**. Choosing an older
  one switches automatic updates off first, so it isn't updated again on the next start.
- **Mods** update from the **+** button (**UPDATE ALL**), keeping settings and switched-off mods off.

## What may be a release

- The **validate** workflow passes (manager tests, every mod builds, settings audit, offline
  co-op tests).
- What changed passed the Windows Sandbox checks in [harness/sandbox](harness/sandbox/README.md)
  on the game build it targets.
- Anything shipped but not fully tested carries `experimental` on its `;@mod` line, so the manager
  shows the yellow **EXPERIMENTAL** tag. The co-op mods stay experimental until a real internet
  match between two PCs has been tested.
- New or risky changes go out as a test version first.

## How to release

1. Set the version in `manager/Cargo.toml` and refresh `manager/Cargo.lock` (`cargo build`).
2. Write the notes in `docs/releases/vX.Y.Z.md`: what changed, what was tested, what is
   experimental. Without that file GitHub generates notes from the commits.
3. Push to `main`. The **release** workflow builds, tests and publishes `vX.Y.Z` with the tag on
   that commit, as a pre-release when the version has a suffix. It creates no commits. If the
   release already exists it does nothing.

To publish an existing tag again (for example after a failed run), run the **release** workflow by
hand with that tag. Don't move or reuse a published tag; fix forward with the next version.

**A bad release:** mark it as a pre-release on GitHub right away. Managers on the stable channel
then stop taking it, and anyone who already has it gets the fix with the next patch release.

## Mods from sources

The manager also lists mods from **sources**: GitHub users and organizations whose repos are
named `scc-*`. `sccmods` is built in; players add more under **+ → SOURCES**. Each such repo
releases on its own, with the same files as ours:

- a release tagged `vX.Y.Z` (pre-releases for test versions),
- `mods.json`: one entry per mod (`stem`, `title`, `tip`, optional `server`, `experimental`,
  `hash`, `tr`),
- `<stem>.zip` per entry; its root goes into the game's `src\system\scripts\`.

[sccmods/scc-hello](https://github.com/sccmods/scc-hello) is the public example and template, with
an automatic release workflow. The mods bundled here also live in `sccmods/scc-*` repos (see
`repos.txt`) but ship in this repo's release, so the manager doesn't fetch them separately. A
source's mod can't take the name (stem) of a bundled mod.
