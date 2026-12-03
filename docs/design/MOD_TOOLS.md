# Mod 開発の道具の設計（画像ビューア・Horizon / Sunrise）

VS Code と Atom（と Android Studio）のやり方に合わせて、どこに何を置くか、どう動かすかを決める。
Muse の作ったものは使わない。

## 1. 置き場所の決まり

VS Code と Atom に共通する考え方:

| 場所 | 置くもの | 置かないもの |
|---|---|---|
| エディタのタブ（中央） | 「1 つのものを開いて見る・作る」画面。ファイル（テキスト・画像・GUI の配置）と、フォームの画面（Welcome・設定・テンプレートの作成） | 一覧や道具箱だけのもの |
| 左のサイドバー | ワークスペース全体をたどる一覧（ファイルの木・検索・Git・拡張機能） | 1 つのファイルのための道具、フォーム |
| 下のパネル | 動かしたものの結果（ターミナル・出力・問題） | 編集の画面 |
| ステータスバー | いま開いているものの小さな情報（画像の大きさ・倍率、選んでいる起動の構成） | 操作の画面 |
| タイトルバー | 実行の構成を選んで動かすボタン（JetBrains や VS Code の「実行」と同じ） | — |

1 つのファイルのための道具（GUI エディタの部品パレットや部品の階層）は、サイドバーではなくそのファイルのタブの中に置く。
Android Studio の Layout Editor と同じ。

## 2. 画像ビューア（単体の標準拡張機能）

Git・Word Tools と同じく標準で入れる。Horizon/Sunrise の拡張機能には頼らない。
VS Code の画像プレビュー（Custom Editor）と Atom の image-view にならう。

- **開き方**: ファイルの木やクイックオープンで画像（png・jpg・gif・webp・bmp・ico・svg）を開くと、エディタのタブで開く。
  テキストとしては開かない（「テキストとして開く」は右クリックから）。
- **タブの中**:
  - 真ん中に画像。透明なところは市松模様。
  - 上の細い道具の帯: 倍率（全体を表示・1:1・拡大・縮小）、ピクセルの格子の表示、背景（市松・黒・白）。
  - 拡大はドット絵のために最も近い色で引き伸ばす（ぼかさない）。整数倍に合わせる。
  - ホイール＋Ctrl で拡大・縮小、ドラッグで動かす。
- **ステータスバー**: 画像の大きさ（例: 16×16）、ファイルの大きさ、倍率、マウスの下の座標と色（`#rrggbbaa`）。
  色をクリックするとコピー。
- **Minecraft 向け（ある時だけ出す）**: 同じ名前の `.png.mcmeta` があればアニメーションを再生する（コマ送りも）。
  16×16 などの単位の格子（テクスチャの切り出しの確認）。
- 外で書き換えられたら読み直す。

## 3. Horizon / Sunrise の拡張機能

1 つの拡張機能「Horizon / Sunrise Mod Tools」にする。PlutoLib はその中で扱う（PlutoLib は Horizon だけのライブラリ）。

### 3.1 前提（調べたこと）

- Sunrise の Mod は `sunrise-mod.toml`、Horizon の Mod は `horizon-mod.toml` を持つ。どちらも `assets/<id>/`・`data/<id>/` の
  データの Mod（コードなし）と、Rust のコードの Mod（native）がある。
- 道具はどちらも `cargo sunrise-mod` / `cargo horizon-mod`（`new`・`build`・`run`・`check`）。パッケージは `.smod` / `.hmod`。
- Sunrise の SDK は、プロジェクトの `.sunrise/sdk/` に**実際の Rust のクレート**として置かれる。API の一覧は SDK の
  `surface.json`（hook・型・関数・説明文。版ごとに機械が作るもの）。版の切り替えは `cargo sunrise-mod pin`。
- PlutoLib は **Horizon だけ**の、Fabric API の形のライブラリ（「The Fabric API of Horizon」）。Horizon のコードの Mod の
  `horizon-mixin.toml` の `[dependencies]` に `pluto_lib = "^0.1"` と書いて使う。Sunrise では使えない。

### 3.2 予測入力（SDK を動的に読む）

手で書いた API の一覧は持たない。いつも、そのプロジェクトが使っている SDK から読む。

| どこ | 何で出すか |
|---|---|
| Rust のコード（関数・型・メソッド・引数の説明・ホバー） | **rust-analyzer**（Rust の言語拡張機能）。プロジェクトの `Cargo.toml` が `.sunrise/sdk/`（Horizon は PlutoLib）を指しているので、rust-analyzer がその版の実物を読む。版を切り替えれば自動でそれに変わる。拡張機能が二重に作ることはしない |
| hook（`#[sunrise_mod]` で受けるもの）を探して入れる | SDK の `surface.json` を読む。コマンドパレットの「hook を探す」で、名前・説明・NeoForge/Fabric での名前から探し、選ぶと受け取る関数のひな形を入れる |
| `sunrise-mod.toml` / `horizon-mod.toml` | キーの候補と説明、値の検査（`cargo ○○-mod check` の結果を問題パネルへ） |
| データの JSON（ブロック・アイテム・レシピ・モデル・ルートテーブル・タグ） | ID の候補: プロジェクトの `assets/`・`data/` にあるもの＋SDK（ビルドのデータ）にあるバニラのもの。テクスチャやモデルのパスの候補と、無いものへの警告。翻訳キーの抜け |

