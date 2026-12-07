//! 行の横の注釈: 行の終わりのあとに薄い文字を出す（インレイヒント・Blame など）。
//! 出どころ（`source`）ごとに持ち、合わせて部品に渡す。同じ行では出どころの名前の順に並ぶ。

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
}

impl EditorPanel {
    /// `source`（例: `"inlay-hints"`・`"blame"`）の注釈を置き換える。空なら消す。
    pub fn set_annotations(&mut self, source: impl Into<SharedString>, items: Vec<Annotation>, cx: &mut Context<Self>) {
        let source = source.into();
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
        let mut all: Vec<LineAnnotation> = self
            .annotations
            .by_source
            .values()
            .flatten()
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
}
