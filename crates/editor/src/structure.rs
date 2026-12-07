//! ファイルの組み立て（記号）を使う画面: パンくずリスト（エディタの上に「ファイル › 関数」）と
//! スティッキースクロール（いま見ている関数やクラスの頭の行を、エディタの上に貼り付けておく）。
//!
//! 記号は Workspace が言語サーバーやアウトラインの宣言から作って [`EditorPanel::set_outline`] で渡す。

use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use theme::{Token, TokenColors as _};

use crate::EditorPanel;

/// プロジェクトのフォルダ（Workspace が置く。パンくずのパスを短くする）。
pub struct ProjectRoot(pub std::path::PathBuf);

impl gpui_kit::Global for ProjectRoot {}

/// スティッキースクロールで貼り付ける行の数の上限。
const MAX_STICKY: usize = 3;

/// 1 つの記号（0 から数える行）。
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineSymbol {
    pub name: String,
    pub depth: usize,
    /// 名前のある位置（移動先）。
    pub line: u32,
    pub character: u32,
    /// 記号の範囲の始まりと終わりの行。
    pub start_line: u32,
    pub end_line: u32,
}

#[derive(Default)]
pub(crate) struct Structure {
    symbols: Vec<OutlineSymbol>,
    /// 最後に描いたときの、画面の一番上の行（変わったら描き直す）。
    top_line: Option<usize>,
}

/// `line` を含む記号を、外から内の順に（並びは記号の出てくる順＝先に外側が来る）。
pub(crate) fn chain_at(symbols: &[OutlineSymbol], line: u32) -> Vec<&OutlineSymbol> {
    let mut chain: Vec<&OutlineSymbol> = Vec::new();
    for s in symbols {
        if s.start_line <= line && line <= s.end_line {
            // 深さが同じか浅いものは、もう閉じた兄弟なので外す。
            while chain.last().is_some_and(|c| c.depth >= s.depth) {
                chain.pop();
            }
            chain.push(s);
        }
    }
    chain
}

/// 画面の一番上が `top` のとき貼り付ける記号: 上で始まり、まだ終わっていない、2 行以上のもの。
pub(crate) fn sticky_at(symbols: &[OutlineSymbol], top: u32) -> Vec<&OutlineSymbol> {
    let mut out: Vec<&OutlineSymbol> = Vec::new();
    for s in chain_at(symbols, top) {
        // 貼り付けた行のぶん、その下も隠れるので、そのぶん先の行で見る。
        let covered = top + out.len() as u32;
        if s.start_line < covered && s.end_line > covered && s.end_line > s.start_line {
            out.push(s);
        }
        if out.len() == MAX_STICKY {
            break;
        }
    }
    out
}

impl EditorPanel {
    /// ファイルの記号を置き換える（Workspace が呼ぶ）。
    pub fn set_outline(&mut self, symbols: Vec<OutlineSymbol>, cx: &mut Context<Self>) {
        if self.structure.symbols != symbols {
            self.structure.symbols = symbols;
            cx.notify();
        }
    }

    /// エディタの状態が変わったときに呼ぶ。スクロールで一番上の行が変わったら描き直す。
    pub(crate) fn structure_on_update(&mut self, cx: &mut Context<Self>) {
        if !self.editor_settings(cx).sticky_scroll {
            return;
        }
        let top = self.state.read(cx).top_buffer_line();
        if top != self.structure.top_line {
            self.structure.top_line = top;
            cx.notify();
        }
    }

