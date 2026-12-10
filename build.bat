@echo off
rem Builds the ASI mods (32-bit DLLs renamed .asi) for Splinter Cell: Conviction.
rem
rem   build.bat                 every mods\<Mod>\ that has a src\ folder
rem   build.bat Sights Taser    only these (mod folder names)
rem
rem Per mod: tools\check-ini.exe on its INI(s), compile into out\obj\<Mod>\, then
rem   out\scripts\<Stem>.asi + <Stem>.ini + <Stem>.lang (its ;@ text translated)
rem                                          what goes into the game's scripts folder (install.bat)
rem   out\release\<Stem>.zip                 the same files at the zip root
rem Stops at the first failure with a non-zero exit code.
rem
rem Optional mods\<Mod>\mod.cfg, one key=value per line (no spaces around "=", # starts a comment);
rem every key is optional and paths are relative to the mod folder:
rem   name=<Stem>          output file name without .asi       (default Conviction<Mod>)
rem   sources=<files>      .cpp files, wildcards allowed       (default src\*.cpp)
rem   ini=<files>          INI files shipped with the ASI      (default <Stem>.ini if it exists)
rem   checkini=0           do not run check-ini on them        (default 1)
rem   opt=<flags>          optimisation flags                  (default /O1)
rem   eh=<flag>            exception model                     (default /EHs-c-)
rem   warn=<flag>          warning level                       (default /W4)
rem   cflags=<flags>       extra compiler flags (/D, /arch, /fp, /wd ...)
rem   libs=<libs>          extra import libraries (kernel32.lib user32.lib are always linked;
rem                        an import library only adds imports the code really uses)
rem   ldflags=<flags>      extra linker flags
rem   resource=<file>      optional Windows resource script (.rc), compiled with rc.exe
rem   crt=static           link the whole CRT statically instead of the hybrid CRT (default hybrid).
rem                        Needed when lockstep co-op results depend on CRT math (sin, exp, ...):
rem                        ucrtbase.dll differs between Windows versions and Wine, a static copy does not.
rem   extra=<files>><dir>  more files shipped in a subfolder of scripts (and of the zip), not checked
rem                        by check-ini; several groups separated by spaces. E.g. extra=templates\*.ini>UMDMods
rem
rem Failures inside ( ) blocks jump to a label: "exit /b 1" there can lose its code under cmd /c.
setlocal EnableExtensions EnableDelayedExpansion
set "ROOT=%~dp0"
set "ROOT=%ROOT:~0,-1%"
set "OUT=%ROOT%\out"
call "%ROOT%\common\msvc.bat"
if errorlevel 1 goto :fail

rem Smallest binaries: /O1 + /GL/LTCG + COMDAT folding, no RTTI / C++ exceptions / security cookies,
rem and the "hybrid CRT": static vcruntime, UCRT from ucrtbase.dll (part of Windows 10+ and Wine).
rem /EMITPOGOPHASEINFO drops the linker's POGO debug record.
set "BASE_CFLAGS=/nologo /std:c++17 /Oi /GS- /Gy /Gw /GL /MT /GR- /DNDEBUG /D_CRT_SECURE_NO_WARNINGS /I"%ROOT%\common""
set "BASE_LDFLAGS=/DLL /MACHINE:X86 /LTCG /OPT:REF /OPT:ICF /INCREMENTAL:NO /MANIFEST:NO /DEBUG:NONE /Brepro /EMITPOGOPHASEINFO kernel32.lib user32.lib"
set "HYBRID_CRT=/NODEFAULTLIB:libucrt.lib ucrt.lib"
set "KNOWN_KEYS= name sources ini checkini opt eh warn cflags libs ldflags resource crt extra "

set "MODS="
if "%~1"=="" (
    for /d %%D in ("%ROOT%\mods\*") do if exist "%%D\src\" set "MODS=!MODS! %%~nxD"
) else (
    for %%A in (%*) do (
        if not exist "%ROOT%\mods\%%~A\src\" (
            echo error: mods\%%~A\src not found 1>&2
            goto :fail
        )
        set "MODS=!MODS! %%~A"
    )
)
if not defined MODS (
    echo error: no mods found under %ROOT%\mods 1>&2
    goto :fail
)

