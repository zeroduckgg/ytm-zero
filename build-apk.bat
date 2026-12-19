@echo off
setlocal
cd /d "%~dp0"
set "T=%LOCALAPPDATA%\ytm-tools"
set "ANDROID_HOME=%T%\sdk"
set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"
if not exist "%T%\sdk\cmdline-tools" mkdir "%T%\sdk\cmdline-tools"
if not exist "%T%\jdk" (
  mkdir "%T%\jdk"
  curl.exe -fL -o "%T%\jdk.zip" https://aka.ms/download-jdk/microsoft-jdk-17-windows-x64.zip || goto :fail
  tar.exe -xf "%T%\jdk.zip" -C "%T%\jdk" || goto :fail
)
for /d %%D in ("%T%\jdk\jdk*") do set "JAVA_HOME=%%D"
if not exist "%T%\sdk\cmdline-tools\latest" (
  curl.exe -fL -o "%T%\cmd.zip" https://dl.google.com/android/repository/commandlinetools-win-13114758_latest.zip || goto :fail
  tar.exe -xf "%T%\cmd.zip" -C "%T%\sdk\cmdline-tools" || goto :fail
  ren "%T%\sdk\cmdline-tools\cmdline-tools" latest
)
set "SM=%T%\sdk\cmdline-tools\latest\bin\sdkmanager.bat"
echo Ketik y lalu Enter untuk menyetujui lisensi Android SDK.
call "%SM%" --licenses
call "%SM%" "platform-tools" "platforms;android-36" "build-tools;36.0.0" || goto :fail
rem Skia butuh NDK r30 atau lebih baru.
set "NDKPKG="
for /f "tokens=1 delims=| " %%N in ('call "%SM%" --list 2^>nul ^| findstr /r /c:"ndk;3[0-9]\."') do set "NDKPKG=%%N"
set "CH=0"
if not defined NDKPKG (
  set "CH=3"
  for /f "tokens=1 delims=| " %%N in ('call "%SM%" --list --channel^=3 2^>nul ^| findstr /r /c:"ndk;3[0-9]\."') do set "NDKPKG=%%N"
)
if not defined NDKPKG ( echo NDK r30 tidak ditemukan di daftar sdkmanager. & goto :fail )
echo Memakai %NDKPKG%
call "%SM%" --channel=%CH% "%NDKPKG%" || goto :fail
set "ANDROID_NDK_HOME=%ANDROID_HOME%\ndk\%NDKPKG:~4%"
if not exist "%T%\gradle-8.13" (
  curl.exe -fL -o "%T%\gradle.zip" https://services.gradle.org/distributions/gradle-8.13-bin.zip || goto :fail
  tar.exe -xf "%T%\gradle.zip" -C "%T%" || goto :fail
)
rustup target add aarch64-linux-android || goto :fail
cargo install cargo-ndk || goto :fail
set "LIBCLANG_PATH=%ProgramFiles%\LLVM\bin"
if not exist "%LIBCLANG_PATH%\libclang.dll" (
  echo Memasang LLVM. Pilih Yes kalau Windows meminta izin.
  curl.exe -fL -o "%T%\llvm.exe" https://github.com/llvm/llvm-project/releases/download/llvmorg-18.1.8/LLVM-18.1.8-win64.exe || goto :fail
  powershell -NoProfile -Command "Start-Process -FilePath (Join-Path $env:LOCALAPPDATA 'ytm-tools\llvm.exe') -ArgumentList '/S' -Verb RunAs -Wait"
)
if not exist "%LIBCLANG_PATH%\libclang.dll" ( echo libclang.dll belum ada setelah memasang LLVM. & goto :fail )
rem libclang butuh header dasar C (stdbool.h); pakai milik NDK.
set "C_INCLUDE_PATH="
for /d %%D in ("%ANDROID_NDK_HOME%\toolchains\llvm\prebuilt\windows-x86_64\lib\clang\*") do set "C_INCLUDE_PATH=%%D\include"
if not exist "%C_INCLUDE_PATH%\stdbool.h" ( echo stdbool.h tidak ditemukan di NDK. & goto :fail )
rem cargo-ndk menyetel platform 26; Slint perlu android.jar dari SDK 36.
set "ANDROID_JAR=%ANDROID_HOME%\platforms\android-36\android.jar"
if not exist "%ANDROID_JAR%" ( echo android.jar tidak ditemukan. & goto :fail )
rem Paksa tautkan ulang agar memakai libc++ dari NDK yang sekarang.
cargo clean --release --target aarch64-linux-android -p ytm-ui
rem Header NDK r30 menuntut target berversi. Nama dengan tanda hubung ini
rem diutamakan bindgen dibanding variabel yang disetel cargo-ndk.
set "NDKF=%ANDROID_NDK_HOME:\=/%"
set "SYS=%NDKF%/toolchains/llvm/prebuilt/windows-x86_64/sysroot"
set "BINDGEN_EXTRA_CLANG_ARGS_aarch64-linux-android=--target=aarch64-linux-android26 --sysroot=%SYS% -I%SYS%/usr/include/aarch64-linux-android"
echo Membangun library, tunggu beberapa menit. Output disimpan di build.log.
cargo ndk -t arm64-v8a --platform 26 -o android\app\src\main\jniLibs build -p ytm-ui --release > build.log 2>&1
if errorlevel 1 (
  echo Build Rust gagal. Kirim isi build.log yang terbuka.
  notepad build.log
  goto :fail
)
rem Jangan pasang APK yang pasti crash.
"%ANDROID_NDK_HOME%\toolchains\llvm\prebuilt\windows-x86_64\bin\llvm-nm.exe" -D --undefined-only target\aarch64-linux-android\release\libytm_ui.so | findstr /c:"__hash_memory" >nul
if not errorlevel 1 ( echo Simbol __hash_memory masih belum tertaut. & goto :fail )
cd android
set "GRADLE=%T%\gradle-8.13\bin\gradle.bat"
call "%GRADLE%" --stop >nul 2>&1
call "%GRADLE%" assembleRelease
if errorlevel 1 (
  echo Gagal; mencoba sekali lagi setelah menghentikan Gradle yang masih berjalan...
  call "%GRADLE%" --stop >nul 2>&1
  timeout /t 5 /nobreak >nul
  rmdir /s /q app\build\intermediates\dex 2>nul
  call "%GRADLE%" assembleRelease || goto :fail
)
echo.
echo APK: %cd%\app\build\outputs\apk\release\app-release.apk
"%ANDROID_HOME%\platform-tools\adb.exe" install -r app\build\outputs\apk\release\app-release.apk
pause
exit /b 0
:fail
echo Gagal. Kirim pesan error di atas.
pause
exit /b 1
