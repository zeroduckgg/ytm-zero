@echo off
echo Putar sebuah lagu, lalu tekan tombol apa saja.
pause >nul
echo === Windows (MB), 6 sampel tiap 10 detik ===
powershell -NoProfile -Command "1..6 | ForEach-Object { $p = Get-Process ytm-zero -ErrorAction SilentlyContinue; if ($p) { '{0:N0} working set, {1:N0} private' -f (($p | Measure-Object WorkingSet64 -Sum).Sum/1MB), (($p | Measure-Object PrivateMemorySize64 -Sum).Sum/1MB) } else { 'aplikasi tidak berjalan' }; Start-Sleep 10 }"
set "ADB=%LOCALAPPDATA%\ytm-tools\sdk\platform-tools\adb.exe"
if exist "%ADB%" (
  echo === Android, lihat baris TOTAL PSS dalam KB ===
  "%ADB%" shell dumpsys meminfo id.pribadi.ytm | findstr /c:"TOTAL"
)
pause
