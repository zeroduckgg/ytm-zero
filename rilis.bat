@echo off
setlocal
cd /d "%~dp0"
set /p V=Nomor versi rilis, mis. 0.2.1 (harus lebih tinggi dari versi sebelumnya): 
if "%V%"=="" exit /b 1
git tag v%V% || ( echo Tag sudah ada atau gagal dibuat. & pause & exit /b 1 )
git push origin v%V% || ( echo Gagal mengirim tag. Jalankan unggah-github.bat dulu. & pause & exit /b 1 )
echo Tag v%V% terkirim. GitHub sedang membangun ytm-zero.exe (cek tab Actions, sekitar 10-15 menit).
echo Untuk Android: buka Releases di GitHub, edit rilis v%V%, lalu unggah APK dengan nama ytm-zero.apk.
pause
