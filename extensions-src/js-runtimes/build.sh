#!/usr/bin/env bash
# WASM（Component）にビルドして、package/ に置く（組み込みではなく、公開リポジトリから入れる）。
set -euo pipefail
cd "$(dirname "$0")"
cargo build --target wasm32-wasip2 --release
cp target/wasm32-wasip2/release/nucleus_js_runtimes.wasm package/js_runtimes.wasm
echo "built $(du -h package/js_runtimes.wasm | cut -f1)"
