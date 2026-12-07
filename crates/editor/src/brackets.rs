//! 対応する括弧（強調・括弧へ移動）と、選択を広げる/狭める。
//!
//! 言語を問わず `()` `[]` `{}` と引用符で探す。言語サーバーが `textDocument/selectionRange` に答えるなら、
//! 選択を広げるのはそちらを先に使う（[`SelectionRanges`]）。
//! 大きなファイルでも軽いように、カーソルの前後 [`WINDOW`] バイトだけを読む。

use std::{ops::Range, path::Path, rc::Rc};

use gpui_kit::{
    App, Context, Task, Window, actions,
    component::input::{RangeDecoration, RangeDecorationStyle, RopeExt as _},
};
use theme::{Token, TokenColors as _};

use crate::EditorPanel;

actions!(
    editor,
    [JumpToBracket, SelectToBracket, ExpandSelection, ShrinkSelection]
);

/// 前後に読む広さ（バイト）。
pub(crate) const WINDOW: usize = 64 * 1024;

const PAIRS: [(u8, u8); 3] = [(b'(', b')'), (b'[', b']'), (b'{', b'}')];

/// 言語サーバーの `textDocument/selectionRange`（Workspace が入れる）。カーソルの位置から外側へ、
/// 広がっていく範囲（バイト）を返す。答えられなければ None。
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub struct SelectionRanges(pub Rc<dyn Fn(&Path, usize, &mut App) -> Option<Task<Vec<Range<usize>>>>>);

impl gpui_kit::Global for SelectionRanges {}

fn pair_of(b: u8) -> Option<(u8, u8, bool)> {
    PAIRS.iter().find_map(|&(o, c)| {
        if b == o {
            Some((o, c, true))
        } else if b == c {
            Some((o, c, false))
        } else {
            None
        }
    })
}

