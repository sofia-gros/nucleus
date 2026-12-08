# Microsoft Store の掲載内容

Partner Center の「ストア登録情報」（Store listings）に、そのまま貼り付けて使う文。
日本語（ja-JP）と英語（en-US）の 2 つを登録する。画面写真は `screenshots/ja/`・`screenshots/en/`。

文字数の上限: 説明 10,000 字・短い説明 1,000 字・新機能 1,500 字・機能の一覧は 1 行 200 字で 20 行まで・
検索キーワードは 7 個まで（合わせて 21 語まで）。

---

## 日本語（ja-JP）

### 製品名
Nucleus

### 説明（Description）

Nucleus は、Rust で作った軽くて速いコードエディタです。起動も入力もすばやく、必要な機能は拡張機能で足していけます。

■ 書く
・マルチカーソル、矩形選択、行の移動・並べ替え、括弧の自動の閉じ、折りたたみ
・選択を広げる・狭める、カーソルの履歴、ブックマーク
・保存時の整形、EditorConfig、ローカルの履歴（保存のたびの記録から戻せる）

■ 言語の機能（言語サーバー）
・補完、ホバー、定義へ移動、参照、名前の変更、エラーと警告の表示、コードアクション
・引数のヒント、インレイヒント、CodeLens、意味による色分け
・Rust、Python、Go、JavaScript / TypeScript、Java、C / C++、C# など 25 の言語を拡張機能で

■ 探す・移動する
・ファイルを探す、コマンドパレット、プロジェクト全体の検索と置換（正規表現）
・パンくずリスト、スティッキースクロール、記号で探す

■ Git
・変更の一覧、ステージ、コミット、Push、差分、行ごとの Blame
・マージの衝突を解く画面、ブランチの切り替えと作成

■ 実行・デバッグ・テスト
・ターミナル、デバッグ（DAP）、テストの画面
・タスク（tasks.json。Ctrl+Shift+B でビルド。コンパイラのエラーを問題の一覧へ）

■ AI
・AI のパネルから、AI のコーディングエージェントにプロジェクトのことを頼めます（ACP に対応したエージェントを拡張機能で追加。エージェントの利用には、それぞれのサービスのアカウントが必要です）

■ いっしょに編集
・同じファイルを複数の人で同時に編集、ブラウザから使える自分のサーバー

■ 見た目と拡張機能
・明るい・暗いテーマ、アイコンテーマ、表示の言語（日本語・英語）
・拡張機能の画面から、言語・テーマ・ツールを探して入れられます。拡張機能はサンドボックス（WASM）の中で動き、必要な権限を入れる前に確かめられます

Nucleus はオープンソースです（MIT または Apache-2.0）。ソースコード: https://github.com/sofia-gros/nucleus

### 短い説明（Short description）
Rust で作った、軽くて速いコードエディタ。言語サーバー・Git・デバッグ・タスク・AI のパネル・共同編集に対応し、拡張機能で自由に足せます。

### このバージョンの新機能（What's new in this version）
・タスク（tasks.json・Ctrl+Shift+B でビルド・エラーを問題の一覧へ）
・Git のブランチの切り替えと作成
・マージの衝突を解く画面、行ごとの Blame
・CodeLens、呼び出しと型の階層、インレイヒント、引数のヒント
・パンくずリスト、スティッキースクロール、集中モード、左右の差分
・Microsoft Store から入れられるようになりました

### 製品の機能（Product features、1 行ずつ）
- 起動も入力も速いネイティブのエディタ（Rust 製）
- 言語サーバーによる補完・定義へ移動・名前の変更・エラー表示
- 25 の言語の拡張機能（Rust・Python・Go・TypeScript・Java など）
- Git: 差分・コミット・Blame・衝突の解決・ブランチ
- ターミナル・デバッグ・テスト・タスク
- AI のコーディングエージェントのパネル
- 複数の人での同時編集
- テーマ・アイコンテーマ・日本語と英語の画面
- サンドボックスで動く拡張機能

