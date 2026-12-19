@echo off
setlocal
cd /d "%~dp0"
set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"
set "APP=%LOCALAPPDATA%\Programs\YTM Zero"
if not exist tools\yt-dlp.exe ( echo Jalankan siapkan-dan-uji.bat dulu. & pause & exit /b 1 )
cargo build --release -p ytm-desktop || ( echo Build gagal. & pause & exit /b 1 )
taskkill /im ytm-zero.exe /f >nul 2>&1
taskkill /im ytm-desktop.exe /f >nul 2>&1
rem Hapus pemasangan lama (nama YTM Pribadi). Data di %APPDATA% tidak disentuh.
rmdir /s /q "%LOCALAPPDATA%\Programs\YTM Pribadi" 2>nul
powershell -NoProfile -Command "Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'YTM Pribadi.lnk') -ErrorAction SilentlyContinue"
if not exist "%APP%\tools" mkdir "%APP%\tools"
copy /y target\release\ytm-zero.exe "%APP%\" >nul || ( echo Gagal menyalin. & pause & exit /b 1 )
copy /y tools\*.exe "%APP%\tools\" >nul
powershell -NoProfile -Command "$s=(New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'YTM Zero.lnk')); $s.TargetPath=Join-Path $env:LOCALAPPDATA 'Programs\YTM Zero\ytm-zero.exe'; $s.Save()"
echo Terpasang. Cari "YTM Zero" di Start Menu.
pause
