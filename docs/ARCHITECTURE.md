# Nucleus アーキテクチャ

> Core は小さく速く。機能はすべて Extension で足す。色と文言は必ず差し替えられる。

デザインの正: [`docs/design/HANDOFF.md`](design/HANDOFF.md)（gpui-kit のトークンと寸法、Atom One の配色、画面一覧）

---

## 1. 原則

1. **UI スレッドを止めない。** UI スレッドでは描画と入力処理だけを行う。I/O、WASM、LSP、git などは必ずバックグラウンドで実行し、結果はメッセージとして受け取る。
2. **テキストの正本は1か所。** バッファの Rope は1つだけ持ち、コピーで同期しない。保存などにはスナップショット（O(1)）を使う。
3. **色は Token からしか取らない。** Core も Extension も、色はテーマの Token 経由でだけ指定する。
4. **文言は i18n キーからしか取らない。** UI に表示する文字列は、Core も Extension もすべて翻訳できる。
5. **公式機能も Extension の API で作る。** 速さが必要な部分（エディタ、ファイルツリー、ターミナル、検索）だけを Core に置く。
6. **型で守る。** Token、権限、API の版は型とスキーマで検証し、ずれはコンパイル時か読み込み時に検出する。

---

## 2. 全体構成

```
┌──────────────────────── UI スレッド（gpui-kit） ──────────────────────────┐
│ Workspace: TitleBar / DockArea(左・右・下・中央) / StatusBar / Overlay     │
│   ├─ Core のビュー : Editor, ProjectTree, Terminal, Search, Settings       │
│   └─ Extension のビュー : UI ツリー → ui_bridge が gpui-kit 部品で描画       │
│ Theme(解決済みの色の表)  ・  I18n(解決済みの文言の表)                        │
└────────────▲ パッチ / イベント（非同期メッセージだけ） ▼──────────────────────┘
┌──────────── Extension Host（スレッドプール。Extension ごとに Store を持つ） ──────────┐
│ wasmtime Component Model ・ WIT: nucleus:core@1 / nucleus:ui@N                │
│ 権限チェック ・ epoch 割り込み（時間切れ） ・ trap の隔離                           │
└────────────▲ 起動・監視 ▼───────────────────────────────────────────────────┘
       外部プロセス: 言語サーバー / git / シェル（Core が管理）
```

### Cargo workspace（予定）
| crate | 役割 |
|---|---|
| `nucleus` (bin) | 起動、ウィンドウ、アクションの登録 |
| `theme` | Core Token の定義（スキーマから生成）、拡張 Token、テーマの解決とキャッシュ |
| `i18n` | Fluent による文言の解決、言語の切り替え、フォールバック |
| `workspace` | レイアウト（Dock）、タブ、パネル、StatusBar、TitleBar、コマンドパレット、拡張用スロット |
| `editor` | gpui-kit の code editor を包むもの（Document、保存、検索バー、装飾） |
| `project` | Worktree（`ignore` によるバックグラウンド走査と `notify` による差分更新）、ファイル検索、全文検索 |
| `terminal` | `alacritty_terminal`（VT の解釈と PTY）、グリッドの描画 |
| `lsp` | LSP クライアント（言語ごとにサーバー1つ、非同期） |
| `settings` | 階層化した設定（既定 / ユーザー / ワークスペース）、ホットリロード |
| `extension_host` | マニフェスト、権限、起動の流れ、wasmtime |
| `extension_api` | WIT 定義 + Rust SDK |
| `ui_bridge` | Extension の UI ツリーを gpui-kit の部品に変換して描画（差分の適用） |

依存の向き: `nucleus → workspace → (editor, project, terminal, lsp, extension_host, ui_bridge) → (settings, theme, i18n)`。`theme` と `i18n` は他の crate に依存しない。

---

## 3. Theme と Token

### 3.1 2層の Token
| 層 | 定義する場所 | 名前 | 型 |
|---|---|---|---|
| Core Token | Nucleus 本体の `theme/tokens.yaml`（すべてのテーマが必須で持つ） | 接頭辞なし（例: `tab.active.background`） | Rust の `enum Token`（生成）。存在しない名前はコンパイル時にエラー |
| 拡張 Token | Extension の `extension.yaml`（`theme.tokens` 権限） | `<publisher>.<ext>.<key>`（例: `anthropic.claude.brand`） | 読み込み時に整数 ID に変換（`ExtTokenId`） |

- Core Token のキー名は gpui-kit の `ThemeColor` / highlight のキーと同じにする（HANDOFF.md の表）。
- `tokens.yaml` から、次の3つを生成する。
  1. Rust の `enum Token`
  2. WIT の `enum core-token`
  3. テーマ JSON の検証用スキーマ

### 3.2 値として書けるもの
- `#rrggbb` / `#rrggbbaa`
- `$token`（参照）
- `$token/NN%`（参照に透明度を付けたもの）

拡張 Token は dark / light それぞれの既定値を持つ。参照が循環している場合や、存在しない Token を参照している場合は、読み込み時にエラーにする。

### 3.3 色の決まり方
1. 有効なテーマが上書きした値
2. 拡張 Token の既定値（テーマのモード dark / light で選ぶ）
3. 参照をまとめて解決し、`Vec<Hsla>` に詰める

色の取得は、配列を1回引くだけで済む。

### 3.4 強制
- **Core 側:** `theme` crate 以外での `rgb()` / `rgba()` / `hsla()` / `Hsla { .. }` の直書きを、clippy の `disallowed_methods` / `disallowed_types` で禁止する。
- **Extension 側:** UI ツリーの色の指定は `TokenRef = core(Token) | ext(id)` だけを受け付ける。使えるのは、自分が宣言した拡張 Token か、依存として宣言した Extension の Token だけ。それ以外は Host が拒否する。
- **コントラストの確認:** テーマの読み込み時に、前景と背景のコントラスト比を確認して警告を出す。

### 3.5 テーマファイル
```json
{ "name": "Nucleus One Dark", "mode": "dark",
  "fonts": { "ui": "Inter", "mono": "JetBrains Mono", "mono_size": 13 },
  "colors": { "background": "#282c34", "tab.active.background": "#282c34" },
  "tokens": { "anthropic.claude.brand": "#e08a6a" } }
```
テーマで変えられるのは色とフォントだけ。寸法は gpui-kit の値で固定する（HANDOFF.md）。

---

## 4. Extension モデル

配布の単位は **Extension の1種類だけ**。何ができるかは `extension.yaml` の `permissions` で宣言する。

### 4.1 マニフェスト
```yaml
id: anthropic.claude
name: "%name%"                 # i18n キー（後述）。直接文字列も可
version: 1.2.0
publisher: anthropic
repository: https://github.com/<作者>/<リポジトリ>   # ソースの場所。詳細の画面に「GitHub で見る」として出る
api: { core: 1, ui: 3 }        # ui 権限を使う場合だけ ui の版が必要
depends: [nucleus.git]         # 他の Extension の Token やコマンドを使う場合

permissions:
  ui: [panel.right, tab, statusbar]
  editor: [read, edit]
  workspace: [fs.read]
  network: [api.anthropic.com]
  theme: [tokens]
  locale: [messages]

tokens:
  anthropic.claude.brand: { dark: "#d97757", light: "#c96442", kind: brand }
  anthropic.claude.message.background: { dark: "$muted.background", light: "$muted.background" }

contributes:
  commands:
    - { id: claude.ask, title: "%cmd.ask%", key: "ctrl+alt+c" }

l10n: l10n/                    # <lang>.ftl を置くディレクトリ
main: claude.wasm              # コードを持たない Extension（テーマ、文法、言語パックなど）では省略
```

