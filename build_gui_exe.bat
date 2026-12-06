@echo off
REM Build script for VNDB-GUI (CPUI native) - portable single exe
setlocal
set "SCRIPT_DIR=%~dp0"
cd /d "%SCRIPT_DIR%"

set "VERSION_SUFFIX="
if not "%VNDB_GUI_VERSION%"=="" set "VERSION_SUFFIX=-%VNDB_GUI_VERSION%"
if not exist release mkdir release

REM CPUI distribution guide release settings: fat LTO, one codegen unit, strip symbols.
set "CARGO_PROFILE_RELEASE_LTO=fat"
set "CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1"
set "CARGO_PROFILE_RELEASE_STRIP=true"

echo [1/2] Building release...
cargo build --release --locked --bin vndb-gui --manifest-path app\Cargo.toml --target-dir app\target
if errorlevel 1 (
    echo ERROR: Build failed. Check the logs above.
    exit /b 1
)

echo [2/2] Copying portable exe to release...
set "BIN=app\target\release\vndb-gui.exe"
if not exist "%BIN%" (
    echo ERROR: Binary not found: %BIN%
    exit /b 1
)
copy /y "%BIN%" "release\VNDB-GUI%VERSION_SUFFIX%.exe" >nul
if errorlevel 1 (
    echo ERROR: Failed to copy portable exe to release.
    exit /b 1
)

echo ========================================================
echo  SUCCESS! Built: release\VNDB-GUI%VERSION_SUFFIX%.exe
echo ========================================================
