@echo off
cd /d "%~dp0"
set "ADB=%LOCALAPPDATA%\ytm-tools\sdk\platform-tools\adb.exe"
"%ADB%" get-state >nul 2>&1 || ( echo HP belum terdeteksi. Sambungkan USB dan izinkan USB debugging. & pause & exit /b 1 )
"%ADB%" logcat -c
"%ADB%" shell am force-stop id.pribadi.ytm
"%ADB%" shell am start -n id.pribadi.ytm/.MainActivity
timeout /t 10 /nobreak >nul
"%ADB%" logcat -d AndroidRuntime:E DEBUG:F libc:F RustStdoutStderr:V *:S > crash.txt
"%ADB%" logcat -d -b crash >> crash.txt
echo Selesai. Kirim isi file crash.txt.
notepad crash.txt
