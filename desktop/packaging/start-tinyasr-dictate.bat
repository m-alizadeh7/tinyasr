@echo off
setlocal EnableExtensions
chcp 65001 >nul
set "HERE=%~dp0"

set "BIN="
if exist "%HERE%tinyasr-dictate.exe" set "BIN=%HERE%tinyasr-dictate.exe"
if not defined BIN if exist "%HERE%..\target\release\tinyasr-dictate.exe" set "BIN=%HERE%..\target\release\tinyasr-dictate.exe"
if not defined BIN if exist "%HERE%desktop\target\release\tinyasr-dictate.exe" set "BIN=%HERE%desktop\target\release\tinyasr-dictate.exe"
if not defined BIN (
  echo tinyasr-dictate.exe was not found next to this script.
  echo Extract the release bundle or build it with: cargo build --release --manifest-path desktop\Cargo.toml
  pause
  exit /b 1
)

set "MODELS="
if exist "%HERE%models\fa.tzf.gz" set "MODELS=%HERE%models"
if not defined MODELS if exist "%HERE%models\fa.tzf" set "MODELS=%HERE%models"
if not defined MODELS if exist "%HERE%..\..\models\fa.tzf.gz" set "MODELS=%HERE%..\..\models"
if not defined MODELS if exist "%HERE%..\models\fa.tzf.gz" set "MODELS=%HERE%..\models"
if not defined MODELS (
  echo models folder was not found next to this script.
  echo Keep the models folder from the release bundle next to tinyasr-dictate.exe.
  pause
  exit /b 1
)

tasklist /FI "IMAGENAME eq tinyasr-dictate.exe" 2>nul | find /I "tinyasr-dictate.exe" >nul
if not errorlevel 1 (
  echo tinyasr-dictate is already running. Press Ctrl+Alt+Space to start or stop dictation.
  timeout /t 2 >nul
  exit /b 0
)

start "tinyasr-dictate" /min "%BIN%" --models-dir "%MODELS%"
exit /b 0
