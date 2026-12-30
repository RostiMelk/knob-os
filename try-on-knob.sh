#!/bin/sh
# Tries knob-os on a real knob, next to the radio instead of over it. The radio
# keeps its place in the first of the flash's two app slots; this uses the
# second and tells the knob which to start.
#
#   ./try-on-knob.sh             build, flash and start knob-os
#   ./try-on-knob.sh undo        start the radio again
#   ./try-on-knob.sh measure     play every scenario on the knob and time it
#   ./try-on-knob.sh shot x.png  save what is on its screen
#   ./try-on-knob.sh log         show what the knob says
#
# The cable: which way up decides which of the board's two chips it reaches. If
# this says it's the wrong chip, turn the plug over.
set -eu
cd "$(dirname "$0")"
flash=target/tools/bin/espflash
[ -x "$flash" ] || cargo install --root target/tools espflash
kept=target/knob-backup
# From the radio firmware's partitions.csv.
choice=0xf000 choice_size=0x2000 slot=0x3a0000 slot_size=0x380000

esp() { "$flash" "$@" --chip esp32s3; }

case "${1:-flash}" in
flash)
  ./build-knob.sh
  [ "$(wc -c < target/knob.bin)" -le $((slot_size)) ] || { echo "It doesn't fit the slot."; exit 1; }
  mkdir -p "$kept"
  esp read-flash 0x8000 0xc00 "$kept/layout.now"
  "$flash" partition-table --to-csv "$kept/layout.now" -o "$kept/layout.csv" > /dev/null
  grep -qiE "ota_1, *$slot, *$slot_size" "$kept/layout.csv" || {
    echo "This knob's flash isn't laid out like the radio's, so nothing was written:"
    cat "$kept/layout.csv"
    exit 1
  }
  # What was there before, once: a second run mustn't save our own.
  if [ ! -f "$kept/choice.bin" ]; then
    esp read-flash $choice $choice_size "$kept/choice.part"
    esp read-flash $slot $slot_size "$kept/slot2.bin"
    mv "$kept/choice.part" "$kept/choice.bin"
  fi
  esp write-bin $slot target/knob.bin
  # "Start the second slot", as ESP-IDF writes it.
  { printf '\002\000\000\000\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\164\067\366\125'; head -c 8160 /dev/zero | LC_ALL=C tr '\0' '\377'; } > "$kept/second.bin"
  [ "$(wc -c < "$kept/second.bin")" -eq 8192 ] || { echo "second.bin came out wrong; the radio still starts."; exit 1; }
  esp write-bin $choice "$kept/second.bin"
  echo "knob-os is on. To go back to the radio: ./try-on-knob.sh undo"
  ;;
undo)
  [ -f "$kept/choice.bin" ] || { echo "Nothing to undo: no copy of what was there."; exit 1; }
  esp write-bin $choice "$kept/choice.bin"
  esp write-bin $slot "$kept/slot2.bin"
  rm "$kept/choice.bin"
  echo "The radio is back."
  ;;
measure)
  [ -f "$kept/choice.bin" ] || { echo "Put knob-os on it first: ./try-on-knob.sh"; exit 1; }
  ./build-knob.sh
  ./build-knob.sh measure
  esp write-bin $slot target/measure.bin
  python3 cable.py measure || echo "That didn't work; putting knob-os back."
  esp write-bin $slot target/knob.bin
  ;;
shot) exec python3 cable.py "$@" ;;
log) esp monitor ;;
*) sed -n '2,/^[^#]/{ /^#/p; }' "$0" ;;
esac