### 検索キーワード（Search terms）
コードエディタ / プログラミング / テキストエディタ / Rust / 開発ツール / IDE / Git

### 画面写真の説明（Screenshot captions）
1. `1-editor.png`: 言語サーバーによる型のヒントと、行ごとの Blame
2. `2-command-palette.png`: すべての操作をコマンドパレットから
3. `3-extensions.png`: 言語・テーマ・ツールを拡張機能で
4. `4-settings.png`: 設定は画面からも JSON からも

### 著作権と商標の情報（Copyright and trademark info）
© 2026 Nucleus contributors

### 追加のライセンス条項（Additional license terms）
MIT License または Apache License 2.0 — https://github.com/sofia-gros/nucleus

---

## English (en-US)

### Product name
Nucleus

### Description

Nucleus is a lightweight, fast code editor built with Rust. It starts quickly, stays responsive while you type, and grows with extensions.

EDITING
• Multiple cursors, column selection, move and sort lines, auto-closing brackets, folding
• Expand / shrink selection, cursor history, bookmarks
• Format on save, EditorConfig, local history (restore any saved version)

LANGUAGE FEATURES (language servers)
• Completion, hover, go to definition, references, rename, errors and warnings, code actions
• Signature help, inlay hints, CodeLens, semantic highlighting
• 25 languages via extensions, including Rust, Python, Go, JavaScript / TypeScript, Java, C / C++ and C#

SEARCH AND NAVIGATION
• Go to file, command palette, project-wide search and replace (regex)
• Breadcrumbs, sticky scroll, go to symbol

GIT
• Changes, staging, commit, push, diffs and per-line blame
• Merge conflict resolution, switch and create branches

RUN, DEBUG AND TEST
• Integrated terminal, debugger (DAP) and test explorer
• Tasks (tasks.json, Ctrl+Shift+B to build, compiler errors go to the Problems list)

AI
• Ask AI coding agents about your project from the AI panel (agents that speak ACP are added as extensions; each agent needs an account with its own service)

COLLABORATION
• Edit the same files together in real time, or host your own server and work from a browser

LOOK AND FEEL
• Light and dark themes, icon themes, English and Japanese UI
• Browse and install languages, themes and tools from the Extensions view. Extensions run in a WebAssembly sandbox, and you review the permissions they ask for before installing

Nucleus is open source (MIT or Apache-2.0). Source code: https://github.com/sofia-gros/nucleus

### Short description
A lightweight, fast code editor built with Rust, with language servers, Git, debugging, tasks, an AI panel and real-time collaboration — extend it any way you like.

### What's new in this version
• Tasks (tasks.json, Ctrl+Shift+B to build, compiler errors in the Problems list)
• Switch and create Git branches
• Merge conflict resolution and per-line blame
• CodeLens, call and type hierarchy, inlay hints, signature help
• Breadcrumbs, sticky scroll, zen mode and side-by-side diffs
• Now available from the Microsoft Store

### Product features (one per line)
- Native, fast editor written in Rust
- Completion, go to definition, rename and diagnostics from language servers
- 25 language extensions (Rust, Python, Go, TypeScript, Java and more)
- Git: diffs, commits, blame, conflict resolution and branches
- Terminal, debugger, test explorer and tasks
- AI coding agent panel
- Real-time collaborative editing
- Themes, icon themes, English and Japanese UI
- Sandboxed extensions

### Search terms
code editor / programming / text editor / Rust / developer tools / IDE / Git

### Screenshot captions
1. `1-editor.png`: Type hints from the language server and per-line blame
2. `2-command-palette.png`: Every action is one search away in the command palette
3. `3-extensions.png`: Add languages, themes and tools with extensions
4. `4-settings.png`: Change settings in the UI or in JSON

### Copyright and trademark info
© 2026 Nucleus contributors

### Additional license terms
MIT License or Apache License 2.0 — https://github.com/sofia-gros/nucleus
