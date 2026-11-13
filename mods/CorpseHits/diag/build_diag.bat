@echo off
for /d %%E in ("C:\Program Files\Microsoft Visual Studio\18\*") do if exist "%%E\VC\Auxiliary\Build\vcvars32.bat" set VCVARS="%%E\VC\Auxiliary\Build\vcvars32.bat"
call %VCVARS% >nul 2>&1
cd /d "%~dp0"
cl /nologo /std:c++17 /O2 /MT /W4 /EHs-c- /LD CorpseHitsDiag.cpp /FeCorpseHitsDiag.asi /link /DLL kernel32.lib || exit /b 1
echo Built CorpseHitsDiag.asi
