# Nucleus

Rust と [gpui-kit](https://gpui-kit.com) で作る、Atom の雰囲気をもつネイティブのコードエディタです。
Core は小さく速く保ち、機能はすべて Extension で足します。

- 設計: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)
- デザイン（gpui-kit のトークンと Atom One の配色、画面一覧）: [`docs/design/HANDOFF.md`](docs/design/HANDOFF.md)

![Editor](docs/screenshots/p1-editor.png)

## 構成

| crate | 役割 |
|---|---|
| `crates/nucleus` | 起動 |
| `crates/theme` | Core Token（`tokens.yaml` から生成）、Nucleus One Dark / Light、拡張 Token、gpui-kit への適用 |
| `crates/i18n` | Fluent による多言語化（英語・日本語、言語パック） |
| `crates/project` | 開いているフォルダのツリー（遅延読み込み、`.gitignore`、ファイル監視） |
| `crates/editor` | エディタパネル（gpui-kit の code editor、読み書き、改行コードの保持） |
| `crates/terminal` | ターミナル（alacritty_terminal、テーマの ANSI 色） |
| `crates/settings` | 設定（既定 / ユーザー / フォルダの3層、コメント付き JSON） |
| `crates/lsp` | LSP クライアント（JSON-RPC、専用スレッドで読み書き） |
| `crates/extension_host` | Extension の読み込みと検証、起動後の段階的な反映、WASM の実行（wasmtime） |
| `crates/nucleus-ext` | Extension の検証・配布物の作成・公開リポジトリの一覧の作成（CLI） |
| `crates/extension_api` | Extension 作者向けの SDK と WIT（`nucleus:extension@1.0.0`） |
| `crates/workspace` | メインウィンドウ（TitleBar / DockArea / StatusBar）、パネル、コマンドパレット、ファイル検索、セッション |

## インストール

