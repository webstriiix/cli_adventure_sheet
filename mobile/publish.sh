#!/usr/bin/env bash
# Puts themes and a signed APK where the app looks for them: publish.sh [signed.apk]
#
# They are the files of the release `android` on GitHub. Needs gh, jq, and python3.
# Without an APK it only publishes the themes.
set -euo pipefail

apk=${1:+$(realpath "$1")}
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

if ! gh release view android > /dev/null 2>&1; then
  # Not the latest release of the project: that is the one of the terminal app.
  gh release create android --latest=false --title "Adventure Sheet for Android" \
    --target "$(git rev-parse HEAD)" \
    --notes "The newest APK, and the themes that the app downloads."
fi

# The files first, and then the lists that name them.
python3 themes/pack.py "$out"
gh release upload android --clobber "$out"/theme-*.json
gh release upload android --clobber "$out"/themes-*.json

if [ -n "$apk" ]; then
  version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
  name="adventure-sheet-$version.apk"
  cp "$apk" "$out/$name"
  jq -n --arg version "$version" --arg file "$name" \
    --argjson size "$(stat -c %s "$apk")" \
    --arg sha256 "$(sha256sum "$apk" | cut -d ' ' -f 1)" \
    '{$version, $file, $size, $sha256}' > "$out/app.json"
  gh release upload android --clobber "$out/$name"
  gh release upload android --clobber "$out/app.json"
fi
