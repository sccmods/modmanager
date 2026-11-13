@echo off
rem Puts the 32-bit MSVC toolset (cl, link, dumpbin) on PATH for the calling script.
rem   call common\msvc.bat || exit /b 1
rem Does nothing if cl is already on PATH. Otherwise finds the newest Visual Studio with the x86
rem C++ tools via vswhere (VS 2022 on GitHub's windows-latest, VS 18 locally), falling back to the
rem usual install folders, and calls its vcvars32.bat once.
rem Not wrapped in setlocal on purpose: the environment must survive the return.

where cl.exe >nul 2>nul && exit /b 0

set "SCC_VCVARS="
set "SCC_VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if exist "%SCC_VSWHERE%" (
    rem vcvars itself runs vswhere.exe from PATH and complains if it is not there
    set "PATH=%PATH%;%ProgramFiles(x86)%\Microsoft Visual Studio\Installer"
    for /f "usebackq delims=" %%I in (`call "%SCC_VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do (
        if exist "%%I\VC\Auxiliary\Build\vcvars32.bat" set "SCC_VCVARS=%%I\VC\Auxiliary\Build\vcvars32.bat"
    )
)
if not defined SCC_VCVARS for /d %%E in ("%ProgramFiles%\Microsoft Visual Studio\18\*" "%ProgramFiles%\Microsoft Visual Studio\2022\*" "%ProgramFiles(x86)%\Microsoft Visual Studio\2022\*") do (
    if not defined SCC_VCVARS if exist "%%~E\VC\Auxiliary\Build\vcvars32.bat" set "SCC_VCVARS=%%~E\VC\Auxiliary\Build\vcvars32.bat"
)
set "SCC_VSWHERE="
if not defined SCC_VCVARS (
    echo error: no Visual Studio with the x86 C++ toolset found ^(vcvars32.bat^). 1>&2
    exit /b 1
)
call "%SCC_VCVARS%" >nul
set "SCC_VCVARS="
where cl.exe >nul 2>nul || (
    echo error: vcvars32.bat ran but cl.exe is still not on PATH. 1>&2
    exit /b 1
)
exit /b 0
