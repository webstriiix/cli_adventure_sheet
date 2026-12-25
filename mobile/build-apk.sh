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
project=target/dx/adventure_sheet_mobile/release/android/app
# The manifest names a file in xml/, which that debug APK needs too.
mkdir -p "$project/app/src/main/res"
cp -r android/res/xml "$project/app/src/main/res/"
dx build --android --release --target "$target"
cp -r android/res "$project/app/src/main/"
# dx numbers every version 1. The number of the workflow run tells APKs apart.
sed -i "s/versionCode = 1$/versionCode = ${GITHUB_RUN_NUMBER:-1}/" "$project/app/build.gradle.kts"
grep -q "versionCode = ${GITHUB_RUN_NUMBER:-1}$" "$project/app/build.gradle.kts"
(cd "$project" && ./gradlew --no-daemon --quiet assembleRelease)
cp "$project/app/build/outputs/apk/release/app-release-unsigned.apk" "$output"