if not exist "%OUT%\obj" mkdir "%OUT%\obj"
if not exist "%OUT%\scripts" mkdir "%OUT%\scripts"
if not exist "%OUT%\release" mkdir "%OUT%\release"
set "SIZES=%OUT%\obj\sizes.txt"
type nul > "%SIZES%"

set /a COUNT=0
for %%M in (%MODS%) do (
    call :build_mod %%M
    if errorlevel 1 (
        echo.
        echo FAILED: %%M 1>&2
        goto :fail
    )
    set /a COUNT+=1
)

echo.
echo  ASI                                      bytes
echo  -----------------------------------  ---------
for /f "usebackq tokens=1,2" %%A in ("%SIZES%") do (
    set "COL=%%A                                    "
    set "NUM=         %%B"
    echo  !COL:~0,35!  !NUM:~-9!
)
echo.
echo Built %COUNT% mod(s): out\scripts\ and out\release\
exit /b 0

:fail
exit /b 1


rem ---------------------------------------------------------------------------------------------
rem :build_mod <ModFolder>  - one mod; errorlevel 1 on failure
:build_mod
setlocal EnableDelayedExpansion
set "PUSHED="
set "MOD=%~1"
set "MD=%ROOT%\mods\%MOD%"
set "C_name=Conviction%MOD%"
set "C_sources=src\*.cpp"
set "C_ini="
set "C_checkini=1"
set "C_opt=/O1"
set "C_eh=/EHs-c-"
set "C_warn=/W4"
set "C_cflags="
set "C_libs="
set "C_ldflags="
set "C_resource="
set "C_crt=hybrid"
set "C_extra="
if exist "%MD%\mod.cfg" (
    for /f "usebackq eol=# tokens=1,* delims==" %%A in ("%MD%\mod.cfg") do (
        if "!KNOWN_KEYS: %%A =!"=="!KNOWN_KEYS!" (
            echo error: mods\%MOD%\mod.cfg: unknown key "%%A" 1>&2
            goto :mod_fail
        )
        set "C_%%A=%%B"
    )
)
set "CRTLIBS="
if /i "!C_crt!"=="hybrid" set "CRTLIBS=%HYBRID_CRT%"
if /i not "!C_crt!"=="hybrid" if /i not "!C_crt!"=="static" (
    echo error: mods\%MOD%\mod.cfg: crt must be hybrid or static 1>&2
    goto :mod_fail
)
pushd "%MD%" || goto :mod_fail
set "PUSHED=1"
if not defined C_ini if exist "!C_name!.ini" set "C_ini=!C_name!.ini"

echo.
echo === %MOD% -^> !C_name!.asi ^(!C_crt! CRT^)

rem INI files (wildcards expanded here)
set "INIS="
for %%F in (!C_ini!) do (
    if not exist "%%F" (
        echo error: mods\%MOD%\%%F not found 1>&2
        goto :mod_fail
    )
    set "INIS=!INIS! "%%F""
)
if defined INIS if "!C_checkini!"=="1" (
    "%ROOT%\tools\check-ini.exe" !INIS!
    if errorlevel 1 goto :mod_fail
)

set "OBJ=%OUT%\obj\%MOD%"
if exist "%OBJ%" rd /s /q "%OBJ%"
mkdir "%OBJ%" || goto :mod_fail
set "RESOURCE="
if defined C_resource (
    rc /nologo /fo "%OBJ%\mod.res" "!C_resource!"
    if errorlevel 1 goto :mod_fail
    set "RESOURCE="%OBJ%\mod.res""
)
cl %BASE_CFLAGS% !C_opt! !C_eh! !C_warn! !C_cflags! /LD !C_sources! /Fo"%OBJ%\\" /Fe"%OBJ%\!C_name!.asi" ^
   /link %BASE_LDFLAGS% !CRTLIBS! /IMPLIB:"%OBJ%\!C_name!.lib" !C_libs! !C_ldflags! !RESOURCE!
