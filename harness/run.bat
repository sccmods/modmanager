@echo off
rem Offline harness: loads built mod ASIs into a host that has the game exe mapped (no game code runs)
rem and prints their logs. See harness\README.md.
rem   harness\run.bat [--exe <exe or folder>] [--wait <s>] [--keep-log-off] [--no-render | --render-late <ms>]
rem                   <Mod|all|x.asi> ...
rem Game exe: --exe, else %SCC_GAME_EXE%, else the Ubisoft Connect install. Read only.
setlocal
for %%I in ("%~dp0..") do set "ROOT=%%~fI"
set "HOBJ=%ROOT%\out\obj\harness"
if not exist "%HOBJ%" mkdir "%HOBJ%"
for %%F in ("%~dp0host.cpp") do set "SRCSTAMP=%%~tzF"
set "BUILT="
if exist "%HOBJ%\built.txt" set /p BUILT=<"%HOBJ%\built.txt"
if exist "%HOBJ%\harness.exe" if "%BUILT%"=="%SRCSTAMP%" goto :run

call "%ROOT%\common\msvc.bat"
if errorlevel 1 exit /b 1
set "B=%HOBJ%\build-%RANDOM%%RANDOM%"
mkdir "%B%" || exit /b 1
cl /nologo /std:c++17 /O1 /MT /W4 /EHsc /GS- /wd4100 /wd4996 "%~dp0host.cpp" /Fo"%B%\\" /Fe"%B%\harness.exe" ^
   /link /MACHINE:X86 /SAFESEH:NO /BASE:0x20000000 /FIXED /DYNAMICBASE:NO /LARGEADDRESSAWARE /INCREMENTAL:NO >"%B%\cl.txt"
if errorlevel 1 (
    type "%B%\cl.txt"
    echo error: building the harness failed 1>&2
    exit /b 1
)
rem a running harness.exe can be renamed but not overwritten
if exist "%HOBJ%\harness.exe" move /y "%HOBJ%\harness.exe" "%B%\harness.old.exe" >nul
move /y "%B%\harness.exe" "%HOBJ%\harness.exe" >nul || exit /b 1
>"%HOBJ%\built.txt" echo %SRCSTAMP%
rem only our own build dir: others may be building right now (a still running old exe stays behind)
rd /s /q "%B%" 2>nul

:run
"%HOBJ%\harness.exe" --root "%ROOT%" %*
exit /b %errorlevel%
