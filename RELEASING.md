# Releasing

This repo publishes two kinds of release, each on its own schedule:

- **The manager**, `vX.Y.Z`: `SCCModManager.exe` (what the manager updates itself from) and
  `SCCModManager-Setup.exe` (the same exe; under that name it installs itself). Workflow `release`.
- **The mod pack**, `mods-YYYY.MM.DD`: one `<Stem>.zip` per mod, `mods.json` (titles, tips,
  hashes) and `sources.txt` (the mod commits and this repo's build inputs it was built from).
  Workflow `mods`.

The manager reads both: it takes `mods.json` and each mod's zip from the first stable
(non-pre-release) release in GitHub's list that has them, and its own updates only from releases
with the exe whose `v` tag is a higher version, so a `mods-` tag is never taken for a manager
version. A mod fix doesn't need a manager release, and a manager release doesn't touch the mods.

`v0.0.0` to `v0.2.5` are from before the split and still carry `mods.json` and the zips. They stay
pre-releases, so the pack is the only stable release with mods. GitHub's list isn't reliably in date
order (`v0.2.5` lists above the newer first pack), so marking one stable again would make managers
take its old mods.

Releases carry no notes.

## Versions (the manager)

Tags are `vMAJOR.MINOR.PATCH` ([Semantic Versioning](https://semver.org)); the version lives in
`manager/Cargo.toml`.

| Part | Raise it for | Example |
|---|---|---|
| PATCH | Fixes only. No new settings, nothing removed. | `v1.0.1` |
| MINOR | New features, settings or sources; nothing older setups rely on goes away. | `v1.1.0` |
| MAJOR | Anything an older setup can't take: settings or profile formats older managers can't read, a game build no longer supported. | `v2.0.0` |

**Test versions** are `vX.Y.Z-rc.N` (or `-beta.N`) and are published as GitHub pre-releases. Only
managers with **+ → MOD MANAGER → TEST VERSIONS** on install them; `rc.1` < `rc.2` < the release.

A stable manager release is marked **Latest**; a pre-release and the mod pack never are. The site's
Download button follows `releases/latest/download/SCCModManager-Setup.exe`, so Latest is always the
newest stable manager.

## The mod pack

The **mods** workflow builds every repo in `repos.txt` at its newest commit and publishes a pack
when a mod's build changed:

- **When.** Every 6 hours, on a push to `main` that changes what the mods are built with
  (`common\`, `build.bat`, `tools\`, `repos.txt`, `check-ini`'s sources), or right away with
  `gh workflow run mods.yml --repo sccmods/modmanager` (`-f force=true` publishes even if nothing changed).
- **Only what changed.** A cheap first job compares the repos' commits and the build inputs with the
  pack's `sources.txt`; nothing new, nothing runs. Otherwise it builds and tests (settings audit,
  offline co-op tests) and publishes only if `mods.json` differs from the pack's. The builds are
  reproducible and the manager offers a mod only when its `.asi` hash differs from the installed
  one, so players download just the mods that changed.
- **One stable pack.** Managers take the first stable pack in GitHub's list, which isn't reliably in
  date order, so only one is stable. Publishing a pack turns the previous one into a pre-release and
  deletes the older ones with their tags. The previous one has to stay: a manager keeps the release
  list it fetched (15 minutes, longer while it stays open) and downloads the zips at the URLs in it,
  so deleting that pack makes those downloads fail as `NOT FOUND`.
- **Co-op.** Both players need matching `server` mods (the CO-OP CODE shows a mismatch): **UPDATE
  ALL** on both PCs. The list of `server` mods, `common\coop-mods.inc`, is compiled into the manager
  and SYNC, so adding a server mod still needs a manager release.

**A bad mod:** revert or fix it in its repo and run the mods workflow; the new pack replaces the
old one. Don't delete the pack without a replacement: managers would fall back to an older
release's `mods.json`.

## What players get

- **Automatic updates.** The manager checks GitHub when it starts and installs a newer release
  (a test version only with TEST VERSIONS on), then restarts. It doesn't while the game runs.
  **UPDATE AUTOMATICALLY** under **+ → MOD MANAGER** switches this off.
- **Going back.** Any listed version can be picked under **+ → MOD MANAGER**. Choosing an older
  one switches automatic updates off first, so it isn't updated again on the next start.
- **Mods** update from the **+** button (**UPDATE ALL**), keeping settings and switched-off mods off.

## What may be released

- The **validate** workflow passes (manager tests, every mod builds, settings audit, offline
  co-op tests). The release and mods workflows run the same checks before they publish.
- What changed passed the Windows Sandbox checks in [harness/sandbox](harness/sandbox/README.md)
  on the game build it targets.
- Anything shipped but not fully tested carries `experimental` on its `;@mod` line, so the manager
  shows the yellow **EXPERIMENTAL** tag. The co-op mods stay experimental until a real internet
  match between two PCs has been tested.
- New or risky manager changes go out as a test version first.

## How to release the manager

1. Set the version in `manager/Cargo.toml` and refresh `manager/Cargo.lock` (`cargo build`).
2. Push to `main`. The **release** workflow builds, tests and publishes `vX.Y.Z` with the tag on
   that commit, as a pre-release when the version has a suffix. It creates no commits. If the
   release already exists it does nothing.

To publish an existing tag again (for example after a failed run), run the **release** workflow by
hand with that tag. Don't move or reuse a published tag; fix forward with the next version.

**A bad release:** mark it as a pre-release on GitHub right away. Managers on the stable channel
then stop taking it, and anyone who already has it gets the fix with the next patch release.

## Mods from sources

The manager also lists mods from **sources**: GitHub users and organizations whose repos are
named `scc-*`. `sccmods` is built in; players add more under **+ → SOURCES**. Each such repo
releases on its own, with the same files as the mod pack:

- a release tagged `vX.Y.Z` (pre-releases for test versions),
- `mods.json`: one entry per mod (`stem`, `title`, `tip`, optional `server`, `experimental`,
  `hash`, `tr`),
- `<stem>.zip` per entry; its root goes into the game's `src\system\scripts\`.

[sccmods/scc-hello](https://github.com/sccmods/scc-hello) is the public example and template, with
an automatic release workflow. The mods in the pack also live in `sccmods/scc-*` repos (see
`repos.txt`) but ship in the pack, so the manager doesn't fetch them separately. A source's mod
can't take the name (stem) of a mod in the pack.
