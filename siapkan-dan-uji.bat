@echo off
cd /d "%~dp0"
set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"
if not exist tools mkdir tools
echo [1/3] Mengunduh yt-dlp...
curl.exe -fL -o tools\yt-dlp.exe https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe
if errorlevel 1 ( echo Gagal mengunduh yt-dlp. & pause & exit /b 1 )
echo [2/3] Mengunduh Deno...
curl.exe -fL -o tools\deno.zip https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip
if errorlevel 1 ( echo Gagal mengunduh Deno. & pause & exit /b 1 )
tar.exe -xf tools\deno.zip -C tools
del tools\deno.zip
echo [3/3] Menguji stream...
cargo run -p ytm-player --example probe
if errorlevel 1 ( echo Uji gagal. Kirim pesan error di atas. & pause & exit /b 1 )
cargo run -p ytm-desktop
pause
