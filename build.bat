@echo off
setlocal
set VSCMD_SKIP_SENDTELEMETRY=1
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
for /f "usebackq delims=" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSDIR=%%i"
call "%VSDIR%\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
if not exist build mkdir build
cl /nologo /EHsc /utf-8 /Fo:build\ /Fe:build\timestamp.exe tools\timestamp.cpp >nul || exit /b 1
for /f %%i in ('build\timestamp.exe') do set VER=%%i
del /q build\timestamp.exe build\timestamp.obj
set /a V2=1%VER:~4,4%-10000, V3=1%VER:~9,4%-10000, V4=1%VER:~13,2%-100
set VERNUM=%VER:~0,4%,%V2%,%V3%,%V4%
set EXE=build\nic-switch_x64.exe
del /q %EXE% %EXE%.sha256 2>nul
rc /nologo /c65001 /dVER_NUM=%VERNUM% /dVER_STR=\"%VER%\" /fo build\app.res res\app.rc || exit /b 1
cl /nologo /EHsc /O2 /utf-8 /DAPP_VER=L\"%VER%\" /Fo:build\ /Fe:%EXE% src\main.cpp src\config.cpp src\net.cpp src\sched.cpp src\theme.cpp src\cli.cpp src\wifi_dlg.cpp build\app.res /link /SUBSYSTEM:WINDOWS /MANIFEST:EMBED /MANIFESTUAC:"level='requireAdministrator' uiAccess='false'" || exit /b 1
del /q build\app.res build\*.obj build\msxml6.tlh build\msxml6.tli 2>nul
rem 簽章：使用 CurrentUser\My 中主體為 nic-switch_x64 的憑證；沒有憑證時設 NOSIGN=1 略過
if not "%NOSIGN%"=="1" signtool sign /q /s My /n nic-switch_x64 /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /d nic-switch_x64 %EXE% || exit /b 1
set SHA=
for /f "skip=1 delims=" %%h in ('certutil -hashfile %EXE% SHA256') do if not defined SHA set SHA=%%h
>%EXE%.sha256 echo %SHA%  nic-switch_x64.exe
echo built %EXE%  version %VER%
echo SHA-256 %SHA%