[Releases](https://github.com/sofia-gros/nucleus/releases) から、使っている OS の配布物を落とします。

| OS | 配布物 | 使い方 |
|---|---|---|
| Windows (x86_64) | `nucleus-windows-x86_64.zip` | 展開して `Nucleus/nucleus.exe` を起動 |
| macOS (Apple Silicon / Intel) | `nucleus-macos-universal.zip` | 展開した `Nucleus.app` を「アプリケーション」へ。署名していないので、初回は右クリック →「開く」 |
| Linux (x86_64) | `nucleus-linux-x86_64.tar.gz` | 展開して `nucleus/nucleus` を起動（`nucleus.desktop` をメニュー登録に使える） |

Microsoft Store 向けの MSIX の作り方と申請の手順は [docs/store/README.md](docs/store/README.md)、プライバシーポリシーは [docs/PRIVACY.md](docs/PRIVACY.md) にあります。

`SHA256SUMS.txt` で配布物を確かめられます。リリースは `v*` のタグを push すると CI（`.github/workflows/release.yml`）が作ります。

使い方の説明は [docs/GUIDE.md](docs/GUIDE.md) にまとめています。

## リモート版（ブラウザから使う）

サーバーのマシンで `nucleus-server` を動かすと、そのマシンのファイル・ターミナル・Git・言語サーバー・拡張機能を、
ブラウザの Nucleus から使えます（Android やタブレットからも）。

1. [Releases](https://github.com/sofia-gros/nucleus/releases) から `nucleus-server-<OS>` を取ってきて展開する
2. `./start.sh 0.0.0.0 8443`（Windows は `start.cmd 0.0.0.0 8443`）。パスワードは環境変数 `NUCLEUS_PASSWORD`
   （なければ起動のたびに作って表示する）
3. ブラウザで `https://<サーバーの IP>:8443/` を開いてログインする。最初の 1 回だけ、自分で作った証明書の警告が出る
   （起動時に表示される指紋と見比べる）。自分の証明書は `--tls-cert` / `--tls-key`、リバースプロキシの後ろなら `--no-tls`

ブラウザ版の画面のファイルは `scripts/build-web.sh` で作る（`dist/web`）。サーバーは `cargo run -p nucleus-server -- --web-dir dist/web`。

### 共同開発（デスクトップ版から公開する）

タイトルバーの人のボタン（またはコマンドパレットの「共同開発」）で、共同開発の画面を開きます。

- **あなた**: 名前（変えられる）と UUID（あなたの鍵から作られ、変わらない）。鍵はデータの置き場の `identity.json`
- **外部に公開**: 待ち受ける場所とポートを決めて「公開する」。相手はブラウザで表示された場所を開く
  （0.0.0.0 なら、このマシンの IP アドレスで）
- 入りたい人が来ると、名前と UUID が出ます。**閲覧のみ**（読むだけ）・**編集**（ファイルを書き換えられる）・
  **すべて**（ターミナルやコマンドも）から選んで許すか、断ります。「次からも許す」にした人は `collab.json` に残り、
  次からは確かめずに入れます
- 入った人が触れられるのは、あなたが開いているフォルダの中だけです。あなたの設定・セッション・最近の一覧は見えません
- つながっている人は一覧に出て、切ることもできます
- ファイルの木には、ほかの人がいま触っているファイル（カーソルのあるファイル）に、その人の色と頭文字の印が付きます
  （閉じているフォルダには中にいる人の印）。3 人まで少し重ねて出し、それより多い人は印を出しません。
  印にマウスを乗せると、全員の名前（フォルダではファイルも）が出ます
- **ほかの人のところへ入る**: 共同開発の画面の「ほかの人のところへ入る」に、相手の場所と証明書の指紋を入れて「入る」。
  相手が許すと、新しいウィンドウで開きます（`nucleus --join <場所> --fingerprint <指紋>` でも同じ）。ブラウザからも入れます
- **つなぐ場所について**: つなぐのは直接です（中継はありません）。同じ LAN の中なら、公開した人の IP アドレスとポートで
  入れます。インターネット越しに入ってもらうには、ルーターでそのポートを転送（ポート開放）してください
- **証明書の警告**: 自分で作った証明書なので、ブラウザは初めてのとき警告を出します。表示される指紋と、公開した人の画面の
  指紋が同じなら進んでください。ブラウザを閉じると、また聞かれることがあります。警告を出さないようにするには、
  `nucleus-server` で自分の証明書（`--tls-cert` / `--tls-key`）を使ってください
- **鍵のファイル**: 自分の ID の鍵は、データの置き場の `identity.json` です。Mac・Linux では自分だけが読めるように
  しています（Windows では `icacls` で、いまの利用者だけに読み書きを許します）
- **保存**: 誰かが保存すると、同じ中身を開いているほかの人のタブも「保存済み」になります
- 同じファイルを同時に編集できます。ほかの人のカーソルは、その人の色と名前で出ます（公開を始めたときに開いていた
  ファイルは、保存していない変更も含めて共有されます）。元に戻す（Ctrl+Z）は自分の編集だけを戻します

## ビルドと実行

Linux では次のライブラリが必要です（Ubuntu / Debian）:

```bash
sudo apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev libx11-xcb-dev libfontconfig1-dev libfreetype-dev
```

```bash
cargo run -p nucleus
```

フォルダやファイルを引数で渡すと、それを開いた状態で起動します。

```bash
cargo run -p nucleus -- path/to/project
```

| キー | 操作 |
|---|---|
| `Ctrl+Shift+P` / `F1` | コマンドパレット |
| `Ctrl+P` | ファイルへ移動 |
| `Ctrl+Shift+F` | プロジェクト全体を検索・置換 |
| `Ctrl+Shift+X` | 拡張機能（インストール済み・探す） |
| `Ctrl+O` | フォルダを開く |
| `Ctrl+S` | 保存 |
| `Ctrl+W` | タブを閉じる |
| `Ctrl+F` / `Ctrl+H` | ファイル内を検索 / 置換（`F3` / `Shift+F3` で次 / 前） |
| `Ctrl+,` | 設定ファイルを開く |
| `Ctrl+`` ` `` / `Ctrl+Shift+`` ` `` | ターミナルの表示切り替え / 新しいターミナル |
| `Ctrl+Shift+T` | 閉じたタブを開き直す |
| `Ctrl+Shift+V`（ターミナル内） | 貼り付け |
| `F12` | 定義へ移動 |
| `Ctrl+Alt+S` | 行を並べ替える（組み込み Extension「Word Tools」） |
| `Ctrl+Alt+B` → Git | 変更の一覧・ステージ・コミット（組み込み Extension「Git」、コミットは `Ctrl+Enter`） |
| `Ctrl+B` / `Ctrl+J` / `Ctrl+Alt+B` | 左 / 下 / 右のドックを開閉 |
| `Ctrl+Q` | 終了 |

表示言語は OS の設定に従います。設定ファイル（`~/.config/nucleus/settings.json`）の `"language"` か、環境変数 `NUCLEUS_LANG=ja` で切り替えられます。前回開いていたフォルダとファイルは、次回の起動時に復元されます。

設定の例（保存すると即座に反映されます）:

```jsonc
{
  "theme": "Nucleus One Light",
  "language": "ja",
  "editor": { "font_size": 14, "tab_size": 2, "soft_wrap": true },
  "keymap": [{ "key": "ctrl-shift-e", "command": "workspace::ToggleLeftDock" }]
}
```

```bash
cargo test --workspace
```

```bash
cargo clippy --workspace --all-targets
```

色はテーマの Token からしか取れません。`theme` クレート以外で `gpui::rgb()` などを使うと clippy がエラーにします。

## ライセンス

MIT または Apache-2.0。同梱フォントのライセンスは `assets/fonts/` を参照してください。

## Extension を作る

Extension は `extension.yaml`（名前・権限・提供するもの）と、必要なら WASM 1つでできています。WASM を持つ Extension は Rust で書けます（例: コマンドだけの `extensions-src/word-tools`、ドックに画面を出す `extensions-src/git`）。

```bash
rustup target add wasm32-wasip2
```

```bash
./extensions-src/word-tools/build.sh
```

できたフォルダを `~/.local/share/nucleus/extensions/<名前>/` に置くと、次の起動で読み込まれます。権限と API の詳細は `docs/ARCHITECTURE.md` を参照してください。

## Extension を公開する

公開リポジトリは [sofia-gros/nucleus-extensions](https://github.com/sofia-gros/nucleus-extensions) です。`nucleus-ext pack <フォルダ>` で配布物を作り、`extensions/<id>.yaml` を足す PR を出します（手順はそのリポジトリの README）。マージされると、Nucleus の拡張機能の画面（`Ctrl+Shift+X` → 探す）に出ます。
