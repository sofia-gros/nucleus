# Nucleus の使い方

## 入れる

[Releases](https://github.com/sofia-gros/nucleus/releases) から、使う OS の配布物を取ってきて展開します。

- **Windows**: `nucleus-windows-x86_64.zip` を展開して `nucleus.exe` を開く。署名がないので、SmartScreen の警告が出たら
  「詳細情報」→「実行」
- **macOS**: `nucleus-macos-universal.zip` を展開して `Nucleus.app` を開く。初回は右クリック →「開く」
- **Linux**: `nucleus-linux-x86_64.tar.gz` を展開して `nucleus` を動かす

新しい版が出ると、タイトルバーに更新のボタンが出ます。押すと入れ替わり、再起動すると新しい版になります。

## よく使う操作

| 操作 | キー |
|---|---|
| フォルダを開く | Ctrl+O |
| コマンドパレット | Ctrl+Shift+P または F1 |
| ファイルを探して開く | Ctrl+P |
| プロジェクト全体を検索 | Ctrl+Shift+F |
| 保存 / 名前を付けて保存 / すべて保存 / タブを閉じる | Ctrl+S / Ctrl+Shift+S / Ctrl+K S / Ctrl+W |
| ターミナルの表示・非表示 / 新しいターミナル | Ctrl+`（日本語キーボードでは Ctrl+@ も）/ Ctrl+Shift+` |
| 左・下・右のパネル | Ctrl+B / Ctrl+J / Ctrl+Alt+B |
| 設定 | Ctrl+, |
| 拡張機能 | Ctrl+Shift+X |
| ビルドタスクの実行（ほかのタスクはパレットの「タスクの実行」） | Ctrl+Shift+B |
| 次の同じ言葉も選ぶ / すべて選ぶ | Ctrl+D / Ctrl+Shift+L |
| 定義へ移動 | F12 |
| 行へ移動 | Ctrl+G |
| 名前の変更 / 使われている場所 | F2 / Shift+F12 |
| 次の問題 / 前の問題 | F8 / Shift+F8 |
| 折り返しの切り替え | Alt+Z |
| プレビュー（Markdown は Markdown の拡張機能を入れたとき） | Ctrl+Shift+V |
| 行コメントの切り替え | Ctrl+/ |
| 行を上下に移動 / 複製 / 削除 | Alt+↑↓ / Ctrl+Shift+D / Ctrl+Shift+K |
| 文字を大きく / 小さく / 元に戻す | Ctrl+= / Ctrl+- / Ctrl+0 |
| 閉じたタブを開き直す / すべてのタブを閉じる | Ctrl+Shift+T / Ctrl+K Ctrl+W |
| 次のタブ / 前のタブ | Ctrl+Tab / Ctrl+Shift+Tab |
| AI パネル | Ctrl+Alt+I |
| 対応する括弧へ移動 | Ctrl+Shift+\\ |
| 選択を広げる / 狭める | Shift+Alt+→ / Shift+Alt+← |
| 戻る / 進む（カーソルの履歴） | Alt+← / Alt+→ |
| ブックマークの切り替え / 次 / 前 | Ctrl+Alt+K / Ctrl+Alt+L / Ctrl+Alt+J |
| 引数のヒントを表示（`(` や `,` を打っても出る） | Ctrl+Shift+Space |
| 呼び出し元を表示 | Shift+Alt+H |
| 集中モード（サイドバー・パネルを隠して全画面） | Ctrl+K Z |
| 矩形選択 | Shift+Alt+ドラッグ |

キーの割り当ては、コマンドパレットの「キーの割り当てを開く」で開く `keybindings.json` で変えられます。

macOS では Ctrl の代わりに Cmd です。

## 設定

設定の画面（Ctrl+,）で変えると、すぐに反映されます。画面にない項目は「JSON で開く」から `settings.json` に書きます。
フォルダの中の `.nucleus/settings.json` は、そのフォルダだけの設定です。言語ごとの設定は `"[rust]": { … }` のように書きます。

## 拡張機能

拡張機能の画面（Ctrl+Shift+X）の「探す」から入れられます。入れた拡張機能は、止めたり消したりできます。

### AI パネル（1.3.0 から）

Ctrl+Alt+I で右のサイドバーに AI パネルが開きます。使う AI は拡張機能で入れます（拡張機能の画面の「AI」:
Claude Code・Gemini CLI・Codex）。どれも Node.js が要ります。

1. 拡張機能を入れ、フォルダを開いて、AI パネルの上で AI を選ぶ。
2. 下の欄に頼むことを書いて Enter（改行は Shift+Enter）。止めるときは ■ のボタン。
3. ログインがまだなら、パネルのログインのボタンを押すか、出てくるコマンドをターミナルで打ってから「もう一度」。

AI が変更の許可を求めたら、パネルのボタンで選びます。上のモードで、毎回聞くか任せるかを切り替えられます。
新しい会話は右上のボタンです。

### 言語の拡張機能（1.2.0 から）

色付けはエディタに入っています（Rust・TOML・YAML・JSON・Markdown・JavaScript・TypeScript・Python・Go・C・C++・CSS・HTML・
Java・Kotlin・C#・Lua・PHP・Ruby・SQL・PowerShell・ini・Makefile・CMake・diff・シェル）。言語の拡張機能は、言語サーバー
（エラー・補完・定義へ移動など）の起動の仕方とスニペットを足します。言語サーバーは別に入れて、PATH に置いてください。

| 拡張機能 | 言語サーバー（入れ方の例） |
|---|---|
| Rust | `rust-analyzer`（`rustup component add rust-analyzer`） |
| YAML | `yaml-language-server`（`npm i -g yaml-language-server`） |
| TOML | `taplo`（`cargo install taplo-cli --locked`） |
| INI / Config | なし（スニペットだけ） |
| PowerShell | なし（スニペットだけ） |
| JavaScript / TypeScript | `typescript-language-server`（`npm i -g typescript-language-server typescript`） |
| Java | `jdtls`（`brew install jdtls` など。Java 21 以降） |
| HTML・CSS / SCSS・JSON | `vscode-html-language-server` ほか（`npm i -g vscode-langservers-extracted`） |
| Python | `pyright-langserver`（`npm i -g pyright`） |
| Go | `gopls`（`go install golang.org/x/tools/gopls@latest`） |
| C / C++ | `clangd`（LLVM） |
| Shell Script | `bash-language-server`（`npm i -g bash-language-server`） |
| Lua | `lua-language-server` |
| Markdown | `marksman` |

**スニペット**: 補完の一覧に「スニペット」の印で出ます。選ぶと、最初に打つところ（`${1:名前}` の名前）が選ばれた状態になり、
2 行目からは今の行のインデントにそろいます（Tab で次の場所へ移る機能はまだありません）。言語サーバーのスニペットも同じように入ります。

### Horizon / Sunrise の Mod を作る

「Horizon / Sunrise Mod Tools」を入れると、ようこその画面に「New Horizon / Sunrise mod」が出ます。

- **作る**: 遊ぶ場所と種類を選び、名前と場所を決めて「Create」。公式の道具（`cargo sunrise-mod` / `cargo horizon-mod`）が作り、終わるとそのフォルダが開きます。道具が入っていなければ、入れ方が出ます。
- **動かす**: タイトルバーの右で「Sunrise: Run」「Horizon: Build & Run」「Check」などを選んで ▶。出力は下の「出力」、エラーは「問題」に出ます。
  - 同じ一覧の「Run Settings…」で、▶ で開くワールド（タイトル画面を飛ばしてすぐ遊べる。既定は「Dev」のクリエイティブ）などを決めます。
  - Horizon のコードの Mod: 最初の一度だけゲーム全体をビルドします（数分）。そのあとは Mod が変えたところだけを再ビルドし、変えていなければすぐに起動します。ビルドの種類「Dev」（既定）は再ビルドが約 6 倍速い代わりにゲームが少し遅くなります。ビルドは選んだインスタンスで遊ぶものを置き換えるので、開発用のインスタンス（`horizon-launcher instance create "Mod Dev"`）を作って設定で選ぶのがおすすめです。
  - Sunrise のコードの Mod: Mod だけをコンパイルします（ゲームはビルドしません）。最初に、`sunrise-prepare --prepare --output <フォルダ>` で作ったリソースのフォルダを設定で選んでください。
- **PlutoLib を使う**（Horizon のコードの Mod）: 作成のフォームで「Use PlutoLib」を選ぶか、「Mod: Add PlutoLib Dependency」を実行すると、リリースページから対応した版を取ってきて、`horizon-mixin.toml` に書き、ゲームに入れます。「Mod: Find PlutoLib Event…」でイベントを探して入れられ、`pluto_lib::` の後ろで補完が出ます。
- **スニペット**: Sunrise は `sr-`（`sr-mod`・`sr-join`・`sr-command`・`sr-block` など）、Horizon は `hz-`（`hz-mod`・`hz-damage`、`horizon-mixin.toml` では `hz-injection`）、PlutoLib は `pl-`（`pl-mod`・`pl-join`・`pl-command`・`pl-loot` など）と打つと出ます。
- **hook を入れる**: `impl Hooks for …` の中で `fn ` と打つと候補が出ます。コマンドパレットの「Mod: Find Hook…」では説明や NeoForge・Fabric での名前でも探せます（先に一度 Check して SDK を取ってきてください）。
- **GUI を作る**: 「Mod: New GUI Layout…」で雛形を選ぶと `gui/<名前>.screen.json` ができ、GUI エディタで開きます。左の部品を押してから画面を押すと置けます。「Preview」で試し、「Generate code」でコードを書き出します。

まだ公開リポジトリに載せていない版を試すときは、`extensions-src/mod-tools/package` を、拡張機能のフォルダ（Linux は `~/.local/share/nucleus/extensions/nucleus.mod-tools`、Windows は `%APPDATA%\nucleus\extensions\nucleus.mod-tools`、macOS は `~/Library/Application Support/nucleus/extensions/nucleus.mod-tools`）に写して起動してください。

## ブラウザから使う（nucleus-server）

1. `nucleus-server-<OS>` を取ってきて展開する
2. `./start.sh 0.0.0.0 8443`（Windows は `start.cmd 0.0.0.0 8443`）。パスワードは環境変数 `NUCLEUS_PASSWORD`、
   なければ起動のたびに作って表示します
3. ブラウザで `https://<サーバーの IP>:8443/` を開き、パスワードでログインする

自分で作った証明書を使うので、初めは警告が出ます。起動したときに表示される指紋と同じなら進んでください。

### アプリから Web サーバーを公開する

`nucleus-server` を別に動かさなくても、アプリから同じことができます。共同開発の画面の「Web サーバーを公開」で、
ポートとパスワード（空なら自動で作ります）を決めて「起動する」。表示された「ブラウザで開く場所」を、同じ LAN の
ほかの PC やスマホのブラウザで開き、パスワードを入れると、このアプリと同じように使えます（すべての操作ができます）。入っている画面は一覧に出ます。公開したままアプリを閉じると、次に起動したときも同じポートとパスワードで自動で公開します（「止める」と自動では公開しません）。

## 共同開発

タイトルバーの人のボタン（またはコマンドパレットの「共同開発」）で画面を開きます。

### 公開する（自分のフォルダに入ってもらう）

1. フォルダを開いておく（入った人が触れるのは、このフォルダの中だけです）
2. 「外部に公開」で、待ち受ける場所とポートを決めて「公開する」
3. 表示された場所（0.0.0.0 なら、このマシンの IP アドレスに置き換えて）と、証明書の指紋を相手に伝える
4. 相手が来ると、名前と UUID が出ます。権限を選んで許すか、断ります

| 権限 | できること |
|---|---|
| 閲覧のみ | 見るだけ |
| 編集 | ファイルを書き換える・作る・消す |
| すべて | ターミナルやコマンドも動かす |

「次からも許す」にした人は、次からは確かめずに入れます。つながっている人は一覧から切れます。

### 入る（相手のフォルダに入る）

- **アプリから**: 共同開発の画面の「ほかの人のところへ入る」に、相手の場所と指紋を入れて「入る」。相手が許すと、
  新しいウィンドウが開きます
- **ブラウザから**: 相手の場所を開く

### 一緒に編集する

- 同じファイルを開くと、同時に編集できます。ほかの人のカーソルは、その人の色と名前で出ます
- ファイルの木の、ほかの人がいるファイルの名前の後ろに、その人の色の輪と頭文字が出ます（閉じたフォルダには、
  中にいる人の印）。3 人まで重ねて出し、マウスを乗せると全員の一覧が出ます
- 誰かが保存すると、同じ中身を開いているほかの人のタブも「保存済み」になります
- 元に戻す（Ctrl+Z）は、自分の編集だけを戻します

### つなぐ場所について

つなぐのは直接で、中継はありません。同じ LAN の中なら、そのまま入れます。インターネット越しに入ってもらうには、
ルーターで公開したポートを転送（ポート開放）してください。

## 困ったとき

- **落ちたときの未保存の変更**: 未保存の変更は、編集が止まって 2 秒たつとデータの置き場の `backups` に控えます。
  アプリが落ちても、次にそのファイルを開くと戻ります（まだ保存はしていない状態です）

- **記録（ログ）**: データの置き場の `logs/nucleus.log` に書いています（Windows は `%APPDATA%\nucleus\logs`、
  macOS は `~/Library/Application Support/nucleus/logs`、Linux は `~/.local/share/nucleus/logs`）。
  前回の分は `nucleus.old.log` です（`nucleus-server` は `nucleus-server.log`）。不具合を知らせるときに添えてください

- **ブラウザ版が映らない**: WebGPU のないブラウザでは自動で WebGL にします。それでも映らなければ、場所の後ろに
  `?webgl` を付けてください
- **Windows でターミナルが開かない**: 共同開発で入っているときは、「すべて」を許されていないとターミナルは使えません
- **入れない**: 指紋が合っているか、相手が公開中か、ポートが開いているかを確かめてください
