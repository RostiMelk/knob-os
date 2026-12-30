# Sourced by what builds for the chip: finds Espressif's toolchain, and says how
# to compile. The simulator only tells the truth if its image is compiled the
# way the firmware is.
#
# To get the toolchain: cargo install espup && espup install
gcc=$(ls -d "$HOME"/.rustup/toolchains/esp/xtensa-esp-elf/*/xtensa-esp-elf/bin 2> /dev/null | tail -1)
[ -n "$gcc" ] || { echo "Espressif's toolchain is missing: cargo install espup && espup install" >&2; exit 1; }
target=xtensa-esp32s3-none-elf
export PATH="$gcc:$PATH"
export CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
