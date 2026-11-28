#!/usr/bin/env bash
# ブラウザ版の画面のファイル（nucleus-server の web/ フォルダ）を作る。
#
#   scripts/build-web.sh [出力先]       （既定: dist/web）
#
# 要るもの: rustup の wasm32-unknown-unknown、wasm-bindgen-cli（Cargo.lock の wasm-bindgen と同じ版）、
# （あれば）wasm-opt。gpui の web は nightly の機能を使うので RUSTC_BOOTSTRAP=1 でビルドする。
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:-dist/web}"
rm -rf "$out"
mkdir -p "$out/pkg" "$out/assets/icons" "$out/fonts"

RUSTC_BOOTSTRAP=1 cargo build -p nucleus-web --target wasm32-unknown-unknown --release
wasm-bindgen --target web --no-typescript --out-dir "$out/pkg" \
  target/wasm32-unknown-unknown/release/nucleus_web.wasm
if command -v wasm-opt >/dev/null; then
  wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
    -o "$out/pkg/nucleus_web_bg.wasm" "$out/pkg/nucleus_web_bg.wasm" || echo "wasm-opt failed; keeping the unoptimized file"
fi

# gpui-kit のアイコン（画面が /assets/icons/… から取ってくる）。
assets=$(cargo metadata --format-version 1 | python3 -c 'import json,sys; m=json.load(sys.stdin); print(next(p["manifest_path"] for p in m["packages"] if p["name"]=="gpui-kit-assets").rsplit("/",1)[0])')
cp "$assets"/assets/icons/*.svg "$out/assets/icons/"

cp packaging/web/index.html "$out/index.html"
# 日本語のフォント（Noto Sans JP、SIL Open Font License）。npm から取ってきて、target/ に置いておく。
font_cache=target/web-fonts
if [ ! -f "$font_cache/NotoSansJP-Regular.ttf" ]; then
  mkdir -p "$font_cache"
  (cd "$font_cache" && npm pack --silent @expo-google-fonts/noto-sans-jp@0.4.4 >/dev/null \
    && tar xzf expo-google-fonts-noto-sans-jp-0.4.4.tgz package/400Regular/NotoSansJP_400Regular.ttf package/LICENSE_FONT \
    && mv package/400Regular/NotoSansJP_400Regular.ttf NotoSansJP-Regular.ttf \
    && mv package/LICENSE_FONT LICENSE-NotoSansJP.txt && rm -rf package ./*.tgz) \
    || echo "could not fetch the Japanese font; Japanese text will not show in the browser"
fi
if [ -f "$font_cache/NotoSansJP-Regular.ttf" ]; then
  cp "$font_cache/NotoSansJP-Regular.ttf" "$out/fonts/cjk.otf"
  cp "$font_cache/LICENSE-NotoSansJP.txt" "$out/fonts/"
fi
echo "built $out ($(du -sh "$out" | cut -f1))"
