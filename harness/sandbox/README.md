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
