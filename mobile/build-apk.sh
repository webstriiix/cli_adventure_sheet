#!/usr/bin/env bash
# Builds an unsigned APK: build-apk.sh [target] [output]
#
# Needs dx 0.7.10, Java 17, the Android SDK with an NDK, and the Rust target.
set -euo pipefail

target=${1:-aarch64-linux-android}
output=$(realpath -m "${2:-adventure-sheet-$target-unsigned.apk}")
cd "$(dirname "$0")"

# dx also makes a debug APK here. Its Gradle project is what matters: with our
# icon and colors in it, it gives a release APK that no key has signed.
dx build --android --release --target "$target"
project=target/dx/adventure_sheet_mobile/release/android/app
cp -r android/res "$project/app/src/main/"
(cd "$project" && ./gradlew --no-daemon --quiet assembleRelease)
cp "$project/app/build/outputs/apk/release/app-release-unsigned.apk" "$output"