if errorlevel 1 goto :mod_fail
if not exist "%OBJ%\!C_name!.asi" goto :mod_fail

rem No ASI may depend on the VC++ redistributable.
dumpbin /nologo /imports "%OBJ%\!C_name!.asi" > "%OBJ%\imports.txt" || goto :mod_fail
findstr /i /r /c:"vcruntime[0-9]*\.dll" /c:"msvcp[0-9]*\.dll" "%OBJ%\imports.txt" >nul
if not errorlevel 1 (
    echo error: !C_name!.asi imports the VC++ runtime: 1>&2
    findstr /i /r /c:"vcruntime[0-9]*\.dll" /c:"msvcp[0-9]*\.dll" "%OBJ%\imports.txt" 1>&2
    goto :mod_fail
)

rem The package (asi + INIs + extras) is laid out in %OBJ%\package, then copied to out\scripts and zipped.
set "PKG=%OBJ%\package"
mkdir "%PKG%" || goto :mod_fail
copy /y "%OBJ%\!C_name!.asi" "%PKG%\" >nul || goto :mod_fail
for %%F in (!C_ini!) do (
    copy /y "%%F" "%PKG%\" >nul
    if errorlevel 1 goto :mod_fail
    if exist "%%~dpnF.lang" (
        copy /y "%%~dpnF.lang" "%PKG%\" >nul
        if errorlevel 1 goto :mod_fail
    )
)
if defined C_extra (
    call :copy_extras
    if errorlevel 1 goto :mod_fail
)
popd
set "PUSHED="
xcopy /e /i /y /q "%PKG%" "%OUT%\scripts" >nul || goto :mod_fail
set "ZIPFILES="
for /f "delims=" %%E in ('dir /b "%PKG%"') do set "ZIPFILES=!ZIPFILES! "%%E""
if exist "%OUT%\release\!C_name!.zip" del /q "%OUT%\release\!C_name!.zip"
"%SystemRoot%\System32\tar.exe" -a -c -f "%OUT%\release\!C_name!.zip" -C "%PKG%" !ZIPFILES! || goto :mod_fail

for %%F in ("%OBJ%\!C_name!.asi") do echo !C_name!.asi %%~zF>> "%SIZES%"
exit /b 0

:mod_fail
if defined PUSHED popd
exit /b 1

rem extra=<files>><subfolder> ... : copies each group into %PKG%\<subfolder> (run inside the mod folder)
:copy_extras
set "REST=!C_extra!"
:copy_extras_next
if not defined REST exit /b 0
for /f "tokens=1,*" %%X in ("!REST!") do (
    set "ITEM=%%X"
    set "REST=%%Y"
)
set "EGLOB="
set "ESUB="
for /f "tokens=1,2 delims=>" %%P in ("!ITEM!") do (
    set "EGLOB=%%P"
    set "ESUB=%%Q"
)
if not defined ESUB (
    echo error: mods\%MOD%\mod.cfg: extra entry "!ITEM!" is not files^>subfolder 1>&2
    goto :copy_extras_fail
)
if not exist "%PKG%\!ESUB!" mkdir "%PKG%\!ESUB!"
set "ECOUNT=0"
for %%F in (!EGLOB!) do (
    copy /y "%%F" "%PKG%\!ESUB!\" >nul
    if errorlevel 1 goto :copy_extras_fail
    set /a ECOUNT+=1
)
if "!ECOUNT!"=="0" (
    echo error: mods\%MOD%\mod.cfg: extra "!EGLOB!" matches no file 1>&2
    goto :copy_extras_fail
)
echo !ECOUNT! file^(s^) -^> !ESUB!\
goto :copy_extras_next
:copy_extras_fail
exit /b 1
