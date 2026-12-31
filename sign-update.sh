#!/bin/sh
# Says which version the firmware in a folder is and what it brings, in the file
# that knobs look at now and then: `latest.txt`, next to `knob.bin`. `UPDATE_KEY`
# is the private half of the key in `crates/house/src/update.rs`, as a PEM.
#
#   UPDATE_KEY=$(cat key.pem) sh sign-update.sh site/firmware notes.md
set -eu
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
(umask 077 && printf '%s\n' "$UPDATE_KEY" > "$work/key")
{
  # Where the build has put it: see `crates/knob/src/main.rs`.
  echo "version=$(dd if="$1/knob.bin" bs=1 skip=48 count=32 2> /dev/null | tr -d '\0')"
  echo "size=$(($(wc -c < "$1/knob.bin")))"
  echo "sha256=$(shasum -a 256 "$1/knob.bin" | cut -d ' ' -f 1)"
  # A line for each point, without what only means something to GitHub. There's
  # room for eight on a knob.
  tr -d '\r' < "$2" | sed -E \
    -e '/^[[:space:]]*(#|<!--|$)/d' \
    -e 's/!?\[([^]]*)\]\([^)]*\)/\1/g' \
    -e 's/[*`]{2,}|`//g' \
    -e 's/^[[:space:]]*([-*+]|[0-9]+\.)[[:space:]]+//' \
    -e 's/ (by @[^ ]+ )?in https:[^ ]*$//' \
    -e '/^Full Changelog/d' \
    -e 's/^/note=/' | head -n 8
} > "$work/about"
openssl pkeyutl -sign -rawin -inkey "$work/key" -in "$work/about" -out "$work/signature"
{
  cat "$work/about"
  echo "signature=$(od -An -v -tx1 "$work/signature" | tr -d ' \n')"
} > "$1/latest.txt"
