#!/usr/bin/env sh
# Builds the browser version into web/pkg.
set -e
cd "$(dirname "$0")/.."
cargo build --release --target wasm32-unknown-unknown -p pvu-web
wasm-bindgen --target web --no-typescript --out-dir web/pkg target/wasm32-unknown-unknown/release/pvu_web.wasm
ls -l web/pkg/*.wasm
