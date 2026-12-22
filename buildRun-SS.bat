@echo off
setlocal
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

echo Iniciando BuildNRun

cd /d "%~dp0src\SourceCode"
if errorlevel 1 (
    echo [ERRO] Pasta src\SourceCode nao encontrada.
    pause
    exit /b 1
)

cargo build
if errorlevel 1 (
    echo [ERRO] Build falhou.
    pause
    exit /b 1
)

echo Copiando SourceStudio.exe para a raiz...
copy /Y "target\debug\SourceStudio.exe" "%~dp0SourceStudio.exe"
if errorlevel 1 (
    echo [ERRO] Falha ao copiar SourceStudio.exe.
    pause
    exit /b 1
)

pause