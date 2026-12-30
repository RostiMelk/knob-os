#!/bin/sh
# Builds what runs on a real knob: target/knob.bin. With `measure`, builds what
# only times frames there: target/measure.bin.
set -eu
cd "$(dirname "$0")/crates/knob"
. ../../env.sh
flash=../../target/tools/bin/espflash
[ -x "$flash" ] || cargo install --root ../../target/tools espflash
what=${1:-knob}
cargo +esp build -q --release --bin "$what" $([ "$what" = knob ] || echo "--features $what")
built=../../target/knob/$target/release/$what
# What's left on the chip is the network's stack. The last 4 KB of it guard the
# rest, and the network has been seen to use 13.
stack=$(xtensa-esp32s3-elf-size -A $built | awk '$1 == ".stack" { print $2 }')
if [ "$stack" -lt 24000 ]; then
  echo "Only $stack bytes of stack left, and it needs 24000: something on the chip has grown." >&2
  exit 1
fi
image=../../target/$what.bin
"$flash" save-image --chip esp32s3 --flash-size 16mb $built "$image"
# One of the two places for it in `bootloader/partitions.csv`.
if [ "$(wc -c < "$image")" -gt $((0x380000)) ]; then
  echo "$image doesn't fit on the knob." >&2
  exit 1
fi
