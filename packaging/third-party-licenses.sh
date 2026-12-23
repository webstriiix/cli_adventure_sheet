#!/usr/bin/env bash
# Prints the license texts of the crates that end up in the program for the given
# targets. A text that several crates share is printed once.
set -euo pipefail
shopt -s nullglob nocaseglob

platforms=()
for target in "${@:-x86_64-unknown-linux-gnu}"; do
  platforms+=(--filter-platform "$target")
done

printf '==== tinhorn (parts of src/dice_scene and src/ui/dice_image.rs)\n\n'
cat "$(dirname "$0")/../src/dice_scene/LICENSE-tinhorn"
echo

declare -A printed
while IFS=$'\t' read -r name version license manifest; do
  printf '==== %s %s (%s)\n\n' "$name" "$version" "$license"
  for file in "${manifest%/*}"/{license,licence,copying,notice}*; do
    [ -f "$file" ] || continue
    sum=$(sha256sum "$file" | cut -d ' ' -f 1)
    if [ -n "${printed[$sum]:-}" ]; then
      printf 'Same text as %s\n\n' "${printed[$sum]}"
    else
      printed[$sum]="$name $version, ${file##*/}"
      printf -- '-- %s\n\n' "${file##*/}"
      cat "$file"
      echo
    fi
  done
done < <(cargo metadata --format-version 1 --locked "${platforms[@]}" |
  jq -r '.packages[] | select(.source) | [.name, .version, .license // "see below", .manifest_path] | @tsv')
