@echo off
net session >nul 2>&1
if errorlevel 1 (
  powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
  exit /b
)
cd /d "%~dp0"
if not exist Cargo.toml (
  echo Taruh file ini di folder ytm, di sebelah Cargo.toml.
  pause & exit /b 1
)
echo [1/4] Memasang C++ Build Tools (beberapa GB, mohon tunggu)...
curl.exe -fL -o "%TEMP%\vs_BuildTools.exe" https://aka.ms/vs/17/release/vs_BuildTools.exe
if errorlevel 1 ( echo Gagal mengunduh Build Tools. Cek internet. & pause & exit /b 1 )
start /wait "" "%TEMP%\vs_BuildTools.exe" --passive --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended
if errorlevel 3010 if not errorlevel 3011 (
  echo Restart komputer, lalu jalankan file ini lagi.
  pause & exit /b 0
)
echo [2/4] Memasang Rust...
curl.exe -fL -o "%TEMP%\rustup-init.exe" https://win.rustup.rs/x86_64
if errorlevel 1 ( echo Gagal mengunduh Rust. Cek internet. & pause & exit /b 1 )
"%TEMP%\rustup-init.exe" -y --default-toolchain stable-x86_64-pc-windows-msvc
set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"
where cargo >nul 2>&1
if errorlevel 1 (
  echo Rust belum terpasang. Cek pesan error di atas.
  pause & exit /b 1
)
rustup default stable-msvc
echo [3/4] Menjalankan tes...
cargo test -p ytm-core -p ytm-db
if errorlevel 1 (
  echo Tes gagal. Kalau ada "link.exe not found", restart lalu jalankan lagi.
  pause & exit /b 1
)
echo [4/4] Menjalankan aplikasi...
cargo run -p ytm-desktop
pause
