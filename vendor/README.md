# vendor

gpui-kit 0.11.0 の部品のうち 2 つを、ここに取り込んで手直ししている（ルートの `Cargo.toml` の `[patch.crates-io]`）。
手直しはどれも小さく、`Nucleus:` で始まるコメントを付けてある（`grep -rn "Nucleus" vendor` で探せる）。
gpui-kit を上げるときは、新しい版を取り込み直して、下の手直しを入れ直す。

## gpui-base 0.11.0

- `src/input/editor/indent.rs`: ルーラー（`layout_rulers`、`set_rulers`）と、カーソルを足すキーの切り替え
  （`set_multi_cursor_with_ctrl`）。設定の `editor.rulers` と `editor.multi_cursor_modifier`。
- `src/input/base/state.rs`: 上の 2 つの状態（`rulers`、`multi_cursor_with_ctrl`）と、マウスを押したときの
  Alt と Ctrl/Cmd の入れ替え（`on_mouse_down` の始め）。
- `src/input/base/element.rs`: ルーラーを描く（インデントの線のすぐ後）。

## gpui-component 0.11.0

- `src/input/gutter_style.rs`: 行番号の相対表示（`with_relative_line_numbers`）。設定の `editor.relative_line_numbers`。

（追加）gpui-base の `src/input/editor/indent.rs`: 構文の色（`syntax_styles`）と既定の文字色（`foreground`）を
外から読めるようにした。拡張機能の API `editor-lines`（MiniMap の文字表示）に使う。

（追加）共同開発の同時編集: gpui-base の `src/input/base/state.rs` に `apply_remote_edits`（ほかの人の編集を、
カーソルを保ったまま・元に戻すの履歴に残さずに入れる）と `InputEditsEvent::is_remote`、
`src/input/base/undo_manager.rs` に `rebase_for_remote`（履歴をほかの人の編集の分だけずらす。重なったところより古い履歴は捨てる）。

（追加）ほかの人のカーソル: `src/input/base/state.rs` の `set_remote_carets`（位置・色・名前）と、
`src/input/base/element.rs` の `layout_remote_carets`（色の縦線と、上に名前の札。いちばん上の行では下に）。

（追加）未保存のタブの ×: gpui-base の `src/dock/panel.rs` に `Panel::request_close`（false を返すと閉じない。
保存するかを聞いてから、パネルの側で閉じる）。gpui-component の `src/dock/tab_panel.rs` の × がそれを先に聞き、
`src/dock/panel.rs` の `PanelHandle` がそれを渡す。

（追加）gpui-component の `src/kbd.rs`: 2 つ以上のキーを続けて押す割り当て（`ctrl-k s`）を、全部のキーで表示する
（いままでは最初の `Ctrl+K` だけだった）。

（追加）タブの右クリックメニュー: gpui-component の `src/dock/tab_panel.rs` に `TabMenu`（グローバル。アプリがメニューを
組み立てる関数を置く）と `TabMenuTarget`（右クリックされたタブとその集まり）。タブの帯を包んで、右クリックされたタブを覚える。

（追加）gpui-component の `src/tab/tab_bar.rs` の `offset_revealing`: いちばん後ろのタブを押したとき、帯の端まで
送らず、そのタブの右端まで見せるだけにした。広がるタブ（サイドバーの Project・Search）で、押すたびに帯が
後ろの余白の分（12px）ずれていた。

（追加）スニペット: gpui-base の `src/input/editor/lsp/snippet.rs`（`$1`・`${1:名前}`・`${1|a,b|}`・`$0`・変数を外し、インデントを
そろえ、最初に打つところを返す）と、`src/input/editor/lsp/overlay.rs` の `insert_completion` で、`InsertTextFormat::SNIPPET` の候補を
それで展開して、最初のところを選ぶ。

（追加）デバッグのブレークポイントの列: gpui-base の `src/input/base/state.rs` に `set_breakpoint_gutter`（行番号の左に
丸の列を出す）・`set_breakpoint_marks`（行・色・薄く描くか）と `GutterClickEvent`（列を押した行）。`src/input/base/element.rs`
の `layout_breakpoints` が丸を描き、列の上の押下を先に受け取る。gpui-component の `src/input/mod.rs` で
`GutterClickEvent` も外へ出す。

（追加）空白の印・インデントの色・括弧の色: gpui-base の `src/input/base/state.rs` に `WhitespaceMode`（VS Code の
`renderWhitespace` と同じ 5 つ、`set_whitespace_mode`）、`IndentStyle`（縦線の色・カーソルのあるブロックの線の色・段ごとの色・
塗るか、`set_indent_style`）、`set_bracket_colors`。`src/input/editor/display_map/text_wrapper.rs` の `whitespace_marks` が
モードに合う空白だけを選ぶ。`src/input/editor/indent.rs` の `layout_indent_guides` は線と塗りを返し（空行は前後の少ない方の段）、
`active_guide` がカーソルのあるブロックを探す。`src/input/editor/highlighting.rs` の `brackets`（既定は空）を
gpui-component の `src/highlighter/input_adapter.rs` が tree-sitter の木から実装し（括弧と深さ）、`src/input/base/element.rs` の
`highlight_lines` がその色を重ねる。

（追加）gpui-base の `src/input/base/state.rs`: Linux の Alt+Shift+←/→（単語単位の選択）を外して macOS だけにした。
Linux でも VS Code と同じく、選択を広げる/狭めるに使う（単語単位の選択は Ctrl+Shift+←/→ でできる）。

（追加）gpui-base: `src/input/base/state.rs` に `selected_ranges`（複数のカーソルの選択をすべて返す）。
`src/input/editor/mod.rs` に `EditorState::refresh_lsp`（編集を待たずに色の見本と意味の色分けを取り直す。言語サーバーに
つながった直後に使う）。

（追加）行の終わりの注釈: gpui-base の `src/input/base/state.rs` に `LineAnnotation`（行・文字・色・斜体）と
`set_line_annotations`。`src/input/base/element.rs` の `layout_line_annotations` が prepaint で文字を整え、paint で
各行の最後の文字の右に描く（同じ行に複数あれば並べる）。gpui-component の `src/input/mod.rs` で `LineAnnotation` も外へ出す。

（追加）スティッキースクロール: gpui-base の `src/input/base/state.rs` に `top_buffer_line`（画面の一番上に見えている
ファイルの行。折り返しや折りたたみを考えた表示の行から求める）。
