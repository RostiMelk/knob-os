#!/bin/sh
# Builds what runs on a real knob: target/knob.bin. Needs Espressif's Rust
# toolchain, like build-image.sh.
set -eu
cd "$(dirname "$0")/crates/knob"
gcc=$(ls -d "$HOME"/.rustup/toolchains/esp/xtensa-esp-elf/*/xtensa-esp-elf/bin | tail -1)
PATH="$gcc:$PATH" cargo +esp build -q --release
# What's left on the chip is the network's stack. Decoding a cover takes 31 KB,
# and with less it crashes on the first one.
stack=$("$gcc"/xtensa-esp32s3-elf-size -A ../../target/knob/xtensa-esp32s3-none-elf/release/knob | awk '$1 == ".stack" { print $2 }')
if [ "$stack" -lt 37000 ]; then
  echo "Only $stack bytes of stack left, and it needs 37000: something on the chip has grown." >&2
  exit 1
fi
../../target/tools/bin/espflash save-image --chip esp32s3 --flash-size 16mb \
  ../../target/knob/xtensa-esp32s3-none-elf/release/knob ../../target/knob.bin
