#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

target_dir="${CARGO_TARGET_DIR:-target}"

cargo build --release --target wasm32-unknown-unknown -p i82-client
wasm-bindgen --target web --out-dir web/pkg --no-typescript \
  "$target_dir/wasm32-unknown-unknown/release/i82_client.wasm"

echo "web build written to web/pkg (i82_client.js + i82_client_bg.wasm)"
