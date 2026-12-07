//! ブックマーク: 行に印を付けて、印の間を行き来する（VS Code の Bookmarks・JetBrains と同じ）。
//! 印は行番号の横の帯とスクロールバーに出し、編集しても行についていく。

use gpui_kit::{
    App, Context, Window, actions,
    component::input::{
        GutterDecoration, GutterDecorationCollection, OverviewRulerDecoration, OverviewRulerDecorationCollection,
        OverviewRulerLane, RopeExt as _,
    },
};
use theme::{Token, TokenColors as _};

use crate::EditorPanel;

actions!(editor, [ToggleBookmark, NextBookmark, PreviousBookmark, ClearBookmarks]);

#[derive(Default)]
pub(crate) struct Bookmarks {
    gutter: Option<GutterDecorationCollection>,
    ruler: Option<OverviewRulerDecorationCollection>,
}

/// `lines` の中で `from` の次（`forward`）か前の行。端まで来たら反対の端へ回る。
pub(crate) fn next_line(lines: &[usize], from: usize, forward: bool) -> Option<usize> {
    if forward {
        lines.iter().copied().find(|&l| l > from).or(lines.first().copied())
    } else {
        lines
            .iter()
            .rev()
            .copied()
            .find(|&l| l < from)
            .or(lines.last().copied())
    }
}

impl EditorPanel {
    /// 印の付いた行（0 から数える。上から順）。
    pub fn bookmark_lines(&self, cx: &App) -> Vec<usize> {
        let Some(g) = &self.bookmarks.gutter else {
            return Vec::new();
        };
        let text = self.state.read(cx).text();
        let mut lines: Vec<usize> = g
            .get_ranges(cx)
            .into_iter()
            .map(|r| text.offset_to_position(r.start).line as usize)
            .collect();
        lines.sort_unstable();
        lines.dedup();
        lines
    }

    fn set_bookmark_lines(&mut self, lines: &[usize], cx: &mut Context<Self>) {
        let text = self.state.read(cx).text().clone();
        let color = cx.token(Token::PrimaryBackground);
        let ranges: Vec<_> = lines
            .iter()
            .filter(|&&l| l < text.lines_len())
            .map(|&l| {
                let start = text.line_start_offset(l);
                start..(start + 1).min(text.len()).max(start)
            })
            .collect();
        let gutter: Vec<_> = ranges
            .iter()
            .map(|r| GutterDecoration::new(r.clone()).with_color(color))
            .collect();
        let ruler: Vec<_> = ranges
            .iter()
            .map(|r| {
                OverviewRulerDecoration::new(r.clone())
                    .with_color(color)
                    .with_lane(OverviewRulerLane::Left)
            })
            .collect();
        match (&self.bookmarks.gutter, &self.bookmarks.ruler) {
            (Some(g), Some(r)) => {
                let (g, r) = (g.clone(), r.clone());
                g.set(gutter, cx);
                r.set(ruler, cx);
            }
            _ => {
                let (g, r) = self.state.update(cx, |s, cx| {
                    (
                        s.create_gutter_decorations_collection(gutter, cx),
                        s.create_overview_ruler_decorations_collection(ruler, cx),
                    )
                });
                self.bookmarks.gutter = Some(g);
                self.bookmarks.ruler = Some(r);
            }
        }
        cx.notify();
    }

    /// Ctrl+Alt+K: カーソルの行の印を付ける/外す。
    pub(crate) fn toggle_bookmark(&mut self, cx: &mut Context<Self>) {
        let line = self.cursor(cx).line as usize;
        let mut lines = self.bookmark_lines(cx);
        match lines.binary_search(&line) {
            Ok(i) => {
                lines.remove(i);
            }
            Err(i) => lines.insert(i, line),
        }
        self.set_bookmark_lines(&lines, cx);
    }

    /// Ctrl+Alt+L / Ctrl+Alt+J: 次 / 前の印の行へ。
    pub(crate) fn jump_to_bookmark(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.bookmark_lines(cx);
        let from = self.cursor(cx).line as usize;
        if let Some(line) = next_line(&lines, from, forward) {
            self.go_to(lsp_types::Position::new(line as u32, 0), window, cx);
        }
    }

    pub(crate) fn clear_bookmarks(&mut self, cx: &mut Context<Self>) {
        self.set_bookmark_lines(&[], cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_and_previous_wrap_around() {
        let lines = [2, 5, 9];
        assert_eq!(next_line(&lines, 5, true), Some(9));
        assert_eq!(next_line(&lines, 9, true), Some(2));
        assert_eq!(next_line(&lines, 0, false), Some(9));
        assert_eq!(next_line(&lines, 6, false), Some(5));
        assert_eq!(next_line(&[], 3, true), None);
    }
}
