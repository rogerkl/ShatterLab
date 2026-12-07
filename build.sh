#!/usr/bin/env bash
# Builds the engines to WebAssembly and places them next to the web page.
set -euo pipefail
cd "$(dirname "$0")"

rustup target list --installed 2>/dev/null | grep -q wasm32-unknown-unknown \
  || rustup target add wasm32-unknown-unknown

cargo build --release --target wasm32-unknown-unknown -p shatter-wasm
cp target/wasm32-unknown-unknown/release/shatter_wasm.wasm web/shatter.wasm
echo "Built web/shatter.wasm ($(du -h web/shatter.wasm | cut -f1))"
echo "Serve it with:  python3 -m http.server 8080 -d web   then open http://localhost:8080"
