# nucleus-web

ブラウザ版の入口（wasm32-unknown-unknown の cdylib）。`scripts/build-web.sh` で `dist/web` を作り、
`nucleus-server` がそれを出す。中身はデスクトップ版と同じ画面（workspace）で、ファイル・ターミナル・
言語サーバー・拡張機能はすべてサーバーの `host` にある（WebSocket `/ws` で remote の取り決めを送り合う）。

- `?webgl` を付けると WebGL で描く（WebGPU のないブラウザ・試験用）
- 日本語のフォントはサーバーの `/fonts/cjk.otf`（build-web.sh が Noto Sans JP を取ってくる）
