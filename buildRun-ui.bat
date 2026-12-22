@echo off
setlocal enabledelayedexpansion

REM ===== Config =====
set "PKG=SourceCodeUi"
set "BIN=SourceStudio-ui"
set "ROOT=%~dp0"
set "OUT_DIR=%ROOT%dist"

REM ===== Localizar o crate (raiz ou src\) =====
set "CRATE_DIR="
if exist "%ROOT%%PKG%\Cargo.toml"     set "CRATE_DIR=%ROOT%%PKG%"
if exist "%ROOT%src\%PKG%\Cargo.toml" set "CRATE_DIR=%ROOT%src\%PKG%"

if "%CRATE_DIR%"=="" (
    echo [ERRO] Crate %PKG% nao encontrado.
    echo        Procurei em:
    echo          %ROOT%%PKG%\Cargo.toml
    echo          %ROOT%src\%PKG%\Cargo.toml
    echo.
    echo Crie o crate em src\%PKG%\ com Cargo.toml e src\main.rs.
    exit /b 1
)
echo [OK] Crate: %CRATE_DIR%

where cargo >nul 2>nul
if errorlevel 1 (
    echo [ERRO] cargo nao encontrado no PATH. Instale: https://rustup.rs
    exit /b 1
)

REM ===== Build =====
echo [1/3] Compilando %PKG% ^(release^)...
pushd "%CRATE_DIR%"
cargo build --release
set "BUILD_ERR=%ERRORLEVEL%"
popd
if not "%BUILD_ERR%"=="0" (
    echo [ERRO] falha na compilacao.
    exit /b 1
)

REM ===== Localizar o exe gerado =====
set "EXE="
if exist "%CRATE_DIR%\target\release\%BIN%.exe" set "EXE=%CRATE_DIR%\target\release\%BIN%.exe"
if not defined EXE if exist "%ROOT%target\release\%BIN%.exe"      set "EXE=%ROOT%target\release\%BIN%.exe"
if not defined EXE if exist "%ROOT%src\target\release\%BIN%.exe"  set "EXE=%ROOT%src\target\release\%BIN%.exe"
if not defined EXE if exist "%CRATE_DIR%\target\release\%PKG%.exe" set "EXE=%CRATE_DIR%\target\release\%PKG%.exe"
if not defined EXE if exist "%ROOT%target\release\%PKG%.exe"      set "EXE=%ROOT%target\release\%PKG%.exe"
if not defined EXE if exist "%ROOT%src\target\release\%PKG%.exe"  set "EXE=%ROOT%src\target\release\%PKG%.exe"

if not defined EXE (
    echo [ERRO] exe nao encontrado em target\release.
    echo        Verifique se [[bin]] name = "%BIN%" esta no Cargo.toml.
    exit /b 1
)
echo [2/3] exe: %EXE%

REM ===== Copiar para dist\ =====
if not exist "%OUT_DIR%" mkdir "%OUT_DIR%"
copy /Y "%EXE%" "%OUT_DIR%\" >nul
echo [3/3] copiado para %OUT_DIR%\

REM ===== Opcional: copiar bin\ (backend + patcher) =====
if exist "%ROOT%bin" (
    if not exist "%OUT_DIR%\bin" mkdir "%OUT_DIR%\bin"
    xcopy /E /I /Y "%ROOT%bin" "%OUT_DIR%\bin" >nul
)

echo.
echo [OK] %OUT_DIR%\%BIN%.exe
echo.
echo Para rodar: %OUT_DIR%\%BIN%.exe
pause
endlocal