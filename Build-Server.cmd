@echo off
setlocal
pushd "%~dp0" || exit /b 1
set "CARGO_HOME=%CD%\offline"
set "CARGO_TARGET_DIR=%CD%\target"
set "CARGO_INCREMENTAL="
if /I "%~1"=="full" goto full
if not "%~1"=="" if /I not "%~1"=="fast" goto usage
echo Building for local play with incremental compilation.
set "CARGO_PROFILE_RELEASE_LTO=off"
set "CARGO_PROFILE_RELEASE_CODEGEN_UNITS=64"
set "CARGO_PROFILE_RELEASE_INCREMENTAL=true"
set "CARGO_PROFILE_RELEASE_OPT_LEVEL=1"
goto build
:full
echo Building with the original production release profile.
set "CARGO_PROFILE_RELEASE_LTO="
set "CARGO_PROFILE_RELEASE_CODEGEN_UNITS="
set "CARGO_PROFILE_RELEASE_INCREMENTAL="
set "CARGO_PROFILE_RELEASE_OPT_LEVEL="
:build
cargo build --locked --offline --release --timings --bin zomboid-rust-native
set "RESULT=%ERRORLEVEL%"
if "%RESULT%"=="0" echo Ready at "%CD%\target\release\zomboid-rust-native.exe"
popd
exit /b %RESULT%
:usage
echo Usage: Build-Server.cmd [fast ^| full]
popd
exit /b 2