### 4.2 権限
| 権限 | 内容 | 強い権限 |
|---|---|---|
| `theme.colors` / `theme.tokens` / `theme.icons` / `theme.syntax` | 色のセット / 独自 Token / アイコンセット / 色分けの色だけのテーマ（syntax テーマ） | |
| `locale.messages` / `locale.pack` | 自分の文言の翻訳 / 言語パック（他の Extension や Core の翻訳） | |
| `language.grammars` / `language.servers` / `language.formatters` / `language.snippets` | ファイルと言語の対応・文法 / 言語サーバーの起動 / フォーマッタ / スニペット | `servers` |
| `editor.read` / `editor.edit` / `editor.decorate` | バッファの読み取り / 編集 / 診断・ヒント・ガター | `edit` |
| `workspace.fs.read` / `workspace.fs.write` | ワークスペース内のファイル | `write` |
| `debug.adapters` | デバッグアダプターの起動の宣言（`contributes.debuggers`。起動するコマンドは `process` にも書く） | ✓ |
| `editor.preview` | プレビューの宣言（`contributes.previews`。言語と描き方 `markdown` / `html`） | |
| `editor.outline` | 言語サーバーなしのアウトラインの宣言（`contributes.outlines`。1 行ずつの正規表現） | |
| `test.runners` | テストの探し方・動かし方・結果の読み方の宣言（`contributes.test_runners`。動かすコマンドは `process` にも書く） | |
| `task.providers` | タスクの宣言（`contributes.tasks`。動かすコマンドは `process` にも書く） | |
| `task.matchers` | 出力から問題を読む決まりの宣言（`contributes.problem_matchers`） | |
| `ai.agents` | AI（ACP のエージェント）の起動の宣言（`contributes.agent_servers`。起動するコマンドは `process` にも書く） | ✓ |
| `process: [cmd…]` | 外部コマンドの実行（コマンド名を列挙） | ✓ |
| `network: [host…]` | 外部への通信（ホストを列挙） | ✓ |
| `ui.panel.{left,right,bottom}` / `ui.tab` / `ui.overlay` / `ui.statusbar` / `ui.titlebar` / `ui.menu` | UI の追加 | |
| `ui.replace.<view-id>` | 組み込みビューの置き換え | ✓ |

- マーケットとインストール画面では、権限を人が読める文で表示する。強い権限は目立たせる。
- 更新で権限が増えた場合は、再度ユーザーに確認する。
- すべての API 呼び出しで、Host が権限を確認する。

### 4.3 API の版（2系統）
WIT の world は次の2つ。
- `world extension { import nucleus:core/*@1; export lifecycle; }`
- `world extension-ui { include extension; import nucleus:ui/*@N; }`

| API | 方針 |
|---|---|
| `core@1` | 長く維持する。追加だけ行い、壊す変更はメジャー版でだけ |
| `ui@N` | Editor の UI 更新に合わせて上げる。Host は N と N-1 をサポートする |

- `ui` 権限を使わない Extension は、Editor が更新されても動き続ける。
- `ui` の版がサポート外になった場合は、`nucleus:ui` に「何もしない」代わりの実装をつないで読み込む。UI 部分だけが止まり、コマンドや言語機能はそのまま動く。ユーザーには通知する。
- **Nucleus 1.0 から**: いまの拡張機能 API（WIT 1.4.0、`editor-lines` まで）を 1.x の基準とする。1.x のあいだは
  関数・型・enum の値を足すだけにし、消す・名前を変える・引数を変える変更はしない。1.x 向けに作った拡張機能は、
  1.x のどの版でも動く。壊す変更が要るときは 2.0 にし、Host は 1.x もしばらく読み込めるようにする。
- `nucleus:ui` は gpui-kit の型を見せない。Nucleus 独自の部品の語彙だけで構成するので、gpui-kit の更新は `ui_bridge` が吸収する。

### 4.4 UI ツリー（`nucleus:ui`）
- Extension は `render(view-id, state) -> element` を実装する。
- 要素の語彙: `stack(h/v)`、`text`、`icon`、`button`、`input`、`textarea`、`list`、`tree`、`tabs`、`badge`、`kbd`、`markdown`、`code`、`skeleton`、`scroll`、`canvas`
  - 各要素は gpui-kit の部品と1対1に対応する。
  - 寸法は Size（xs / sm / md / lg）と、gap・padding の段階値だけ。px の自由指定はさせない。
  - 色は `TokenRef` だけ。文言は i18n キーか、その Extension が生成した値。
- 状態が変わったときだけ、Host スレッドで `render` を実行する。前回のツリーとの差分パッチだけを UI スレッドに送る。
- 入力イベントは `(view-id, element-id, event)` の形で、非同期に Extension へ返す。
- `canvas` は描画命令の一覧を受け取る（グラフなどの自由な描画用）。色はここでも `TokenRef` だけ。

### 4.5 実行時の安全
- Extension ごとに wasmtime の `Store` を1つ持つ。wasmtime の Engine は共有する。
- 時間切れ（epoch 割り込み）とメモリ上限を設ける。
- trap した Extension だけを無効にし、通知する。

---

## 5. 起動の流れ

すべての Extension を起動直後から非同期で立ち上げ、**権限ごとに段階的に反映する**。

```
0ms    ウィンドウを表示（前回のテーマ・文言・レイアウトのキャッシュで最初のフレームを描く）
       ↓ ここから先はすべて非同期。UI は操作可能なまま
段階1  データ系の権限（WASM 不要）: theme.* / locale.* / theme.icons / keybindings / language の文法
段階2  UI の登録: ui.*（スロットに枠を差し込み、中身は Skeleton で表示）
段階3  機能の起動: main の WASM → editor.* / language の言語サーバー / commands
段階4  外部との接続: network / process を使う初期化
```

1. **最初のフレームは拡張を待たない。** 終了時に、解決済みの色の表・文言の表・レイアウトをキャッシュに保存しておく。起動時はそれで描くので、色がちらつかない。拡張が更新されていた場合は、段階1が終わった時点で差分を当てる。
2. **終わったものから反映する。** 全員の完了は待たない。
3. **同時に起動する数に上限を設ける**（CPU コア数程度）。起動にかかった時間は Extension ごとに記録し、設定画面で確認できるようにする。
4. **ユーザーの操作で優先順位を上げる。** ファイルを開いた、パネルを開いた、コマンドを実行した、といったときは、その Extension を待ち行列の先頭に移す。
5. **失敗は隔離する。** 起動に失敗・時間切れになった Extension だけを無効にし、通知する。他の起動は止めない。

メモリ対策として、しばらく使われていない Extension を一時停止する仕組みを後から足せるようにしておく（最初は入れない）。

---

## 6. i18n（多言語化）

