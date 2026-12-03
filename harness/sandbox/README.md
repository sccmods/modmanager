# Sandbox product validation

`ui.ps1` is a test-only helper for inspecting windows, capturing the desktop and
sending input **inside** a disposable Windows Sandbox. It refuses to run without
`C:\SCC-Test\sandbox.marker`. Map a dedicated scratch folder there; do not create
that marker on the host.

Use `wsb exec --id <id> --run-as ExistingLogin` to run the helper in the guest.
Screenshots and window inventories go into the mapped scratch folder. Native
input stays in the guest, so host window focus and monitor power are unaffected.
Keep any game source and package mappings read-only and copy them into the guest
before testing. Never map live saves for writing.

These helpers are not packaged with the manager or mods. A successful Sandbox
test covers its Windows image and the available game build, not other game
executables, physical hardware or a real WAN connection.

`feed.ps1 -Configure` sets up an HTTPS fixture feed in that guest only. It creates
a guest certificate and hosts-file entry for `api.github.com`; never run it on the
host. Run it once, and wait for `feed-ready.txt` before refreshing the manager.
It serves `feed/<generation>/routes.json` from the scratch folder, with generation
`1` or `2` in `feed-generation.txt`. It never calls GitHub or publishes anything.
Use only synthetic tokens. Request logs record whether authentication was present,
never its value. `feed-fault.json` can select `Authentication`, or an asset filename
with `Slow`/`Truncate`, to test real download cancellation and failure recovery.
Creating `feed.stop` stops the listener; destroying the Sandbox removes its trust
and network configuration. These fixture tests are separate from real GitHub
downloads and real WAN testing.