/// `at` の括弧と対になる括弧の位置。
fn partner(text: &[u8], at: usize) -> Option<usize> {
    let (open, close, forward) = pair_of(*text.get(at)?)?;
    let mut depth = 0usize;
    if forward {
        for (i, &b) in text.iter().enumerate().skip(at) {
            if b == open {
                depth += 1;
            } else if b == close {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
    } else {
        for i in (0..=at).rev() {
            let b = text[i];
            if b == close {
                depth += 1;
            } else if b == open {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
    }
    None
}

/// カーソル（`cursor` の右の文字、無ければ左の文字）の括弧と、その相手。(開き, 閉じ) の位置。
pub(crate) fn matching(text: &str, cursor: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let at = [Some(cursor), cursor.checked_sub(1)]
        .into_iter()
        .flatten()
        .find(|&i| bytes.get(i).is_some_and(|&b| pair_of(b).is_some()))?;
    let other = partner(bytes, at)?;
    Some((at.min(other), at.max(other)))
}

/// `range` を包む括弧の組を、内側から外へ。(開き, 閉じ) の位置。
pub(crate) fn enclosing(text: &str, range: Range<usize>) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    // 開いたまま閉じていない括弧を左へ探す。
    let mut stack: Vec<u8> = Vec::new();
    let mut i = range.start;
    while i > 0 {
        i -= 1;
        let b = bytes[i];
        match pair_of(b) {
            Some((_, close, false)) => stack.push(close),
            Some((_, close, true)) => {
                if stack.last() == Some(&close) {
                    stack.pop();
                } else if stack.is_empty()
                    && let Some(end) = partner(bytes, i).filter(|&end| end >= range.end)
                {
                    out.push((i, end));
                }
            }
            None => {}
        }
    }
    out
}

/// 同じ行の引用符の組で `range` を包むもの（内側, 外側）。
fn quoted(text: &str, range: Range<usize>) -> Option<(Range<usize>, Range<usize>)> {
    let line_start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[range.end..].find('\n').map_or(text.len(), |i| range.end + i);
    let line = &text[line_start..line_end];
    for q in ['"', '\'', '`'] {
        let mut open: Option<usize> = None;
        let mut escaped = false;
        for (i, c) in line.char_indices() {
            let at = line_start + i;
            if escaped {
                escaped = false;
                continue;
            }
            if c == '\\' {
                escaped = true;
                continue;
            }
            if c != q {
                continue;
            }
            match open {
                None => open = Some(at),
                Some(o) => {
                    if o < range.start && at >= range.end {
                        return Some((o + 1..at, o..at + 1));
                    }
                    open = None;
                }
            }
        }
    }
    None
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn word(text: &str, at: usize) -> Option<Range<usize>> {
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(at, |(i, _)| i);
    let end = text[at..]
        .char_indices()
        .find(|(_, c)| !is_word(*c))
        .map_or(text.len(), |(i, _)| at + i);
    (start < end).then_some(start..end)
}

/// 選択を 1 段広げた範囲（言語を問わない）: 単語 → 引用符の中 → 引用符ごと → 括弧の中 → 括弧ごと → 行 → 全部。
pub(crate) fn expand(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    let mut candidates: Vec<Range<usize>> = Vec::new();
    if let Some(w) = word(text, range.start) {
        candidates.push(w);
    }
    if let Some((inner, outer)) = quoted(text, range.clone()) {
        candidates.push(inner);
        candidates.push(outer);
    }
    for (open, close) in enclosing(text, range.clone()).into_iter().take(1) {
        // 中身の前後の空白・改行は含めない（`{ … }` の中の文）。
        let inner = open + 1..close;
        let trimmed = {
            let s = &text[inner.clone()];
            let lead = s.len() - s.trim_start().len();
            let trail = s.len() - s.trim_end().len();
            inner.start + lead..(inner.end - trail).max(inner.start + lead)
        };
        candidates.push(trimmed);
        candidates.push(inner);
        candidates.push(open..close + 1);
    }
    let line_start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[range.end..].find('\n').map_or(text.len(), |i| range.end + i);
    let line = &text[line_start..line_end];
    let indent = line.len() - line.trim_start().len();
    candidates.push(line_start + indent..line_end.max(line_start + indent));
    candidates.push(0..text.len());
    candidates
        .into_iter()
        .filter(|c| c.start <= range.start && c.end >= range.end && *c != range)
        .min_by_key(|c| c.len())
}

impl EditorPanel {
    /// カーソルの前後 [`WINDOW`] の文字と、その先頭のバイト位置。
    fn window_text(&self, cx: &App) -> (String, usize, Range<usize>) {
        let s = self.state.read(cx);
        let rope = s.text();
        let sel = s.selected_range();
        // 文字の境目にそろえる（左へ）。
        let floor = |at: usize| rope.char_index_to_offset(rope.offset_to_char_index(at));
        let start = floor(sel.start.saturating_sub(WINDOW));
        let end = floor((sel.end + WINDOW).min(rope.len()));
        (rope.slice(start..end).to_string(), start, sel)
    }

    /// カーソルのそばの括弧と、その相手を枠で囲む。
    pub(crate) fn update_bracket_match(&mut self, cx: &mut Context<Self>) {
        let (version, cursor) = (self.version, self.state.read(cx).cursor());
        if self.bracket_key == Some((version, cursor)) {
            return;
        }
        self.bracket_key = Some((version, cursor));
        let (text, base, sel) = self.window_text(cx);
        let found = sel.is_empty().then(|| matching(&text, sel.start - base)).flatten();
        let color = cx.token(Token::MutedForeground).opacity(0.7);
        let decorations: Vec<RangeDecoration> = found
            .into_iter()
            .flat_map(|(o, c)| [base + o, base + c])
            .map(|at| {
                RangeDecoration::new(at..at + 1)
                    .with_style(RangeDecorationStyle::Frame)
                    .with_color(color)
            })
            .collect();
        match &self.bracket_marks {
            Some(c) => {
                let c = c.clone();
                c.set(decorations, cx);
            }
            None if decorations.is_empty() => {}
            None => {
                let c = self
                    .state
                    .update(cx, |s, cx| s.create_range_decorations_collection(decorations, cx));
                self.bracket_marks = Some(c);
            }
        }
    }

    /// Ctrl+Shift+\: 対応する括弧へ（開きの前 ⇄ 閉じの後）。`select` なら括弧ごと選ぶ。
    pub(crate) fn jump_to_bracket(&mut self, select: bool, cx: &mut Context<Self>) {
        let (text, base, sel) = self.window_text(cx);
        let cursor = sel.end - base;
        let pair = matching(&text, cursor).or_else(|| enclosing(&text, cursor..cursor).first().copied());
        let Some((open, close)) = pair else { return };
        let (open, close) = (base + open, base + close);
        self.state.update(cx, |s, cx| {
            if select {
                s.set_selected_range(open..close + 1, cx);
            } else {
                let to = if sel.end == open || sel.end == open + 1 {
                    close + 1
                } else {
                    open
                };
                s.set_selected_range(to..to, cx);
            }
        });
    }

    /// Shift+Alt+→: 選択を広げる。言語サーバーが答えればそれを、無ければ括弧と引用符で。
    pub(crate) fn expand_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sel = self.state.read(cx).selected_range();
        let lsp = cx
            .try_global::<SelectionRanges>()
            .cloned()
            .and_then(|f| (f.0)(&self.path.clone(), sel.start, cx));
        match lsp {
            Some(task) => {
                cx.spawn_in(window, async move |this, cx| {
                    let ranges = task.await;
                    this.update(cx, |this, cx| {
                        let next = ranges
                            .into_iter()
                            .find(|r| r.start <= sel.start && r.end >= sel.end && *r != sel);
                        this.expand_to(sel, next, cx);
                    })
                    .ok();
                })
                .detach();
            }
            None => self.expand_to(sel, None, cx),
        }
    }

    fn expand_to(&mut self, sel: Range<usize>, lsp: Option<Range<usize>>, cx: &mut Context<Self>) {
        // 選択がほかで変わっていたら（言語サーバーを待つあいだに動いた）やめる。
        if self.state.read(cx).selected_range() != sel {
            return;
        }
        let next = lsp.or_else(|| {
            let (text, base, _) = self.window_text(cx);
            expand(&text, sel.start - base..sel.end - base).map(|r| base + r.start..base + r.end)
        });
        let Some(next) = next else { return };
        if self.selection_stack.last() != Some(&sel) {
            self.selection_stack.clear();
        }
        self.selection_stack.push(sel);
        self.selection_stack.push(next.clone());
        self.state.update(cx, |s, cx| s.set_selected_range(next, cx));
    }

    /// Shift+Alt+←: 広げる前の選択に戻す。
    pub(crate) fn shrink_selection(&mut self, cx: &mut Context<Self>) {
        let sel = self.state.read(cx).selected_range();
        if self.selection_stack.last() != Some(&sel) {
            self.selection_stack.clear();
            return;
        }
        self.selection_stack.pop();
        if let Some(prev) = self.selection_stack.pop() {
            if !self.selection_stack.is_empty() {
                self.selection_stack.push(prev.clone());
            }
            self.state.update(cx, |s, cx| s.set_selected_range(prev, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_matching_brackets_both_ways() {
        let t = "f(a[1], {b})";
        assert_eq!(matching(t, 1), Some((1, 11)));
        assert_eq!(matching(t, 12), Some((1, 11)));
        assert_eq!(matching(t, 3), Some((3, 5)));
        assert_eq!(matching(t, 0), None);
        assert_eq!(matching("(()", 0), None);
    }

    #[test]
    fn finds_enclosing_pairs_from_inside_out() {
        let t = "a(b[c d]e)";
        assert_eq!(enclosing(t, 5..5), vec![(3, 7), (1, 9)]);
        assert_eq!(enclosing(t, 0..0), vec![]);
    }

    #[test]
    fn expands_word_quotes_brackets_line_all() {
        let t = "call(\"hello world\", x)\nnext";
        let mut r = 8..8;
        let mut steps = Vec::new();
        while let Some(n) = expand(t, r.clone()) {
            steps.push(t[n.clone()].to_string());
            r = n;
        }
        assert_eq!(
            steps,
            vec![
                "hello",
                "hello world",
                "\"hello world\"",
                "\"hello world\", x",
                "(\"hello world\", x)",
                "call(\"hello world\", x)",
                t,
            ]
        );
    }
}
