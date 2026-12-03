@echo off
rem TEST-ONLY: builds the Sandbox xinput1_3.dll probe (see xinput-probe.cpp).
rem Output: out\sandbox-prod-validation\xinput-probe\xinput1_3.dll. It does not deploy anything.
setlocal
cd /d "%~dp0..\.." || exit /b 1
call common\msvc.bat || exit /b 1
set "OUT=out\sandbox-prod-validation\xinput-probe"
if not exist "%OUT%" mkdir "%OUT%" || exit /b 1
cl /nologo /O2 /MT /W4 /EHs-c- /GS /DUNICODE /D_UNICODE /LD harness\sandbox\xinput-probe.cpp ^
   /Fo"%OUT%\\" /Fd"%OUT%\\" /Fe"%OUT%\xinput1_3.dll" ^
   /link /DEF:harness\sandbox\xinput-probe.def /IMPLIB:"%OUT%\xinput1_3.lib" /PDB:"%OUT%\xinput1_3.pdb" /DEBUG /OPT:REF kernel32.lib || exit /b 1
echo built %OUT%\xinput1_3.dll
