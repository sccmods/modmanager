@echo off
setlocal
for %%I in ("%~dp0..") do set "ROOT=%%~fI"
call "%ROOT%\common\msvc.bat"
if errorlevel 1 exit /b 1
set "OBJ=%ROOT%\out\obj\Steam-tests"
if not exist "%OBJ%" mkdir "%OBJ%"
cl /nologo /std:c++17 /O1 /MT /EHsc /W4 /I"%ROOT%\common" "%~dp0steam_test.cpp" /Fo"%OBJ%\\" /Fe"%OBJ%\steam_test.exe" /link /BASE:0x400000 /FIXED /DYNAMICBASE:NO user32.lib
if errorlevel 1 exit /b 1
for %%B in (0 1 2 3 4) do (
    "%OBJ%\steam_test.exe" %%B
    if errorlevel 1 exit /b 1
)
