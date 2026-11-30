#!/usr/bin/env bash
# Сборка Android-клиента: .so с ядром, Kotlin-биндинги, APK.
# Нужны: Android SDK (platform 35, build-tools 35.0.0, NDK 27), JDK 17+,
# rustup с целью aarch64-linux-android.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# Цель aarch64-linux-android ставится через rustup; системный cargo её не знает.
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
SDK="${ANDROID_HOME:-$HOME/android-sdk}"
NDK="${ANDROID_NDK_HOME:-$SDK/ndk/27.2.12479018}"
# Gradle ищет SDK только по этим переменным или в local.properties
# (файл в репозиторий не кладём).
export ANDROID_HOME="$SDK"
export ANDROID_SDK_ROOT="$SDK"
TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64"
TARGET=aarch64-linux-android
LIB="$ROOT/target/$TARGET/release/libdispersonality_ffi.so"

export CC_aarch64_linux_android="$TOOLCHAIN/bin/aarch64-linux-android21-clang"
export AR_aarch64_linux_android="$TOOLCHAIN/bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLCHAIN/bin/aarch64-linux-android21-clang"

cd "$ROOT"
cargo build -p ffi --lib --release --target "$TARGET" --features live-session

cargo run -q -p ffi --features bindgen --bin uniffi-bindgen -- generate \
    --library "$LIB" \
    --language kotlin \
    --out-dir "$ROOT/app/android/app/src/main/java" \
    --no-format

mkdir -p "$ROOT/app/android/app/src/main/jniLibs/arm64-v8a"
cp "$LIB" "$ROOT/app/android/app/src/main/jniLibs/arm64-v8a/"

cd "$ROOT/app/android"
./gradlew assembleDebug "$@"
echo "APK: app/android/app/build/outputs/apk/debug/app-debug.apk"
