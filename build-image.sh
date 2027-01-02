#!/bin/sh
# Builds the image for the ESP32-S3 the simulator runs: target/image.elf.
set -eu
cd "$(dirname "$0")"
. ./env.sh
cargo +esp rustc -q --release -p image --crate-type staticlib --target $target --target-dir target/xtensa \
  -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem
xtensa-esp32s3-elf-ld -T crates/image/link.x --gc-sections target/xtensa/$target/release/libimage.a -o target/image.elf
# For checking the simulator's decoder against.
xtensa-esp32s3-elf-objdump -d -j .text -j .iram target/image.elf > target/image.dis
xtensa-esp32s3-elf-size -A target/image.elf | grep -E '^\.(iram|text|rodata|data|bss)'
