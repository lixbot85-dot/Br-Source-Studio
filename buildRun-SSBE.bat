@echo off
setlocal
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

echo Build SSBE (release)...

cd /d "%~dp0src\Backend"
if errorlevel 1 (
    echo [ERRO] Pasta src\Backend nao encontrada.
    pause
    exit /b 1
)

cargo build --release
if errorlevel 1 (
    echo [ERRO] Build SSBE falhou.
    pause
    exit /b 1
)

if not exist "%~dp0bin\Backend" mkdir "%~dp0bin\Backend"
copy /Y "target\release\SSBE.exe" "%~dp0bin\Backend\SSBE.exe"
echo SSBE.exe copiado para bin\Backend\
pause