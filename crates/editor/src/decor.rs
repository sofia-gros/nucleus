//! インデントの縦線の色と、段ごとの色（Rainbow Indent）・括弧の色（Rainbow Brackets）。
//! 色はテーマと拡張機能の宣言から Workspace が決めて、ここ（グローバル）に置く。エディタは描くだけ。

use gpui_kit::{Global, Hsla, component::input::IndentStyle};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorDecor {
    pub indent: IndentStyle,
    /// 括弧の深さごとの色（空なら色を付けない）。
    pub brackets: Vec<Hsla>,
}

impl Global for EditorDecor {}
