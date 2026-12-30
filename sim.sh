#!/bin/sh
# Rebuilds the ESP32-S3 image and the simulator, then runs it: ./sim.sh perf
set -eu
cd "$(dirname "$0")"
./build-image.sh > target/image.txt 2>&1 || { cat target/image.txt; exit 1; }
cargo build -q --release -p sim
exec ./target/release/sim "$@"
