//! デバッグの印: 行番号の左のブレークポイントの丸と、止まっている行の色。
//! どの行に置くかは Workspace が決める（ここは描くだけ）。

use gpui_kit::{
    Context,
    component::input::{RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, RopeExt as _},
};
use theme::{Token, TokenColors as _};

use crate::EditorPanel;

#[derive(Default)]
pub(crate) struct DebugMarks {
    execution: Option<RangeDecorationCollection>,
}

impl EditorPanel {
    /// 行番号の左に、ブレークポイントの列を出すか（デバッガーの拡張機能があるときだけ出す）。
    pub fn set_breakpoint_gutter(&mut self, on: bool, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| s.set_breakpoint_gutter(on, cx));
    }

    /// ブレークポイントの印（0 から数えた行、アダプターが確かめたか）。確かめていないものは薄く描く。
    pub fn set_breakpoint_marks(&mut self, lines: Vec<(usize, bool)>, cx: &mut Context<Self>) {
        let color = cx.token(Token::DangerBackground);
        let marks = lines.into_iter().map(|(l, verified)| (l, color, !verified)).collect();
        self.state.update(cx, |s, cx| s.set_breakpoint_marks(marks, cx));
    }

    /// デバッグで止まっている行（0 から数える）。`None` なら消す。
    pub fn set_execution_line(&mut self, line: Option<usize>, cx: &mut Context<Self>) {
        let decorations = match line {
            Some(line) => {
                let text = self.state.read(cx).text();
                let line = line.min(text.lines_len().saturating_sub(1));
                let (start, end) = (text.line_start_offset(line), text.line_end_offset(line));
                vec![
                    RangeDecoration::new(start..end.max(start + 1).min(text.len()))
                        .with_style(RangeDecorationStyle::Fill)
                        .with_color(cx.token(Token::WarningBackground).opacity(0.25)),
                ]
            }
            None => Vec::new(),
        };
        match &self.debug_marks.execution {
            Some(c) => {
                let c = c.clone();
                c.set(decorations, cx);
            }
            None => {
                let c = self
                    .state
                    .update(cx, |s, cx| s.create_range_decorations_collection(decorations, cx));
                self.debug_marks.execution = Some(c);
            }
        }
    }
}
