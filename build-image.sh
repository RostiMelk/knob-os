#!/bin/sh
# Builds the image for the ESP32-S3 the simulator runs: target/image.elf.
# Needs Espressif's Rust toolchain: cargo install espup && espup install
set -eu
cd "$(dirname "$0")"
target=xtensa-esp32s3-none-elf
gcc=$(ls -d "$HOME"/.rustup/toolchains/esp/xtensa-esp-elf/*/xtensa-esp-elf/bin | tail -1)
cargo +esp rustc -q --release -p image --crate-type staticlib --target $target --target-dir target/xtensa \
  -Zbuild-std=core -Zbuild-std-features=compiler-builtins-mem
"$gcc/xtensa-esp32s3-elf-ld" -T crates/image/link.x --gc-sections \
  target/xtensa/$target/release/libimage.a -o target/image.elf
"$gcc/xtensa-esp32s3-elf-size" -A target/image.elf | grep -E '^\.(iram|text|rodata|data|bss)'