### 6.1 方式
- **メッセージ形式:** [Fluent](https://projectfluent.org/)（`fluent-bundle`）。複数形、性、変数、日付と数値の書式を、言語ごとに正しく扱える。
- **キーの規則:**
  - Core: `core.<領域>.<名前>`（例: `core.menu.file`、`core.status.line-col`）
  - Extension: `<extension-id>.<名前>`
  - Fluent の識別子には `.` を使えないため、`.ftl` ファイルの中では `.` を `-` に置き換えて書く（`core.menu.file` → `core-menu-file`）。コードからは `.` 区切りのまま引く。
- **マニフェストでの参照:** `"%key%"` と書くと i18n キーとして扱う（`name`、コマンドの `title` など）。
- **UI ツリーの文言:** `text(key, args)` で i18n キーを渡す。ユーザーのデータ（ファイル名やコードなど）は翻訳しない生の文字列として渡し、種類を区別する。

### 6.2 文言の出どころ（Extension で言語を追加できる）
| 権限 | できること | 例 |
|---|---|---|
| `locale.messages` | 自分の文言を複数の言語で持つ（`l10n/en.ftl`、`l10n/ja.ftl`…） | Claude 拡張の英語・日本語 |
| `locale.pack` | 新しい言語を追加し、Core と他の Extension の文言を翻訳する | 「日本語」言語パック、「Español」言語パック |

言語パックの `extension.yaml` の例:
```yaml
id: nucleus.locale-ja
permissions:
  locale: [pack]
locale:
  language: ja               # BCP 47 の言語タグ
  label: 日本語
  translates: [core, anthropic.claude, nucleus.git]   # 翻訳対象
l10n: l10n/                  # l10n/core.ftl, l10n/anthropic.claude.ftl …
```

### 6.3 解決の順番
1. ユーザーが選んだ言語（例: `ja-JP` → `ja`）の、言語パックによる訳
2. 同じ言語の、Extension 自身が持つ訳（`locale.messages`）
3. 英語（`en`、必須）

どこにもないキーは、キー名をそのまま表示し、開発時の警告に出す。

### 6.4 実装の要点
- 解決済みの文言の表は、Theme と同じく起動時のキャッシュから読む。言語を切り替えたときは表を入れ替え、全画面を再描画する。
- フォント: UI 用フォントに CJK などの字形がない場合に備えて、言語ごとの代替フォントのリストを Theme のフォント設定に持たせる（例: `ja → Noto Sans JP`）。
- 右から左に書く言語（RTL）は、最初は対象外。将来に備えて、レイアウト方向の情報だけは持っておく。
- 翻訳の進み具合（キーがどれだけ埋まっているか）を、言語パックごとに設定画面で表示する。

---

## 7. Core のサブシステム（要点）
- **Editor:** gpui-kit の code editor（tree-sitter の差分ハイライト、補完・ホバーの土台）を使う。Nucleus 側は Document（パス、保存済みの版、改行コード、エンコーディング）だけを持つ。保存は Rope のスナップショットをバックグラウンドで書き出す。
- **Project:** フォルダは展開されたときに直下だけをバックグラウンドで読む（`ignore` で `.gitignore` を反映）。監視も読み込み済みのフォルダだけを再帰なしで行い（`notify`）、変更があったフォルダだけを読み直す。ツリーは `uniform_list` で、画面に見えている行だけを描く。描画中にファイルの状態を問い合わせる（`stat`）ことはしない。
- **Search:** `grep-searcher` + `ignore` で、結果を少しずつ UI に流す。
- **Terminal:** `alacritty_terminal` の VT 解釈と PTY（Windows は ConPTY）を使う。PTY の読み書きは alacritty の EventLoop が専用スレッドで行い、UI には更新の通知だけが届く（届いた分をまとめて1回描く）。描画は見えている行だけを、同じ見た目の文字をまとめて行う。全角文字は2マス幅に固定する。色は ANSI 16色と既定色をテーマの Token（`terminal.*`）から取り、256色の残りとプログラムが指定した 24bit 色は `theme` クレートの関数で変換する。
- **LSP:** Core のクライアントとして実装する。どのサーバーをどう起動するかは、Extension（`language` 権限）が返す。
- **プレビューとアウトライン:** プレビューのタブ（Ctrl+Shift+V、編集すると描き直す、リンクの先も開く）とアウトラインのパネルは Core（`crates/workspace/src/preview.rs`・`outline.rs`）。どの言語をどう描くかは拡張機能の `contributes.previews: [{ languages, format }]`（`editor: [preview]`、Core が描ける `format` は `markdown` と `html`）。アウトラインは言語サーバーの documentSymbol が基本で、拡張機能が `contributes.outlines: [{ languages, patterns, fences }]`（`editor: [outline]`）を宣言した言語はそれを使う。`patterns` は 1 行ずつ比べる正規表現で、`name` の組が名前、`level` の組の文字数が深さ。`fences` で始まる行の間は数えない。Markdown の見出しとプレビューは Markdown の拡張機能（1.1.0）の宣言で、Core に Markdown だけの処理は無い。
- **タスク:** 画面とコマンド（タスクの実行・ビルドタスクの実行 Ctrl+Shift+B・テストタスクの実行・最後のタスクをもう一度実行・タスクの終了・タスクの構成）は Core（`crates/workspace/src/tasks`）。タスクはプロジェクトの `.nucleus/tasks.json`（無ければ `.vscode/tasks.json`。VS Code と同じ形: `label`・`type: shell | process`・`command`・`args`・`options.cwd`・`options.env`・`group`（`isDefault`）・`problemMatcher`・`dependsOn`・OS ごとの上書き）と、拡張機能の `contributes.tasks: [{ label, command, args, detail, group, problem_matcher, cwd, when_root_has }]`（`task: [providers]` と `process`）。`${workspaceFolder}`・`${file}`・`${relativeFile}`・`${lineNumber}`・`${env:NAME}` などを置き換え、ホストで動かす（`remote::Request::TaskStart`。出力は `Event::TaskOutput` で流れ、終わると `Event::TaskExited`。止めるときはプロセスグループごと）。出力は出力パネル、問題は `problemMatcher` で読んで問題の一覧とエディタへ（持ち主 `task:<名前>`。動かし直すと前の分を消す）。問題の決まりは VS Code と同じ形（`regexp` と組の番号 `file`・`location`・`line`・`column`・`endLine`・`endColumn`・`severity`・`code`・`message`、続く何行かの決まりの並び、`fileLocation`）で、名前のもの（`$rustc` など）は拡張機能の `contributes.problem_matchers`（`task: [matchers]`）。Core は決まりを 1 つも持たない（Rust の拡張機能 1.3.0 が cargo のタスクと `$rustc` を持つ）。フォルダの中のプログラムを動かすので、信頼したフォルダだけ。
- **Test:** 画面（左のサイドバーのテストのパネル: ファイル → まとまり → テストの木、結果の印、すべて・ファイル・1 つを動かすボタン）とコマンドは Core（`crates/workspace/src/testing`）。中身は拡張機能の `contributes.test_runners: [{ id, label, patterns, tests, suites, command, run_all, run_file, run_test, results: { passed, failed, skipped } }]`（`test: [runners]` と `process`）。Core はプロジェクトのファイルのうち `patterns` に合うもの（2,000 個まで）を読み、`tests`・`suites` の正規表現（`name` の組が名前。複数行にまたがってよい）で探す。インデントがまとまりより深いテストは、その中。動かすときは引数の `${file}`・`${dir}`・`${name}`・`${id}`（`::` でつないだもの）・`${fullName}`・`${workspaceFolder}` を置き換え、出力を行ごとに `results` の正規表現で読む。結果の名前は `id`・`…::<id>`・名前・空白でつないだ名前のどれかと合えばよい（`[…]` の引数は外して比べる）。結果の行が無いテストは、コマンドが通れば「通った」、失敗なら「分からない」。保存したテストのファイルは、そのファイルだけ探し直す。WASM を動かさないので、ブラウザ版とリモートでも同じに動く（コマンドはホストで動く）。
- **インデントと括弧の色:** 空白の印・インデントの縦線・括弧の色を描くのは Core（gpui-kit の手直し、`vendor/README.md`）。色は Workspace が決めてグローバルの `editor::EditorDecor` に置き、エディタはそれを描くだけ。縦線はテーマの Token（`highlight.editor.indent_guide`・`.active`）、段ごとの色と括弧の色は有効な拡張機能の宣言 `contributes.indent_colors: { style, fill_opacity, colors }`・`contributes.bracket_colors: { colors }`（`editor: [decorate]`）から。宣言には色そのものではなく設定のキーを書き、値は利用者の設定（`type: color` の設定、無ければ既定）から読む。WASM は動かさないので、色の変更はすぐに反映される。同じ宣言の拡張機能が複数あれば先のものを使う。例: Rainbow Indent・Rainbow Brackets。
- **整形:** 文書の整形（Shift+Alt+F）と保存前の整形（`editor.format_on_save`）は Core が選ぶ。設定 `editor.default_formatter` が `"lsp"` なら言語サーバー、ほかの名前ならその整形、null なら言語サーバー → 拡張機能の整形の順。拡張機能は `contributes.formatters: [{ name, languages, command, args, when_root_has }]`（`language: [formatters]` と `process: [<コマンド>]`）で、標準入力から中身を受け取り標準出力に整形したものを書くコマンドを宣言する。`args` の `${path}` はファイルの絶対パス、`${relative_path}` はプロジェクトからのパス。動かすのはホスト（`run_process`）で、ワークスペースを信頼しているときだけ（`crates/workspace/src/formatters.rs`）。
- **AI（ACP）:** `crates/acp` が Core のクライアント（Agent Client Protocol v1。1 行 1 JSON の JSON-RPC。`initialize` → `session/new` → `session/prompt`、`session/update` の通知、`session/request_permission`・`fs/read_text_file`・`fs/write_text_file` の要求に答える。認証が要るときは `authenticate`）。エージェントはホストが `AgentStart`（言語サーバーと同じ通り道で、区切りだけ 1 行ずつ）で動かすので、ブラウザ版とリモートでも同じに動く。どの AI をどう起動するかは拡張機能の `contributes.agent_servers: [{ id, label, command, args, env, install, login }]`（`ai: [agents]` と `process`）。`install` は見つからないときの案内、`login` はターミナルで打つログインのコマンド。画面（右のサイドバーの AI パネル: 会話・考え中・ツールの実行・計画・許可・モード）とファイルの読み書き（開いているエディタの内容を優先、書き込みはプロジェクトの中だけ）は Core（`crates/workspace/src/agent.rs`）。例: `extensions-src/ai-claude`・`ai-gemini`・`ai-codex`。

- **Debug（DAP）:** `crates/dap` が Core のクライアント（要求と応答の対応付け、`initialize` → `launch` → `initialized` を待ってブレークポイントと `configurationDone`）。アダプターはホストが言語サーバーと同じ通り道（`LspStart` / `LspSend`、`Content-Length` の区切り）で動かすので、ブラウザ版とリモートでも同じに動く。どのアダプターをどう起動するかと最初の構成は、拡張機能の `contributes.debuggers: [{ type, label, languages, command, args, configurations }]`（`debug: [adapters]` と `process`）。起動構成はプロジェクトの `.nucleus/launch.json`（無ければ `.vscode/launch.json`、VS Code と同じ形で `${file}`・`${workspaceFolder}`・`${env:X}` などを置き換える）、無ければ開いているファイルの言語のデバッガーの構成。画面（副サイドバーのデバッグのパネル: 操作・コールスタック・変数・ブレークポイント・式の評価）、行番号の左のブレークポイント、止まった行の色、キー（F5・Shift+F5・Ctrl+Shift+F5・F6・F9・F10・F11・Shift+F11）は Core。デバッグコンソールは出力パネルの「デバッグ」。例: Python の拡張機能（debugpy）。
- **Settings:** 既定 / ユーザー / ワークスペースの3層。JSON とスキーマで検証し、ホットリロードする。設定画面の項目名と説明も i18n キーで持つ。

---

## 7.5 画面とホスト（リモート版）

画面（workspace・editor・terminal の描画）と、ファイル・プロセスを実際に扱う側（**ホスト**、`host` クレート）を分けている。
画面はファイルやプロセスに直接さわらず、`remote::Client` を通して頼む。取り決めは `remote::proto`（postcard の
フレーム: Request / Cancel / Response / Event。enum は最後に足すだけ）。

| 頼みごと | ホストが行うこと |
|---|---|
| ReadFile / WriteFile / ReadDir / CreateFile / CreateDir / Rename / Trash / Exists / Resolve | ファイル（書き込みは一時ファイル→置き換え、元の権限を保つ） |
| Watch / Unwatch → `DirChanged` | フォルダの見張り（接続ごと） |
| ListFiles / Search | Ctrl+P の一覧、プロジェクト全体の検索（取り消せる） |
| RunProcess | git など（画面を出さない: `background::command`） |
| Terminal* → `TerminalUpdate` | シェルと alacritty の VT。変わった行だけを最大 60 回/秒送る |
| Lsp* → `LspMessage` | 言語サーバーの起動と JSON-RPC の中継（対応付けは画面側の `lsp`） |
| Extension（`extension_host::wire`） | 拡張機能を探して読む・WASM の実行・入れる/消す。拡張機能から画面へのお願いは `Ask`→`Answer` |
| Bootstrap | 設定ファイル・データの場所と、settings.json / session.json / recent.json の中身 |

- **デスクトップ版**: ホストを同じプロセスで動かし（`host::local`）、同じ符号化を通す（動きはリモートと同じ）。
- **ブラウザ版**（`nucleus-web`、wasm32）: `nucleus-server` に WebSocket（`/ws`）でつなぐ。サーバーは
  パスワードでログインさせ（クッキー）、自分で作った証明書の HTTPS（指紋を表示）か、`--tls-cert`/`--no-tls`。
  画面のファイル（`dist/web`）は `scripts/build-web.sh` で作る。ブラウザ版では tree-sitter の代わりに syntect で色を付ける。
- **共同開発**: 利用者の ID は ed25519 の鍵（`identity` クレート）。UUID は公開鍵の SHA-256 から作る。
  `/ws` につなぐとサーバーが合図（`JoinChallenge`）を送り、画面は署名して `Join` を返す。パスワードのサーバー
  （`nucleus-server`）では持ち主として、デスクトップ版の「外部に公開」（`nucleus_server::start` を同じプロセスで動かす、
  `Gate::Approval`）では持ち主が名前と UUID を見て、権限（View / Edit / All）を選んで許す。ホストは
  入った人の頼みごとを権限（`host::allowed`）と場所（持ち主が開いているフォルダの中だけ、`..` やリンクで外へ出られない）で
  確かめる。入った人の Bootstrap には持ち主の設定・セッションを入れず、開くフォルダだけを渡す。拡張機能は持ち主の
  ものを共有し、入った人は起動し直したりルート・設定を変えたりしない。つながっている人は `Event::Peers` で全員に届く。
- **同時編集**: ホストはファイルごとに CRDT の文書（`coedit` クレート、yrs、位置は UTF-8 のバイト）を持ち、
  `DocOpen`（なければ持ち主の画面の中身かファイルの中身で作る）・`DocUpdate`（ほかの開いている人へ中継）・
  `DocCursor`（名前つきで中継）・`DocClose` を扱う。エディタは自分の編集を `InputEditsEvent` から送り、
  ほかの人の変更は `apply_remote_edits`（vendor の手直し。カーソルを保ち、元に戻すの履歴に入れない）で入れる。
  入った人はいつも、持ち主は公開しているあいだ同時編集になる。
- **誰がどこにいるか**: ホストはカーソルを送ってきたファイルを人ごとに覚え、変わるたびに `Event::Presence` を全員に送る
  （つないだときの分は `HostInfo.presence`）。ファイルの木はその人の色（`editor::peer_color`、端末の 6 色。入った人の
  番号は空いているいちばん小さいもの）で印を付ける。
- **デスクトップから入る**: `nucleus --join <場所> --fingerprint <指紋>`。`nucleus_server::client::join` が WebSocket
  （rustls。指紋を渡せば証明書の SHA-256 で確かめ、渡さなければふつうの認証局）でつなぎ、署名して入る。
- `extension_host` は `native` 機能（wasmtime・ファイルからの読み込み・ダウンロード）を持たずにビルドでき、
  画面側はマニフェスト・ui の型・`ExtensionStore` と、ホストへの窓口（`WasmHost`）だけを使う。

## 8. 性能の目標（CI で計測する）
| 項目 | 目標 |
|---|---|
| キー入力から描画まで（10万行のファイル） | < 8ms |
| 起動から最初のフレームまで | < 300ms（Extension の数に依存しない） |
| アイドル時の CPU 使用率 | 約 0% |
| テーマ・言語の切り替え | 1フレーム |
| Extension の UI パッチの反映 | 1フレーム以内 |

---

## 9. 実装の順番
1. **P0 基盤:** Cargo workspace、`theme`（Core Token の生成、Nucleus One Dark/Light、キャッシュ）、`i18n`（Fluent、en/ja）、ウィンドウと Workspace の骨格（TitleBar・DockArea・StatusBar） — **完了**（Dock のレイアウトの保存と復元は P2 で行う）
2. **P1 エディタ:** フォルダを開く、ProjectTree、ファイルを開く・編集・保存、タブ、検索バー — **完了**
   - 暫定: tree-sitter の文法は今は gpui-kit の機能として Core に同梱している。P4 で `language` 権限の Extension に移す。
   - 未対応: 開いたファイルをツリーで表示する（reveal）。
3. **P2 操作系:** コマンドパレット、ファイル検索、設定、キーバインド — **完了**
   - コマンドパレット（`Ctrl+Shift+P`）とファイル検索（`Ctrl+P`）は gpui-kit の `Command` 部品に、自前のあいまい検索（nucleo）の結果を渡す。
   - 未保存のタブは Atom と同じく閉じるボタンの代わりに ● を出し、`Ctrl+W`・ウィンドウを閉じる・終了で「保存 / 保存しない / キャンセル」を確認する。確認ダイアログは gpui の prompt を差し替えた Token だけで描くもの。
   - 設定は 既定 → ユーザー → フォルダ の3層の JSON（コメント可）。保存すると即座に反映する（テーマ、表示言語、エディタのフォントとタブ幅など）。キーバインドは設定の `keymap` で足せる（反映は再起動後。gpui のキーバインドは個別に外せないため）。
   - セッション（開いていたフォルダ・ファイル・ドックの状態）を保存し、次回の起動で復元する。gpui-kit の `DockArea::load` は使わず、Nucleus 独自の形式で持つ。
   - 検索と置換は Atom 式の下部パネル（`Ctrl+F` / `Ctrl+H`、`F3` / `Shift+F3`）。gpui-kit エディタの検索エンジンが対応していないため、正規表現と単語単位の検索は未対応（大文字小文字の区別のみ）。
4. **P3 端末:** Terminal（下ドック） — **完了**
   - シェルを最初に表示したときに起動（アプリの起動時間に影響させない）。複数のターミナル（`Ctrl+Shift+`` ` ``）、表示の切り替え（`Ctrl+`` ` ``）、スクロールバック 10,000 行、ブラケットペースト、終了後の再起動。
   - シェルで使う `Ctrl+B` / `Ctrl+P` / `Ctrl+W` などは、ターミナル内ではワークスペースのショートカットにせずシェルへ渡す。
   - 未対応: マウスでの選択とコピー、マウス入力の転送（vim などのマウス操作）、ターミナル内での IME 変換（変換確定後の文字は入る）。
5. **P4 Extension 基盤:** マニフェストと権限、起動の流れ、データ系の権限（テーマ・言語パック・文法） — **完了**
   - `extension_host`: `extension.yaml` の読み込みと検証（未知の権限、宣言していない機能の使用、名前空間の違う Token、ワイルドカードの network / process はエラー）。組み込み（リポジトリの `extensions/` をアプリに埋め込む）とユーザーのもの（`~/.local/share/nucleus/extensions/`）を探す。同じ ID ならユーザーのものを使う。
   - 段階1（データ系の権限）を起動後にバックグラウンドで読み、UI スレッドで1回だけ反映する: `theme.colors`（テーマ一覧に追加）、`theme.tokens`（拡張 Token）、`locale.messages` / `locale.pack`（Fluent）、`language.grammars`（ファイルと言語の対応）。
   - テーマ・表示言語はパレットから選べる（`Theme: Select Theme…` / `Display Language: Select…`）。選んだ値はユーザー設定に1行だけ書き込む（コメントは残す）。
   - 設定 `disabled_extensions` で Extension を無効にできる。
   - 例: テーマ Extension `extensions-src/theme-nord`（一覧から入れる）、言語パックの例 `examples/extensions/locale-es`。
   - アイコンテーマ（`icon_themes`、`theme: [icons]`）: ファイル名・拡張子・フォルダ名からアイコン（SVG、明るいテーマ用の差し替えも）を選ぶ。`workbench.icon_theme` で選ぶ。例: `extensions-src/icons-material`（Material Icon Theme、MIT）、`extensions-src/icons-jetbrains`（IntelliJ の新しい UI のアイコン、Apache 2.0）。`extensions-src/tools/gen_icon_themes.py` で作る。
   - syntax テーマ（`syntax_themes`、`theme: [syntax]`）: 色分けの色だけのテーマ（`{ name, mode, syntax: { keyword: "#..." } }`、鍵は `highlight.syntax.` を除いた Core Token 名）。設定 `syntax_theme` で UI テーマとは別に選び、UI テーマの `highlight.syntax.*` を上書きする（例: 画面は Nucleus One Dark、コードは GitHub Dark）。テーマの拡張機能（`theme-*`）は同じ色の syntax テーマも持つ。
   - 文法: gpui-kit に組み込みの文法がある言語は Core の一覧（`crates/editor/src/languages.rs`）。それ以外の言語は言語の拡張機能が tree-sitter の WASM の文法と問い合わせを持つ。
6. **P5 WASM:** `core@1` の API、コマンド、言語サーバーの起動設定 → LSP — **完了**
   - スニペット（1.2.0）: `contributes.snippets: [{ language, path }]`（`language: [snippets]`、弱い権限）で、VS Code と同じ形の JSON（コメントと最後の `,` も可）を持てる。`extension_host::snippets` が読み、補完の候補（打った語に前から合う `prefix`）に出す。展開は gpui-base に足した `input/editor/lsp/snippet.rs`: `$1`・`${1:名前}`・`${1|a,b|}`・`$0`・変数（日付・`UUID`、知らないものは名前）を外して、2 行目から今の行のインデント、`\t` はエディタのインデントにし、いちばん小さい番号のタブストップ（無ければ `$0`）を選ぶ。LSP にも `snippetSupport: true` を伝えるので、言語サーバーのスニペットも同じに入る。Tab で次のタブストップへ移る機能はまだない。
   - 要る Nucleus の版（1.2.0）: マニフェストの `nucleus: ">=1.2.0"`（semver の条件）。合わない Nucleus は、一覧から入れる前（一覧の項目にも写す）と、読み込むときに止めて理由を出す。開発版・ベータ版はプレリリースを外して比べる。
   - 文法（1.2.0）: gpui-kit の tree-sitter の文法に Java・Kotlin・C#・Lua・PHP・Ruby・SQL・Makefile・CMake・diff を足し、gpui-kit に無い PowerShell と ini は `crates/nucleus/src/grammars.rs` が起動のときに登録する（色の決まりは `crates/nucleus/queries/`）。拡張子の対応は `editor::file::language_for`、LSP の languageId は `language_support::lsp_language_id`（`tsx` → `typescriptreact` など）。
   - 外のコマンドの起動（`background::command`）は、Windows では名前だけのコマンドを PATH から PATHEXT の拡張子で探す（npm の `.cmd` の言語サーバーも起動できる）。
   - `lsp`: 自前の LSP クライアント（JSON-RPC、読み書きは専用スレッド、位置は utf-32 を優先して交渉）。`contributes.language_servers` と `language: [servers]` + `process: [<コマンド>]` で起動する。宣言の `install`（1.2.1）は、サーバーが見つからないときにお知らせに出す入れ方（コマンドか URL）。画面ではサーバーを「JSON 言語サーバー」のように言語の名前で呼び、コマンド名は出さない。言語の拡張機能は `extensions-src/lang-*`（データだけ: 拡張子・言語サーバー・スニペット。一覧から入れる）。組み込みは Git と Word Tools だけ。
   - エディタ: 診断（下線と Problems パネル、ステータスバーの件数）、補完、ホバー、定義へ移動（`F12`、別ファイルにも飛ぶ）。
   - WASM: wasmtime の Component Model。WIT は `crates/extension_api/wit/nucleus.wit`（`nucleus:extension@1.0.0`）、Extension 作者向けの SDK は `crates/extension_api`（crate 名 `nucleus-extension-api`、`export_extension!`）。`wasm32-wasip2` でビルドする。
   - ホスト関数（`core@1`）: `log` / `notify` / `workspace-root` / `read-file`（`workspace: [fs.read]`）/ `write-file`（`workspace: [fs.write]`）/ `active-document`（`editor: [read]`）/ `replace-active-text`（`editor: [edit]`、元に戻せる）/ `run-process`（`process: [<コマンド>]`、名前だけ。パスは不可）。権限は呼ぶたびに確かめ、なければエラーを返す。ワークスペースを信頼していない（制限モード）あいだは、`run-process` などコマンドを動かす呼び出しはすべてエラーになる（信頼すると `RootChanged` がもう一度届くので、そこでやり直す）。ファイルはワークスペースの中だけ（`..`・外への絶対パス・シンボリックリンクでの脱出を拒む）。
   - 段階3: 段階1の後に、`main` を持つ Extension を1つずつ専用スレッドで起動して `activate` を呼ぶ。1回の呼び出しは 5 秒（epoch 割り込み）、メモリは 64MB まで。打ち切られた Extension はそれ以降止める。WASI は p2 で、ファイル・ネットワーク・環境変数は渡さない。
   - `contributes.commands` はコマンドパレットに並び、`key` でショートカットも登録される。コマンド ID は `<Extension 名>.` で始める。
   - 例: 組み込みの `extensions/nucleus.word-tools`（ソースは `extensions-src/word-tools`、`build.sh` で WASM を作り直す）。単語数を数える・行を並べ替える（`Ctrl+Alt+S`）。
   - 未対応: `run-process` の時間切れ（WASM の 5 秒の外で待つ）、同時起動数の上限と優先順位、`network` 権限を使う API、Extension の言語サーバー以外からの LSP 利用、utf-16 のサーバーでの診断位置の厳密な変換。
7. **P6 UI API:** `ui@1`、`ui_bridge`、スロット → 公式の Git Extension を UI 付きで作る — **完了（最初の版）**
   - WIT の `ui` interface（同じ `nucleus:extension@1.0.0` パッケージ。manifest の `api.ui: 1` で使うことを宣言する）。Extension は `render(view) -> list<node>` で要素の木を返し、`handle-ui-event(view, key, event)` でイベントを受け取る。木は平らな配列（0 番が根、子は添字）で、Nucleus が形を確かめてから描く（範囲外・循環・1万要素超はエラー）。
   - 要素: `stack`（縦横・gap・padding・grow・spread）、`scroll`、`text`、`icon`、`button`、`input`（1行 / 複数行）、`list-item`（アイコン・詳細・印・ホバーで出るボタン）、`section`（折りたためる見出し・件数・ボタン）、`divider`、`skeleton`。色は役割（tone → Token）、寸法は段階値（none / xs 4 / sm 8 / md 12 / lg 16px）だけ。
   - 入力欄の中身と見出しの開閉は Nucleus が持つ。Extension は `change` / `submit` で値を受け取り、`revision` を増やしたときだけ中身を置き換えられる（コミット後に空にする、など）。
   - 描き直し: コマンド・UI のイベント・ワークスペースのイベント（`root-changed` / `file-saved` / `window-focused`）を処理した後に、その Extension のビューを描き直す。木は毎回まるごと返す（差分パッチは今後）。
   - `contributes.views`（`location: left | right | bottom`、`ui: [panel.<場所>]` の権限）。段階2として、段階1の後にドックへ置き、中身は Extension の起動まで Skeleton。右ドックでは Extension のビューを先頭に並べる。
   - ホスト関数 `open-file(path, line)` を追加（ワークスペース内だけ）。
   - 公式の Git Extension `extensions/nucleus.git`（ソースは `extensions-src/git`、権限は `ui: [panel.right]` と `process: [git]` だけ）: 変更の一覧（未ステージ / ステージ済み、M・A・D・R・U の印）、ファイルごと・まとめてのステージと取り消し、コミット（`Ctrl+Enter`、1行目の文字数表示）、Push / Fetch、ファイルを開く、空のフォルダでの `git init`。コマンド `Git: Refresh` / `Git: Stage All Changes` / `Git: Commit Staged Changes`。
   - 未対応: ガター（行ごとの変更の印、`editor: [decorate]`）とプロジェクトツリーの変更の印、差分表示（P7）、`tabs` / `markdown` / `code` / `canvas` などの要素、ステータスバー・タイトルバーのスロット、Extension の文言の多言語化（Git の画面は英語のみ）、描き直しの差分パッチ。
8. **P7 仕上げ:** プロジェクト全体検索、Diff、拡張機能の管理画面、Light テーマの調整 — **進行中**
   - プロジェクト全体の検索と置換（左ドックの Search、`Ctrl+Shift+F`）: `.gitignore` に従って辿り、正規表現・大文字小文字・単語単位・対象のファイル（glob、`!` で除外）を切り替えられる。入力のたびに前の検索を取り消してバックグラウンドで探す（5,000 件まで、2MB を超えるファイルとバイナリは飛ばす）。結果はファイルごとにまとめ、見えている行だけを描く。行をクリックするとその位置を開く。すべて置換は確認してから行い、開いているファイルはエディタの中で（元に戻せる）、それ以外はディスク上で置き換える。正規表現では `$1` が使える。
   - Diff（デザイン 10）: Git の変更の一覧でファイルをクリックすると、タブで差分を開く（未ステージはインデックスと、ステージ済みは HEAD と比べる）。色分けつき、塊ごとの見出しと行番号、前後の塊へ移動。「変更をステージ」（Extension が `git apply --cached` を行う）と「変更を元に戻す」（開いているファイルはエディタの中で、元に戻せる）。エディタで編集すると差分も新しくなる。API に `show-diff`（`ui: [tab]`）と `run-process-input`（標準入力つき）を追加した。未対応: 左右に並べる表示、エディタのガターの変更の印。
   - MiniMap（公式 Extension `nucleus.minimap`、ソースは `extensions-src/minimap`。組み込みではなく公開リポジトリから入れる）: エディタの右側に 1 行 2px の縮図を描き、見えている範囲を重ねる。クリック・ドラッグでその場所へ動かす。長いファイルでは縮図も一緒に動く。`Minimap: Toggle` で隠せる。権限は `ui: [editor.side]` と `editor: [read]` だけ。
     - そのために API を足した: ビューの置き場所 `location: editor`（エディタごとに1つ、`render` には `<view>@<エディタ番号>` が渡る）、要素 `canvas`（Token の色の四角形の一覧、`pointer` イベント）、ホスト関数 `editor-view` / `editor-text` / `scroll-editor`。エディタの内容か見えている範囲が変わったときだけ描き直し、Extension は内容の版が同じなら字句の解析を使い回す。
   - Extension の公開リポジトリ [sofia-gros/nucleus-extensions](https://github.com/sofia-gros/nucleus-extensions): `extensions/<id>.yaml`（配布物の場所と sha256）を PR で登録する。CI が `nucleus-ext index . --check` で配布物をダウンロードして検証し、`index.json` が最新かを確かめる。配布物は Extension のフォルダの `.tar.gz`（`nucleus-ext pack` で作る。中身の順と時刻を固定するので同じ中身なら同じ sha256）。
   - 拡張機能の画面（`Ctrl+Shift+X`、タイトルバーの Extensions）: 「インストール済み」（有効・無効の切り替え、ユーザーのものはアンインストール、読めなかったものの理由）と「探す」（`index.json` の一覧、検索、インストール・更新）。インストールの前に権限を見せて確認する（強い権限には ⚠）。sha256 と、中の `extension.yaml` の ID・版・権限が一覧と同じかを確かめてから `~/.local/share/nucleus/extensions/<id>/` に入れ、再起動せずに使えるようにする（段階1と段階3をその Extension だけ行う）。アンインストールと有効・無効の切り替えは再起動で反映する。一覧の場所は設定 `extensions_registry` で変えられる。
   - `crates/nucleus-ext`（CLI）: `validate` / `pack` / `index`。
   - Git の変更の印（API 1.3.0）:
     - 行番号の横とスクロールバー: 追加（緑）・変更（黄）・削除（赤の境目）。Nucleus が「元の内容」といまのバッファを比べて描くので、保存前の編集にもついてくる。元の内容の取り方は Extension が `contributes.quick_diff`（`editor: [decorate]` と `process` の権限）で宣言し、Nucleus がファイルを開いた・保存した・ウィンドウに戻った・Git の操作の後に実行する（Git は `git show :./<path>` でインデックスと比べる）。イベントを足さずに済むので、前の版の Extension はそのまま動く。
     - プロジェクトツリー: ファイル名の色と右端の文字（M / A / U / D / R / !）、変更を含むフォルダの点。Extension が `host.decorate-files`（`ui: [tree.decorate]`）で渡す。
     - Git Extension 1.1.0: 開いているフォルダがリポジトリの一番上でないとき（ファイルを1つ開いて親フォルダが開いた場合など）も、パスを開いているフォルダからに直して扱う。マージの衝突を「!」として出す。
   - API 1.5.0（エディタのタブの画面と画像）:
     - `location: tab` のビューは、エディタのタブに開く（`host.open-tab(view, instance, title)`。`render` には `<view>@<instance>` が渡る）。タブが前に出た・外れたら `$tab`（toggle）、閉じたら `$closed`、未保存（`set-tab` の `dirty`）のタブを閉じるときは Nucleus が確かめて、保存なら `$save` を送る。
     - `contributes.custom_editors`（`view`・`patterns`・`priority`）: 合うファイルを開くと、テキストではなくそのビューのタブで開く（instance はワークスペースからの相対パス）。拡張機能を読み込む前に開いたファイル（セッションの復元）は、読み込んでから開き直す。
     - `ui.canvas-image`: 画像はホスト（リモートならその相手）から読み、パスと版で覚えておく。gpui の画像は線形でぼかして拡大するので、`pixelated` は見えている画素を 1 つずつ四角で描く（横に同じ色が続けばまとめる。多すぎれば 1 枚の画像として描く）。画像は四角形より下に描く。
     - `ui.canvas-options`: ホイール・マウスの位置（1 秒に 60 回まで）・右クリック・キーを `change(JSON)` で送る。この canvas には大きさ（`resize`）も送る。
     - `host.set-timer(view, ms)`: 後で `$timer` を 1 回送る（同じビューで待っているものがあれば重ねない）。拡張機能を止めたら送らない。
     - 画像ビューア（`extensions-src/image-viewer`）は Git と同じく組み込み。
   - API 1.6.0（Mod の開発の道具のための土台）:
     - フォームの部品 `ui.form-field(key, field-spec)`: `render` の中で呼ぶと、同じ key の `input` を、選ぶ一覧（select）・チェック（checkbox）・札（cards、アイコンと説明つき）・ラジオ（radio）に置き換えて描く。値が変わると `change(値)`。既にある `kind` の形を変えずに済む。
     - `host.pick-folder(view, key, title)`（`ui: [dialog]`）: OS のフォルダを選ぶ画面。選ばれたら `submit(絶対パス)`。答えは別のスレッドで待つので、その間も拡張機能は描ける。選ばれたフォルダの中は、ワークスペースの外でも（絶対パスで）`read-file`・`write-file`・`read-binary`・`list-dir`、`cwd`・`open-folder` に使える（新しいプロジェクトを作って、マニフェストに書き足すため）。
     - `host.quick-pick(key, placeholder, items)`（`ui: [dialog]`）: コマンドパレットの形で候補から選ぶ。選ばれたら `("$quickpick", key, submit(項目の key))`。
     - `host.run-in-terminal(title, command, args, cwd)`（`process: [<コマンド>]`）: 新しいターミナルを開き、シェルが起動したらコマンドの行を打ち込む（対話が要るもの・ゲームの起動向け）。
     - `host.spawn-task(id, title, command, args, cwd)` / `stop-task(id)`（`process: [<コマンド>]`）: 裏で実行し、行ごとに出力パネル（下のドック）へ流す。チャンネルは `<拡張機能>/<id>`。終わると `("$task", id, submit({"code", "output"}))`（出力は最後の 64 KiB）。止めるときはプロセスのグループごと止める。拡張機能を止めたら動いているものも止める。
     - `host.set-diagnostics(path, list<diagnostic>)`（`editor: [diagnostics]`）: 問題パネルとエディタに、言語サーバーの診断と合わせて出す。列は文字の数。
     - 補完とホバー: `contributes.completions`（`patterns`・`triggers`・`hover`、`editor: [read]`）に合うファイルでは、`("$complete", 相対パス, submit({"line","column","text","trigger"}))` を送り、拡張機能は中で `ui.complete(items)` を呼ぶ（ホバーは `$hover` と `ui.hover(markdown)`）。言語サーバーがあれば、その候補・ホバーと合わせて出す（エディタ部品の provider を包む）。候補はカーソルの前の語（英数字・`_`・`.`・`:`・`/`・`-`。`minecraft:block/stone` やパスをまとめて）を置き換える。スニペット（`snippet: true`）はエディタ部品が展開する（下）。ワイヤには `Call::Query` / `Reply::Query` を足した（ランタイムでは `handle-ui-event` を呼び、その間に集めたものを返す）。
     - `host.insert-text(text)`（`editor: [edit]`）: 前のエディタのカーソルに入れる。
     - `host.set-run-configs(items, selected)`（`ui: [titlebar]`）: タイトルバーの右に「選ぶボタンと ▶」を出す。▶ は `("$run", 選んでいる key, click)`、選び直すと `("$run", key, change(key))`。
     - `host.open-folder(path)`（`ui: [dialog]`）: 作ったプロジェクトを開く。
     - `contributes.welcome`（`title`・`description`・`icon`・`command`）: ようこその画面の「始める」に並べる。`%key%` で拡張機能の文言を使える。
     - `host.list-dir(path)`（`workspace: [fs.read]`）: フォルダの中身（名前の順、1 万件まで）。SDK やテクスチャを探すため。
     - `ui.pane(section-key, width)`: その section を、決まった幅・高さいっぱい・中身はスクロールの欄として描く（部品の一覧や属性の欄）。横並びの stack に `grow` を付けると、子を高さいっぱいに伸ばす（画面を左右に分ける形。今までの拡張機能は使っていなかった）。
     - `host.granted-folders()`: `pick-folder` で選ばれたフォルダ。拡張機能ごとに `<データ>/nucleus/extension-grants/<id>.json` に覚え（新しいものが後ろ、32 まで、ある絶対パスのフォルダだけ）、次の起動でも選び直さずに使える。アンインストールで消える。
     - `host.fetch(key, url, save-to)`（`network: [<ホスト名>]`）: HTTPS で取る（64 MiB まで、ホストは権限の名前と同じもの、ユーザー名・ポート付きは不可、転送先は問わない）。裏のスレッドで取り、`handle-ui-event("$fetch", key, submit(json))` で `{"size", "sha256", "body"}` か `{"error"}`。`save-to` を渡すと本文はファイルへ（`write-file` と同じ場所だけ）。
     - `host.write-file` は親のフォルダが無ければ作る。`host.open-file` に行を付けると、Custom Editor のあるファイルでもテキストで開く（問題パネルから飛ぶときも同じ）。
     - Ctrl+S（すべて保存も）は、フォーカスのある拡張機能のタブにも `$save` を送る。
     - 出力パネル（`crates/workspace/src/output.rs`）: 前は「まだ使えない」だけだった。チャンネルごとの札、実行中・終了コードの表示、最後を追いかける・消すボタン、色の制御文字を除く、`error`・`warning` で始まる行の色。
     - Horizon / Sunrise Mod Tools（公式 Extension `nucleus.mod-tools`、ソースは `extensions-src/mod-tools`。組み込みではなく公開リポジトリから入れる）。設計は `docs/design/MOD_TOOLS.md`。
       - 作成のフォーム（`new@form` のタブ、ようこその画面と `Mod: New Mod Project…`）: 遊ぶ場所（Sunrise・Horizon）と種類（データ・コード）を札で選び、名前から Mod ID を作って確かめ、`pick-folder` の場所に、公式の道具（`cargo sunrise-mod new` / `cargo horizon-mod new`）を `spawn-task` で動かして作る。ひな形は持たない。終わったら作者・説明（PlutoLib は Horizon のコードの Mod の `horizon-mixin.toml` に `pluto_lib = "^0.1"`）を書き足して `open-folder`。道具が無ければ入れ方を出す。
       - 実行の構成（タイトルバー）: 構成は手順の列（前が成功したら次）。一覧の最後の「Run Settings…」で設定のタブ（`run@settings`、`.nucleus/mod-tools.json`）を開く: 開くワールド（タイトル画面を飛ばす）とクリエイティブ、Horizon のコードの Mod のビルドの種類（`dev`・`performance`・`release`）とインスタンス、Sunrise のリソースのフォルダ、コンテンツの Mod のゲームの実行ファイル、ほかの引数。
         - Sunrise のコードの Mod: `cargo sunrise-mod run --resources <設定> -- --world <W> --creative`（Mod だけを SDK の作り済みのゲームに対してコンパイルする。リソースが無ければ設定を開く）。データの Mod は `run -- --resources …`。check・build も。
         - Horizon のデータの Mod: `cargo horizon-mod run -- --world <W> --creative`、build、check（`target/horizon-mod/<id>.hmod`）。
         - Horizon のコードの Mod: 「Build & Run」は `horizon-launcher native-build <フォルダ> --profile dev [--instance I] --trust-native-code` → `horizon-launcher play [--instance I] --world <W> --creative`。ゲームがビルド済みなら、ランチャーは Mod が変えたクレートだけを再コンパイルする（変わっていなければ何もしない）。`dev` は Mod の変更の再ビルドが約 6 倍速い（ゲームは遅め）。PlutoLib を使う Mod は、`.hnmod` を展開した `target/horizon-dev/<版>/pluto_lib/` の隣に Mod（`.hnmod` に入るファイルだけ、変わったものだけ）を写し、そのフォルダをビルドする（`native-build .` は依存を入れないため）。出力の `error[..]: …` と `--> path:line:col`、`path:line:col: error: …` を問題パネルへ（依存や SDK の中の場所は出さない）。
       - hook: SDK のソース（`.sunrise/sdk/api/crates/sunrise-mod-api/src` の `trait Hooks`）から関数の形をそのまま写し（host の型は hook ごとに違う）、`surface.json` の `hook:<名前>` から説明・side・NeoForge / Fabric での名前を足す。`Mod: Find Hook…`（quick-pick → insert-text）と、`impl Hooks for` の中の `fn ` の補完。
       - 補完: マニフェスト 3 種のキー・値・表とホバー、データの JSON の ID（`parent`・`model`・テクスチャ・アイテム・ブロック・タグ・翻訳キー・音。プロジェクトの `assets/`・`data/` から作る）。保存したモデルの JSON で、自分の名前空間の無いテクスチャ・モデルを警告にする。
       - GUI エディタ（`*.screen.json` の Custom Editor）: 左に部品と部品の木、真ん中にキャンバス（Minecraft の見た目、GUI の倍率は整数）、右に属性。置く・動かす（ほかの部品・画面の端と真ん中にそろう合わせ線）・大きさを変える・範囲で選ぶ・そろえる・等間隔・重なり順・コピーと貼り付け・元に戻す。デザイン / 分割 / コード（JSON を色つきで、選んでいる部品の行を目立たせる）。プレビューはダミーのアイテムを置く・取る・半分、結果のスロットには置けない、ボタン、文字の入力、進み具合が動く。「コードを作る」は Horizon のメニューの型（`data/<id>/horizon/menu/<name>.json`）とスロットの位置の定数、Sunrise の `mod_api::client::widgets` でボタンと入力欄を置く関数と板・スロットの枠を描く関数（説明書にある API だけを使う）。
       - PlutoLib（`src/pluto.rs`）: 使うと決めたとき（作成のフォームのチェック、`Mod: Add PlutoLib Dependency`）、`fetch` でリリースの一覧（`api.github.com/repos/sofia-gros/horizon-mods/releases`）から `pluto-lib-v*` の `pluto-lib.hnmod` を新しい順に取り、GitHub の SHA-256 と照らす。依存の条件（あれば）に合い、プロジェクトの `horizon_revision` と同じ Horizon のものを選ぶ（無ければ条件に合う一番新しいもの）。中の API のソースを `target/pluto-lib/` に展開し、`[dependencies]` に版を書き、`horizon-launcher mods add-github <リリース> --mod pluto_lib --trust-native-code` でゲームに入れる。依存はあるのにソースが無いとき（`cargo clean` の後）は、補完のために取り直すだけ（ゲームには入れない）。ソースの `exports.rs` と `pub use` をたどって `pluto_lib::` の名前を、`impl X { pub const NAME: &'static Event<A, R> }` からイベントを読む（本物で 526 の名前、76 のイベント）。`Mod: Find PlutoLib Event…`（選ぶと `pluto_lib::X::NAME.register(|引数| { … });` を入れる）、`pluto_lib::` と `X::` の後ろの補完（イベントは登録の形で）、ホバー。
       - テスト: `crates/extension_host/tests/mod_tools.rs` が、一時フォルダの Sunrise の Mod と SDK のひな形、PlutoLib を使う Horizon の Mod で、実際の WASM を動かす。
   - API 1.7.0（行の注釈）:
     - `host.set-annotations(path, items, cursor-only)`（`editor: [decorate]`）: ファイルの行の終わりに薄い文字を出す。Extension ごとに置き換え、空なら消す。`cursor-only` ならカーソルのある行の分だけを出す（Core がカーソルの動きに合わせて出し直す）。同じ行では、型のヒント → CodeLens → 拡張機能の順に並ぶ。書き換えで行はずれないので、保存（`file-saved`）で出し直す。
     - `$editor` の `active`: エディタが前に出たら、`editor: [decorate]` の Extension に `submit(相対パス)` で知らせる（同じファイルが続けて前に出ても 1 回）。
     - Git Extension の行ごとの Blame: `git blame --porcelain` を読み、カーソルの行に「作者, 3 days ago · コミットの 1 行目」を出す（まだコミットしていない行は `You, uncommitted changes`）。`Git: Toggle Line Blame` で切り替え。
   - API 1.8.0（文字を打ってもらう欄）:
     - `host.input-box(key, placeholder, prompt)`（`ui: [dialog]`）: コマンドパレットの形の 1 行の欄を出す。打つと、打った文字が 1 つの候補として出て（下に `prompt`）、Enter で `handle-ui-event("$inputbox", key, submit(文字))`。やめたら何も来ない。中では quick-pick と同じ画面・同じ通り道（`UiRequest::QuickPick` の `input`）を使う。
     - Git Extension のブランチ: ステータスバーにいまのブランチ（`↓N ↑N` つき）を出し、押す（または `Git: Checkout to…`）と「Create new branch…」「Create new branch from…」・ローカルのブランチ・リモートのブランチ（新しいコミット順、`git for-each-ref`）の一覧。リモートのブランチは同じ名前のローカルがあればそれへ、無ければ追いかけるブランチを作って切り替える（`git switch -c <名前> --track`）。
   - API 1.1.0（`nucleus:extension@1.1.0`）: `host.get-setting` と `ui.canvas-text` を足した。**既にある型は変えず、関数と型を足すだけ**にしている（Component Model では、record / variant の形を変えると前の版でビルドした WASM が読み込めなくなる）。1.0.0 でビルドして公開した MiniMap がそのまま動くことをテストで確かめている（`crates/extension_host/tests/fixtures/`）。1.1.0 の関数を使う Extension は、1.0 の Nucleus では起動に失敗する（足りない関数として報告される）。
   - Extension の設定（`contributes.settings`、`type: enum | boolean | number`。`number` は `min` / `max` で範囲を決められ、範囲外や数でない入力はエラーを出して書き込まない）: 拡張機能の画面の ⚙ で変える。値はユーザー設定の `extension_settings`（`{ "<id>": { "<key>": 値 } }`）に書き、Extension は `get-setting` で読む（未設定なら既定値）。値が変わると、その Extension のビューを描き直す。
   - 更新の確認: 起動後に一度、ユーザーが入れた Extension（組み込みは除く）の新しい版が一覧にあるか確かめる（設定 `check_extension_updates` で止められる）。あれば通知（「拡張機能を開く」ボタン）とステータスバーの「更新 N 件」を出し、拡張機能の画面に「x に更新」を出す。更新は再起動なしで反映し、動いていた WASM は止めて新しい版を起動し、ビューを描き直す。
   - MiniMap 1.1.0: 設定 `mode` で「Blocks」（1 行 2px の四角形）と「Characters」（実際の文字を 1 行 4px で描く）を切り替える。
   - MiniMap 1.2.0: 設定 `zoom`（数、既定 1.0、0.5〜4）で縮図そのものを拡大する。行の高さ・文字の大きさ・幅をまとめて掛ける（幅は 320px まで）。2〜3 にすると縮図の上で文字が読める。API は変えていない（値は `get-setting` で読む）が、`type: number` の設定を使うので、これに対応していない Nucleus では読み込めない。
   - 設定ファイルの書き換え（`settings::set_value`）は、オブジェクトや配列の値（複数行でもよい）も置き換える（以前は1行の値だけで、`extension_settings` が2つ書かれていた）。
