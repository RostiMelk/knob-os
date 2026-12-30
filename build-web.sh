#!/bin/sh
# Builds the browser page, all in one file: target/web/index.html
set -eu
cd "$(dirname "$0")"
CARGO_PROFILE_RELEASE_DEBUG=false CARGO_PROFILE_RELEASE_STRIP=true \
RUSTFLAGS="-C target-feature=+simd128 -C link-arg=-zstack-size=1048576" \
  cargo build -q --release -p image --target wasm32-unknown-unknown --target-dir target/web-build
cp target/web-build/wasm32-unknown-unknown/release/image.wasm web/src/knob.wasm
cd web
[ -d node_modules ] || npm ci
npm run -s build
