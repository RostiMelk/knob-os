#!/bin/sh
# Says which version the firmware in a folder is and what it brings, in the file
# that knobs look at now and then: `latest.txt`, next to `knob.bin`. `UPDATE_KEY`
# is the private half of the key in `crates/house/src/update.rs`, as a PEM.
#
# The notes are in a folder, each version's in a file like `0.3.0.md`.
#
#   UPDATE_KEY=$(cat key.pem) sh sign-update.sh site/firmware notes
set -eu
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
(umask 077 && printf '%s\n' "$UPDATE_KEY" > "$work/key")
# A line for each point, without what only means something to GitHub.
lines() {
  tr -d '\r' < "$1" | sed -E \
    -e '/^[[:space:]]*(#|<!--|$)/d' \
    -e 's/!?\[([^]]*)\]\([^)]*\)/\1/g' \
    -e 's/[*`]{2,}|`//g' \
    -e 's/^[[:space:]]*([-*+]|[0-9]+\.)[[:space:]]+//' \
    -e 's/ (by @[^ ]+ )?in https:[^ ]*$//' \
    -e '/^Full Changelog/d' \
    -e "s/^/$2/" | head -n 8
}
# Where the build has put it: see `crates/knob/src/main.rs`.
version=$(dd if="$1/knob.bin" bs=1 skip=48 count=32 2> /dev/null | tr -d '\0')
{
  echo "version=$version"
  echo "size=$(($(wc -c < "$1/knob.bin")))"
  echo "sha256=$(shasum -a 256 "$1/knob.bin" | cut -d ' ' -f 1)"
  [ ! -f "$2/$version.md" ] || lines "$2/$version.md" note=
  # For whoever skips some, the newest first.
  for past in $(ls "$2" | sed -n 's/\.md$//p' | sort -rV | awk -v new="$version" 'older; $0 == new { older = 1 }'); do
    lines "$2/$past.md" "past=$past "
  done
} > "$work/about"
openssl pkeyutl -sign -rawin -inkey "$work/key" -in "$work/about" -out "$work/signature"
{
  cat "$work/about"
  echo "signature=$(od -An -v -tx1 "$work/signature" | tr -d ' \n')"
} > "$1/latest.txt"
