#!/usr/bin/env bash
# WASM（Component）にビルドして、package/ に置く（組み込みではなく、公開リポジトリから入れる）。
set -euo pipefail
cd "$(dirname "$0")"
cargo build --target wasm32-wasip2 --release
cp target/wasm32-wasip2/release/nucleus_mod_tools.wasm package/mod_tools.wasm
echo "built $(du -h package/mod_tools.wasm | cut -f1)"
