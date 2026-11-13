@echo off
rem Fails if a mod INI lacks the ;@ lines the mod manager needs (format: top of src\schema.rs).
rem Usage: check-ini.bat <file.ini | folder>...   Called by every mod's build.bat.
set "CHK=%~dp0target\release\check-ini.exe"
if not exist "%CHK%" (
  echo check-ini.exe is missing: run "cargo build --release" in %~dp0
  exit /b 1
)
"%CHK%" %*
exit /b %errorlevel%
