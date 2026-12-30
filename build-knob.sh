#!/bin/sh
# Builds what runs on a real knob: target/knob.bin. Needs Espressif's Rust
# toolchain, like build-image.sh.
set -eu
cd "$(dirname "$0")/crates/knob"
gcc=$(ls -d "$HOME"/.rustup/toolchains/esp/xtensa-esp-elf/*/xtensa-esp-elf/bin | tail -1)
PATH="$gcc:$PATH" cargo +esp build -q --release
../../target/tools/bin/espflash save-image --chip esp32s3 --flash-size 16mb \
  ../../target/knob/xtensa-esp32s3-none-elf/release/knob ../../target/knob.bin
