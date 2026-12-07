//! 行の横の注釈: 行の終わりのあとに薄い文字を出す（インレイヒント・Blame など）。
//! 出どころ（`source`）ごとに持ち、合わせて部品に渡す。同じ行では型のヒント・CodeLens・そのほかの順に並ぶ。

use std::collections::BTreeMap;

use gpui_kit::{Context, SharedString, component::input::LineAnnotation};
use theme::{Token, TokenColors as _};

use crate::EditorPanel;

/// 1 つの注釈（0 から数える行と、文字）。
#[derive(Clone, Debug, PartialEq)]
pub struct Annotation {
    pub line: usize,
    pub text: String,
}

#[derive(Default)]
pub(crate) struct Annotations {
    by_source: BTreeMap<SharedString, Vec<Annotation>>,
    /// カーソルのある行の分だけを出す出どころ（行ごとの Blame など）。
    cursor_only: std::collections::BTreeSet<SharedString>,
    /// 最後に当てたときのカーソルの行（変わったら当て直す）。
    cursor_line: Option<usize>,
}

impl EditorPanel {
    /// `source`（例: `"inlay-hints"`・`"blame"`）の注釈を置き換える。空なら消す。
    pub fn set_annotations(&mut self, source: impl Into<SharedString>, items: Vec<Annotation>, cx: &mut Context<Self>) {
        let source = source.into();
        if self.annotations.cursor_only.remove(&source) {
            self.annotations.by_source.remove(&source);
        }
        self.replace_annotations(source, items, cx);
    }

    /// `source` の注釈を、カーソルのある行の分だけ出すものとして置き換える。
    pub fn set_cursor_annotations(
        &mut self,
        source: impl Into<SharedString>,
        items: Vec<Annotation>,
        cx: &mut Context<Self>,
    ) {
        let source = source.into();
        if self.annotations.cursor_only.insert(source.clone()) {
            self.annotations.by_source.remove(&source);
        }
        self.replace_annotations(source, items, cx);
    }

    fn replace_annotations(&mut self, source: SharedString, items: Vec<Annotation>, cx: &mut Context<Self>) {
        if items.is_empty() {
            if self.annotations.by_source.remove(&source).is_none() {
                return;
            }
        } else {
            if self.annotations.by_source.get(&source) == Some(&items) {
                return;
            }
            self.annotations.by_source.insert(source, items);
        }
        self.apply_annotations(cx);
    }

    pub(crate) fn apply_annotations(&mut self, cx: &mut Context<Self>) {
        let color = cx.token(Token::MutedForeground).opacity(0.8);
        let cursor = self.cursor(cx).line as usize;
        self.annotations.cursor_line = Some(cursor);
        let cursor_only = &self.annotations.cursor_only;
        // 同じ行では、型のヒント → CodeLens → そのほか（拡張機能の Blame など）の順に並べる。
        let rank = |source: &SharedString| match source.as_ref() {
            "inlay-hints" => 0,
            "code-lens" => 1,
            _ => 2,
        };
        let mut sources: Vec<_> = self.annotations.by_source.iter().collect();
        sources.sort_by_key(|(source, _)| rank(source));
        let mut all: Vec<LineAnnotation> = sources
            .into_iter()
            .flat_map(|(source, items)| {
                let only = cursor_only.contains(source);
                items.iter().filter(move |a| !only || a.line == cursor)
            })
            .map(|a| LineAnnotation {
                line: a.line,
                text: a.text.clone().into(),
                color,
                italic: true,
            })
            .collect();
        // 行の順に（同じ行の中は出どころの順のまま）。
        all.sort_by_key(|a| a.line);
        self.state.update(cx, |s, cx| s.set_line_annotations(all, cx));
    }

    /// カーソルが動いたとき: カーソルの行だけの注釈があり、行が変わったら当て直す。
    pub(crate) fn annotations_on_cursor(&mut self, cx: &mut Context<Self>) {
        if self.annotations.cursor_only.is_empty() {
            return;
        }
        let line = self.cursor(cx).line as usize;
        if self.annotations.cursor_line != Some(line) {
            self.apply_annotations(cx);
        }
    }
}
