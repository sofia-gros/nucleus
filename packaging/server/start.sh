#!/bin/sh
# Nucleus のサーバーを始める（Linux / macOS）。
#   ./start.sh [IP アドレス] [ポート]        例: ./start.sh 0.0.0.0 8443
# パスワードは環境変数 NUCLEUS_PASSWORD で渡す（なければ起動のたびに作って表示する）。
#   NUCLEUS_PASSWORD='好きなパスワード' ./start.sh 0.0.0.0 8443
cd "$(dirname "$0")" || exit 1
exec ./nucleus-server --host "${1:-0.0.0.0}" --port "${2:-8443}"
