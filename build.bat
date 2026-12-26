@echo off
setlocal
set VSCMD_SKIP_SENDTELEMETRY=1
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
set "VSDIR="
if exist "%VSWHERE%" (
    for /f "usebackq delims=" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSDIR=%%i"
)
if not defined VSDIR if exist "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat" set "VSDIR=C:\Program Files\Microsoft Visual Studio\18\Community"
if not defined VSDIR if exist "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" set "VSDIR=C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools"
if not defined VSDIR (
    echo 找不到 Visual Studio MSVC x64 建置工具
    exit /b 1
)
call "%VSDIR%\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1

for /f %%i in ('powershell -NoProfile -Command "Get-Date -Format yyyyMMdd_HHmmss"') do set VER=%%i
set APP_VER=%VER%

if not exist build mkdir build
set EXE=build\nic-switch_x64.exe
del /q %EXE% %EXE%.sha256 2>nul

cargo build --release --target x86_64-pc-windows-msvc --offline || exit /b 1
copy /y target\x86_64-pc-windows-msvc\release\nic-switch_x64.exe %EXE% >nul || exit /b 1

rem 簽章：使用 CurrentUser\My 中主體為 nic-switch_x64 的憑證；沒有憑證時設 NOSIGN=1 略過
if not "%NOSIGN%"=="1" signtool sign /q /s My /n nic-switch_x64 /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /d nic-switch_x64 %EXE% || exit /b 1

set SHA=
for /f "skip=1 delims=" %%h in ('certutil -hashfile %EXE% SHA256') do if not defined SHA set SHA=%%h
>%EXE%.sha256 echo %SHA%  nic-switch_x64.exe
echo built %EXE%  version %VER%
echo SHA-256 %SHA%
