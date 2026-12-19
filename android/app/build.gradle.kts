plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}
android {
    namespace = "id.pribadi.ytm"
    compileSdk = 36
    defaultConfig {
        applicationId = "id.pribadi.ytm"
        minSdk = 26
        targetSdk = 36
        versionCode = 2
        versionName = "0.2.1"
        ndk { abiFilters += "arm64-v8a" }
    }
    // Pemakaian pribadi: release ditandatangani dengan kunci debug.
    buildTypes { getByName("release") { signingConfig = signingConfigs.getByName("debug") } }
    lint { checkReleaseBuilds = false }
    compileOptions {
        isCoreLibraryDesugaringEnabled = true
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}

dependencies {
    implementation("androidx.media3:media3-exoplayer:1.11.1")
    implementation("androidx.media3:media3-session:1.11.1")
    implementation("com.github.TeamNewPipe:NewPipeExtractor:v0.27.1")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("androidx.core:core:1.15.0")
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs_nio:2.1.5")
}
