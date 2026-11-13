@echo off
for /d %%E in ("C:\Program Files\Microsoft Visual Studio\18\*") do if exist "%%E\VC\Auxiliary\Build\vcvars32.bat" set VCVARS="%%E\VC\Auxiliary\Build\vcvars32.bat"
call %VCVARS% >nul 2>&1
cd /d "%~dp0"
cl /nologo /std:c++17 /O2 /W4 /EHs-c- scan_test.cpp /Fe:scan_test.exe || exit /b 1
scan_test.exe
echo exit=%ERRORLEVEL%
