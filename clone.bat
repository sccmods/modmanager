@echo off
rem Clones every mod in repos.txt into mods\<Folder>\ and the notes into notes\ (or pulls them if
rem already there). Needs git and access to the sccmods repos.
setlocal EnableDelayedExpansion
set "ROOT=%~dp0"
set "BAD=0"
call :get notes sccmods/notes
for /f "usebackq eol=# tokens=1,2" %%A in ("%ROOT%repos.txt") do call :get "mods\%%A" %%B
if not "%BAD%"=="0" (
    echo %BAD% repo^(s^) failed. 1>&2
    exit /b 1
)
exit /b 0

:get
if exist "%ROOT%%~1\.git\" (
    git -C "%ROOT%%~1" pull -q --ff-only || set /a BAD+=1
) else (
    git clone -q "https://github.com/%~2.git" "%ROOT%%~1" || set /a BAD+=1
)
exit /b 0