    /// エディタの上のパンくずリスト: プロジェクトの中のパス › カーソルを含む記号。
    pub(crate) fn render_breadcrumbs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.editor_settings(cx).breadcrumbs {
            return None;
        }
        let muted = cx.token(Token::MutedForeground);
        let fg = cx.token(Token::Foreground);
        let hover = cx.token(Token::ListHoverBackground);
        let separator = || div().px_1().text_color(muted).child("›");
        let shown = self.breadcrumb_path(cx);
        let mut bar = div()
            .id("breadcrumbs")
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .h(px(24.))
            .px_3()
            .overflow_x_scroll()
            .text_xs()
            .text_color(muted)
            .bg(cx.token(Token::HighlightEditorBackground));
        let parts: Vec<String> = shown
            .split(['/', '\\'])
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect();
        let last = parts.len().saturating_sub(1);
        for (i, part) in parts.into_iter().enumerate() {
            if i > 0 {
                bar = bar.child(separator());
            }
            bar = bar.child(div().flex_none().when_last(i == last, fg).child(part));
        }
        let line = self.cursor(cx).line;
        for (i, s) in chain_at(&self.structure.symbols, line).into_iter().enumerate() {
            let target = lsp_types::Position::new(s.line, s.character);
            bar = bar.child(separator()).child(
                div()
                    .id(("crumb", i))
                    .flex_none()
                    .px_1()
                    .rounded_sm()
                    .text_color(fg)
                    .hover(move |d| d.bg(hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| this.go_to(target, window, cx)))
                    .child(s.name.clone()),
            );
        }
        Some(bar.into_any_element())
    }

    /// プロジェクトの中のパス（Workspace が教える。なければファイル名）。
    fn breadcrumb_path(&self, cx: &App) -> String {
        cx.try_global::<crate::ProjectRoot>()
            .and_then(|r| self.path.strip_prefix(&r.0).ok())
            .unwrap_or(&self.path)
            .display()
            .to_string()
    }

    /// エディタの上に重ねる、貼り付けた行。
    pub(crate) fn render_sticky(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let settings = self.editor_settings(cx);
        if !settings.sticky_scroll {
            return None;
        }
        let state = self.state.read(cx);
        let top = state.top_buffer_line()? as u32;
        let rows = sticky_at(&self.structure.symbols, top);
        if rows.is_empty() {
            return None;
        }
        let text = state.text().clone();
        // 文字の始まる x（行番号の幅）を、見えている行の頭の位置から求める。
        let input = state.input_bounds();
        let start = gpui_kit::component::input::RopeExt::line_start_offset(&text, top as usize);
        let gutter = state
            .range_to_bounds(&(start..start))
            .map_or(px(0.), |b| (b.origin.x - input.origin.x).max(px(0.)));
        let fonts = cx.global::<theme::ActiveTheme>().resolved.fonts.clone();
        let font_size = px(fonts.mono_size);
        let row_height = font_size * settings.line_height.clamp(1.0, 3.0);
        let bg = cx.token(Token::HighlightEditorBackground);
        let muted = cx.token(Token::MutedForeground);
        let fg = cx.token(Token::Foreground);
        let hover = cx.token(Token::ListHoverBackground);
        let mut list = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .bg(bg)
            .border_b_1()
            .border_color(cx.token(Token::Border))
            .shadow_sm()
            .font_family(fonts.mono.clone())
            .text_size(font_size);
        for (i, s) in rows.into_iter().enumerate() {
            let line_text = gpui_kit::component::input::RopeExt::slice_line(&text, s.start_line as usize)
                .to_string()
                .trim_end()
                .replace('\t', "    ");
            let target = lsp_types::Position::new(s.line, s.character);
            list = list.child(
                div()
                    .id(("sticky", i))
                    .flex()
                    .flex_row()
                    .h(row_height)
                    .items_center()
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .on_click(cx.listener(move |this, _, window, cx| this.go_to(target, window, cx)))
                    .child(
                        div()
                            .flex_none()
                            .w(gutter)
                            .pr_3()
                            .flex()
                            .justify_end()
                            .text_color(muted)
                            .child((s.start_line + 1).to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_color(fg)
                            .child(line_text),
                    ),
            );
        }
        Some(list.into_any_element())
    }
}

trait WhenLast {
    fn when_last(self, last: bool, color: gpui_kit::Hsla) -> Self;
}

impl WhenLast for gpui_kit::Div {
    fn when_last(self, last: bool, color: gpui_kit::Hsla) -> Self {
        if last { self.text_color(color) } else { self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sym(name: &str, depth: usize, start: u32, end: u32) -> OutlineSymbol {
        OutlineSymbol {
            name: name.into(),
            depth,
            line: start,
            character: 0,
            start_line: start,
            end_line: end,
        }
    }

    #[test]
    fn finds_the_enclosing_symbols() {
        let symbols = vec![
            sym("impl A", 0, 0, 20),
            sym("fn one", 1, 1, 5),
            sym("fn two", 1, 7, 15),
            sym("inner", 2, 9, 12),
            sym("fn three", 0, 22, 30),
        ];
        let names = |v: Vec<&OutlineSymbol>| v.into_iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(chain_at(&symbols, 10)), ["impl A", "fn two", "inner"]);
        assert_eq!(names(chain_at(&symbols, 6)), ["impl A"]);
        assert_eq!(names(chain_at(&symbols, 25)), ["fn three"]);
        // 一番上が 8 なら impl A と fn two の頭を貼る（inner はまだ始まっていない）。
        assert_eq!(names(sticky_at(&symbols, 8)), ["impl A", "fn two"]);
        // 始まりの行が一番上にあるうちは貼らない。
        assert_eq!(names(sticky_at(&symbols, 0)), Vec::<String>::new());
    }
}
