@echo off
rem Copies the built mods (out\scripts\*) into the game's scripts folder.
rem   install.bat [<game>\src\system]
rem Without an argument the folder comes from SCCModManager.ini ([Game] SystemDir) next to this file
rem or next to manager\target\release\SCCModManager.exe. Your INI settings are kept: an INI that
rem already exists in the game folder is not overwritten (the mod manager merges new keys in).
setlocal EnableDelayedExpansion
set "ROOT=%~dp0"
set "SYS=%~1"
if not defined SYS for %%F in ("%ROOT%SCCModManager.ini" "%ROOT%manager\target\release\SCCModManager.ini") do (
    if not defined SYS if exist "%%~F" for /f "usebackq tokens=1,* delims==" %%A in ("%%~F") do (
        if /i "%%A"=="SystemDir" set "SYS=%%B"
    )
)
if not defined SYS (
    echo Usage: install.bat "<game>\src\system" 1>&2
    exit /b 2
)
if not exist "%SYS%\Conviction_game.exe" (
    echo "%SYS%" is not the game's src\system folder ^(no Conviction_game.exe^). 1>&2
    exit /b 2
)
if not exist "%ROOT%out\scripts\*.asi" (
    echo Nothing built yet: run build.bat first. 1>&2
    exit /b 2
)
"%SystemRoot%\System32\tasklist.exe" /fi "imagename eq Conviction_game.exe" 2>nul | "%SystemRoot%\System32\find.exe" /i "Conviction_game.exe" >nul
if not errorlevel 1 (
    echo The game is running: close it first. 1>&2
    exit /b 1
)
if not exist "%SYS%\scripts" mkdir "%SYS%\scripts"
set /a N=0
for /r "%ROOT%out\scripts" %%F in (*) do (
    set "REL=%%F"
    set "REL=!REL:%ROOT%out\scripts\=!"
    set "DST=%SYS%\scripts\!REL!"
    rem Logs left by test runs are not installed.
    if /i "!REL:~0,5!"==".log\" set "DST="
    if defined DST (
        for %%D in ("!DST!") do if not exist "%%~dpD" mkdir "%%~dpD"
        if /i "%%~xF"==".ini" (
            if not exist "!DST!" copy /y "%%F" "!DST!" >nul && set /a N+=1
        ) else (
            copy /y "%%F" "!DST!" >nul && set /a N+=1
        )
    )
)
echo Installed !N! file(s) into "%SYS%\scripts".
