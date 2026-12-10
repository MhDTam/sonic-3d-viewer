$ErrorActionPreference = "Stop"

# Build the shared Rust wgpu engine for Android (arm64-v8a + x86_64) and place .so libraries into jniLibs
# Prerequisites:
#   1. Android NDK installed (ANDROID_NDK_HOME set)
#   2. rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
#   3. cargo install cargo-ndk

$jniOut = Join-Path $PSScriptRoot "apps\android\app\src\main\jniLibs"
$manifest = Join-Path $PSScriptRoot "crates\sonic-android-ffi\Cargo.toml"

Write-Host "Building libsonic_android.so for arm64-v8a, armeabi-v7a, x86_64..." -ForegroundColor Cyan
cargo ndk `
    -t arm64-v8a `
    -t armeabi-v7a `
    -t x86_64 `
    -o $jniOut `
    build --release --manifest-path $manifest

Write-Host "Done! Native libraries written to $jniOut" -ForegroundColor Green
Write-Host "Next: Open apps/android in Android Studio or run './gradlew assembleRelease' inside apps/android." -ForegroundColor Yellow