### 3.3 プロジェクトの作成（エディタのタブ）

Welcome の画面と同じく、**エディタのタブ**に開くフォーム。入口: Welcome の「新しい Mod」、File の「新しい Mod プロジェクト」、
コマンドパレット。

作るのは道具（`cargo sunrise-mod new` / `cargo horizon-mod new`）に任せる。ひな形を拡張機能が持たないので、SDK の版が
変わっても拡張機能を直す必要がない。フォームは道具の選択肢を分かりやすくするもの。

フォームの項目（上から順に、決めると次が決まる）:

1. **遊ぶ場所**: Sunrise・Horizon。カードを選ぶ形
2. **種類**: データの Mod（コードなし。ブロック・アイテム・レシピ）・コードの Mod（Rust）
3. **名前**（表示名）と **Mod ID**（名前から自動で作る。`[a-z0-9_]`、64 文字まで。その場で検査）
4. **場所**: 親のフォルダ（選ぶボタン）。作られるフォルダのパスをその下に表示
5. コードの Mod のとき: **Sunrise のビルド**（既定は最新の Nightly）、Horizon は **PlutoLib を使う**かどうか
6. 作者・説明（任意）

右側（狭いときは下）に「作られるもの」の木を出す（`cargo ○○-mod new` が作る形）。
「作成」を押すと、下のパネルのターミナルで道具を動かし（何が起きているか見える）、終わったらそのフォルダを開く。
道具が入っていなければ、入れるコマンドを示して、押せば入れる。

### 3.4 ビルドと起動

- **タイトルバー**に起動の構成を選ぶ箱と ▶（実行）を置く（JetBrains・VS Code の「実行とデバッグ」と同じ）。
  構成はプロジェクトの遊ぶ場所と種類で決まる（Sunrise のコードの Mod は run・check・build、データの Mod は check・build、
  Horizon のデータの Mod は run・build・check、Horizon のコードの Mod は `horizon-launcher native-build`）。
- 構成は `.nucleus/launch.json`（VS Code の `launch.json` と同じ考え）。⚙ で、エディタのタブにフォームを開く
  （ゲームの場所・準備した resources・追加の引数・`--with` するもの）。
- ビルドの出力は**下のパネルの「出力」**に、エラーはファイルと行に飛べる形で**問題パネル**に出す。
- 本体（ゲーム）はビルドしない。道具が使う配布物を使う（`run` は Mod だけをビルドしてゲームに入れて起動する）。

### 3.5 GUI エディタ（Android Studio の Layout Editor のように）

GUI の配置のファイル（`*.screen.json`）を開くと、**エディタのタブ**で開く。サイドバーやターミナルの横には置かない。

```
┌ 道具の帯: [デザイン | 分割 | コード]  GUI の倍率  格子  [プレビュー ▶]  [コードを作る] ┐
├──────────┬──────────────────────────────┬──────────────┤
│ 部品      │                              │ 属性          │
│ ・スロット │        キャンバス              │  位置・大きさ   │
│ ・ボタン   │   （画面の枠と薄い格子だけ）      │  テクスチャ     │
│ ・文字     │                              │  番号・種類     │
│ ・画像     │                              │  表示の条件     │
│ ・ゲージ   │                              │              │
├──────────┤                              │              │
│ 部品の木   │                              │              │
└──────────┴──────────────────────────────┴──────────────┘
```

- **デザイン / 分割 / コード**（Android Studio と同じ）: 分割はキャンバスと JSON を並べ、片方を直すともう片方も変わる。
- 部品: 背景（9 スライス）、スロット（1 つずつ。並べて増やすのは補助）、ボタン（通常・ホバー・押下）、文字（翻訳キーか直書き）、
  画像（切り出し）、ゲージ（矢印・エネルギー・タンク）、文字の入力、スクロール、タブ。
- 操作: ドラッグで置く・動かす・大きさを変える、複数選択、整列・等間隔、コピーと貼り付け、まとめる、重なり順、元に戻す。
- 保存は宣言のデータ（`*.screen.json`）。テキストなので Git で差分が見える。
- **プレビュー**: 同じタブで切り替える。スロットのホバー・ツールチップ・クリックで掴む/置く・右クリックで半分・Shift でまとめて動かす、
  ボタンの見た目の変化、文字の入力が動く。ダミーのアイテムを置ける。
- **コードを作る**（押したときだけ）: Horizon のメニューの型（`data/<id>/horizon/menu/<name>.json`）と、
  画面の Rust のコード（Sunrise の `mod_api::client::widgets`、Horizon の native の画面）を書き出す。書き出す先は聞く。

### 3.6 作ったもの（実装のメモ）

