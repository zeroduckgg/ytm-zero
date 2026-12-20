# YTM Zero

Alur: ui -> core (trait) <- source / player / download / db.
UI merangkai implementasi; modul lain hanya bergantung pada core.

## Windows
Butuh Rust stable (MSVC) dan Visual Studio Build Tools (C++).
    cargo test -p ytm-core -p ytm-db
    cargo run -p ytm-desktop

## Android (arm64)
Butuh JDK 17, Android SDK 36 + NDK, Gradle 8.13; set ANDROID_HOME dan ANDROID_NDK_HOME.
    rustup target add aarch64-linux-android
    cargo install cargo-ndk
    cargo ndk -t arm64-v8a --platform 26 -o android/app/src/main/jniLibs build -p ytm-ui --release
    cd android && gradle installDebug

## License

GPL-3.0-or-later. See `LICENSE` for the full text and `NOTICE.md` for third-party credits.