- ソースは `extensions-src/mod-tools`、配る形は `package/`（`build.sh` で WASM を作る）。組み込みではない。
- 起動の設定は `.nucleus/mod-tools.json`（`launch.json` ではなく、決まった項目だけ）。タイトルバーの構成の一覧の最後の「Run Settings…」でタブのフォームを開く。
- 速く起動するために調べたこと（2026-12-03、Horizon と Sunrise のソースとドキュメント）:
  - Horizon のコードの Mod: `native-build` はビルドの前に「Up to date（何もしない）・Incremental（変わったクレートだけ）・First build（全部、数分）」を決める。`--profile dev` は `horizon-client` だけを opt-level 0 にし、Mod の変更の再ビルドが約 6 倍速い（ゲームは最大 2 倍遅い）。`performance` とキャッシュを分け合う。`native-build <フォルダ>` はそのフォルダの Mod だけでビルドし、インスタンスに入れた Mod は使わないので、依存（PlutoLib）は隣に並べて渡す。ローカルのフォルダをインスタンスに入れるコマンドは無い。
  - `horizon-launcher play --world <W> [--creative]` はタイトル画面を飛ばしてワールドを開く（無ければ作る）。`--arg` でゲームに引数。
  - Horizon のデータの Mod: `cargo horizon-mod run` は `horizon-client --dev-mod <.hmod>`、`--` の後ろはゲームへ。
  - Sunrise: `build`・`run` は Mod だけを SDK の作り済みのゲームに対してコンパイルする（SDK はユーザーごとのキャッシュ）。`run` は `--resources` が要る。ワールドとログは `target/sunrise-mod/run/` に残る。`--` の後ろの `--world W --creative` で直接ワールドへ。依存は `--with`。
- PlutoLib は手で書いた一覧を持たず、リリースの `pluto-lib.hnmod`（中に `mixins/pluto_lib/api/src/` の Rust）から読む（ランチャーが依存を Cargo に足すのはビルドのときだけなので、rust-analyzer には見えない）。
- `*.screen.json` の形:

```json
{
  "format": 1, "name": "machine", "width": 176, "height": 166,
  "title": "gui.greeter.machine", "background": "default",
  "widgets": [
    { "id": "input", "type": "slot", "x": 55, "y": 16, "slot": 0 },
    { "id": "output", "type": "slot", "x": 115, "y": 34, "slot": 2, "role": "result" },
    { "id": "arrow", "type": "progress", "x": 79, "y": 34, "width": 24, "height": 17,
      "texture": "greeter:gui/arrow", "data": 0, "max_data": 1, "direction": "right" },
    { "id": "inventory", "type": "player_inventory", "x": 7, "y": 83 }
  ]
}
```

  部品の種類は `slot`・`player_inventory`・`label`・`button`・`image`・`progress`・`text_field`。
- 書き出すもの: Horizon は `data/<id>/horizon/menu/<name>.json`（`slots`・`data_slots`・`results`）、コードの Mod なら
  API のクレートの `src/screens/<name>.rs`（位置の定数）。Sunrise のコードの Mod は `src/screens/<name>.rs`
  （`mount` でボタンと入力欄を置き、`draw` で板とスロットの枠を描く）。
- 本体に足したもの（API 1.6.0）: `list-dir`、`ui.pane`、選ばれたフォルダの読み書き、拡張機能のタブへの Ctrl+S、`granted-folders`（選ばれたフォルダを覚える）、`fetch`（HTTPS で取る）。

## 4. 本体（拡張機能 API）に足すもの

いまの拡張機能 API（ui@1）は、サイドバー・下・右・エディタの横にしか画面を出せない。上のことに足りないもの:

| 足すもの | 使うところ | VS Code での名前 |
|---|---|---|
| エディタのタブに拡張機能の画面を開く | 作成のフォーム・起動の構成の設定 | Webview Panel |
| ある種類のファイルを拡張機能の画面で開く（`contributes.customEditors`） | 画像ビューア・GUI エディタ | Custom Editor |
| 画像を描く部品（ファイルのパス・倍率・ぼかさない） | 画像ビューア・GUI エディタ | — |
| バイナリのファイルを読む | 画像の色を読む | `workspace.fs.readFile` |
| フォームの部品（選ぶ箱・チェック・カード・入力の下のエラー表示） | 作成のフォーム | — |
| ステータスバーの項目 | 画像の大きさ・倍率・色 | StatusBarItem |
| 補完・ホバーを出す | マニフェスト・データの JSON | CompletionItemProvider・HoverProvider |
| 問題パネルに出す | 参照の検査・`check` の結果 | DiagnosticCollection |
| 長く動くコマンドを、出力を流しながら動かす | ビルド・起動 | Task・OutputChannel |
| タイトルバーの実行の構成 | ビルドと起動 | Run and Debug |

## 5. 作る順番

1. 本体: エディタのタブの画面・Custom Editor・画像の部品・バイナリの読み込み・ステータスバー
2. 画像ビューア（1 だけで作れる）
3. 本体: フォームの部品・補完とホバー・問題パネル・出力を流すコマンド・タイトルバーの実行
4. Horizon / Sunrise: 作成のフォーム → ビルドと起動 → 予測入力（hook を探す・マニフェスト・データ）
5. GUI エディタ: 配置の編集 → 分割とコード → プレビュー → コードを作る
