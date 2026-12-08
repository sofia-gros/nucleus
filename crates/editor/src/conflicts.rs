//! マージの衝突を解く画面: `<<<<<<<`・`|||||||`・`=======`・`>>>>>>>` で囲まれた所を見つけて色を付け、
//! エディタの上の帯から「現在の変更を使う」「入ってくる変更を使う」「両方を使う」で解く（VS Code と同じ）。
//! Git に限らない仕組みなので本体にある。

use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _, Window, actions,
    component::{
        Sizable as _,
        button::{Button, ButtonVariants as _},
        input::{RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, RopeExt as _},
    },
    div, px,
};
use i18n::Translate as _;
use theme::{Token, TokenColors as _};

use crate::EditorPanel;

actions!(
    editor,
    [
        AcceptCurrentChange,
        AcceptIncomingChange,
        AcceptBothChanges,
        NextConflict,
        PreviousConflict
    ]
);

/// 1 つの衝突（行は 0 から）。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Conflict {
    /// `<<<<<<<` の行。
    pub start: usize,
    /// `|||||||`（diff3 の共通の祖先）の行。
    pub base: Option<usize>,
    /// `=======` の行。
    pub separator: usize,
    /// `>>>>>>>` の行。
    pub end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Choice {
    Current,
    Incoming,
    Both,
}

#[derive(Default)]
pub(crate) struct Conflicts {
    list: Vec<Conflict>,
    marks: Option<RangeDecorationCollection>,
    /// 最後に調べたときの版（変わったら調べ直す）。
    version: Option<u64>,
}

fn is_marker(line: &str, marker: &str) -> bool {
    line.strip_prefix(marker)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\r'))
}

/// `<<<<<<<` があるか（塊の境目にまたがっても見つける）。
fn has_marker<'a>(chunks: impl Iterator<Item = &'a str>) -> bool {
    let mut tail = String::new();
    for chunk in chunks {
        // 先頭の 7 文字（バイトで切ると日本語などの文字の途中になる）。
        let head = chunk.char_indices().nth(7).map_or(chunk.len(), |(i, _)| i);
        tail.push_str(&chunk[..head]);
        if tail.contains("<<<<<<<") || chunk.contains("<<<<<<<") {
            return true;
        }
        let keep = chunk.char_indices().rev().nth(6).map_or(0, |(i, _)| i);
        tail = chunk[keep..].to_string();
    }
    false
}

/// 衝突を探す。閉じていないものは数えない。
pub(crate) fn find(lines: &[&str]) -> Vec<Conflict> {
    let mut out = Vec::new();
    let mut open: Option<(usize, Option<usize>, Option<usize>)> = None;
    for (i, line) in lines.iter().enumerate() {
        if is_marker(line, "<<<<<<<") {
            open = Some((i, None, None));
        } else if let Some((start, base, separator)) = open.as_mut() {
            if is_marker(line, "|||||||") && separator.is_none() {
                *base = Some(i);
            } else if is_marker(line, "=======") && separator.is_none() {
                *separator = Some(i);
            } else if is_marker(line, ">>>>>>>") {
                if let Some(sep) = *separator {
                    out.push(Conflict {
                        start: *start,
                        base: *base,
                        separator: sep,
                        end: i,
                    });
                }
                open = None;
            }
        }
    }
    out
}

/// 解いたあとの行（`lines` は衝突の行も含む全部）。
pub(crate) fn resolved_lines<'a>(lines: &[&'a str], c: &Conflict, choice: Choice) -> Vec<&'a str> {
    let current = &lines[c.start + 1..c.base.unwrap_or(c.separator)];
    let incoming = &lines[c.separator + 1..c.end];
    match choice {
        Choice::Current => current.to_vec(),
        Choice::Incoming => incoming.to_vec(),
        Choice::Both => current.iter().chain(incoming).copied().collect(),
    }
}

impl EditorPanel {
    /// 書き換わったら、衝突を探し直して色を付け直す。
    pub(crate) fn conflicts_on_change(&mut self, cx: &mut Context<Self>) {
        if self.conflicts.version == Some(self.version) {
            return;
        }
        self.conflicts.version = Some(self.version);
        let text = self.state.read(cx).text().clone();
        // 印が無いファイル（ほとんど）は、文字列にせずに済ませる。
        let list = if self.conflicts.list.is_empty() && !has_marker(text.chunks()) {
            Vec::new()
        } else {
            let s = text.to_string();
            let lines: Vec<&str> = s.split('\n').collect();
            find(&lines)
        };
        if list == self.conflicts.list && self.conflicts.marks.is_some() == !list.is_empty() {
            return;
        }
        self.conflicts.list = list;
        self.paint_conflicts(cx);
        cx.notify();
    }

    fn paint_conflicts(&mut self, cx: &mut Context<Self>) {
        let text = self.state.read(cx).text().clone();
        let line_range = |from: usize, to: usize| {
            // from..to の行（to は含まない）の、文字の範囲。
            let start = text.line_start_offset(from);
            let end = if to >= text.lines_len() {
                text.len()
            } else {
                text.line_start_offset(to)
            };
            start..end.max(start)
        };
        let current = cx.token(Token::HighlightCreated).opacity(0.18);
        let incoming = cx.token(Token::PrimaryBackground).opacity(0.18);
        let marker = cx.token(Token::MutedForeground).opacity(0.18);
        let mut decorations = Vec::new();
        let mut fill = |range: std::ops::Range<usize>, color| {
            if !range.is_empty() {
                decorations.push(
                    RangeDecoration::new(range)
                        .with_style(RangeDecorationStyle::Fill)
                        .with_color(color),
                );
            }
        };
        for c in &self.conflicts.list {
            fill(line_range(c.start, c.start + 1), marker);
            fill(line_range(c.start + 1, c.base.unwrap_or(c.separator)), current);
            if let Some(base) = c.base {
                fill(line_range(base, c.separator), marker);
            }
            fill(line_range(c.separator, c.separator + 1), marker);
            fill(line_range(c.separator + 1, c.end), incoming);
            fill(line_range(c.end, c.end + 1), marker);
        }
        match &self.conflicts.marks {
            Some(m) => {
                let m = m.clone();
                m.set(decorations, cx);
            }
            None => {
                let m = self
                    .state
                    .update(cx, |s, cx| s.create_range_decorations_collection(decorations, cx));
                self.conflicts.marks = Some(m);
            }
        }
        // `<<<<<<<` と `>>>>>>>` の行の終わりに、どちらの変更かを書く。
        let mut notes = Vec::new();
        for c in &self.conflicts.list {
            notes.push(crate::Annotation {
                line: c.start,
                text: cx.t("core.conflict.current").to_string(),
            });
            notes.push(crate::Annotation {
                line: c.end,
                text: cx.t("core.conflict.incoming").to_string(),
            });
        }
        self.set_annotations("conflicts", notes, cx);
    }

    /// カーソルのある衝突（なければカーソルより後の最初、それもなければ最後）。
    fn conflict_at_cursor(&self, cx: &gpui_kit::App) -> Option<Conflict> {
        let line = self.cursor(cx).line as usize;
        let list = &self.conflicts.list;
        list.iter()
            .find(|c| c.start <= line && line <= c.end)
            .or_else(|| list.iter().find(|c| c.start > line))
            .or_else(|| list.last())
            .cloned()
    }

    pub(crate) fn resolve_conflict(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.conflict_at_cursor(cx) else { return };
        let text = self.state.read(cx).text().clone();
        let s = text.to_string();
        let lines: Vec<&str> = s.split('\n').collect();
        if c.end >= lines.len() {
            return;
        }
        let mut new_text = resolved_lines(&lines, &c, choice).join("\n");
        let start = text.line_start_offset(c.start);
        // `>>>>>>>` の行の改行まで含めて置き換える（最後の行なら改行は無い）。
        let end = if c.end + 1 < text.lines_len() {
            text.line_start_offset(c.end + 1)
        } else {
            text.len()
        };
        if c.end + 1 < text.lines_len() && !new_text.is_empty() {
            new_text.push('\n');
        }
        self.apply_edits(vec![(start..end, new_text)], window, cx);
        self.go_to(lsp_types::Position::new(c.start as u32, 0), window, cx);
    }

    pub(crate) fn jump_to_conflict(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.cursor(cx).line as usize;
        let list = &self.conflicts.list;
        let target = if forward {
            list.iter().find(|c| c.start > line).or_else(|| list.first())
        } else {
            list.iter().rev().find(|c| c.start < line).or_else(|| list.last())
        };
        if let Some(c) = target {
            let line = c.start as u32;
            self.go_to(lsp_types::Position::new(line, 0), window, cx);
        }
    }

    /// 衝突があるときの、エディタの上の帯。
    pub(crate) fn render_conflict_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.conflicts.list.is_empty() {
            return None;
        }
        let count = self.conflicts.list.len();
        let button = |id: &'static str, label: String| Button::new(id).xsmall().ghost().label(label);
        Some(
            div()
                .id("conflict-bar")
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .flex_none()
                .h(px(28.))
                .px_3()
                .text_xs()
                .bg(cx.token(Token::WarningBackground).opacity(0.15))
                .border_b_1()
                .border_color(cx.token(Token::Border))
                .child(
                    div()
                        .text_color(cx.token(Token::Foreground))
                        .child(cx.t_args("core.conflict.count", &[("count", count.into())])),
                )
                .child(
                    button("conflict-prev", "↑".into())
                        .on_click(cx.listener(|this, _, window, cx| this.jump_to_conflict(false, window, cx))),
                )
                .child(
                    button("conflict-next", "↓".into())
                        .on_click(cx.listener(|this, _, window, cx| this.jump_to_conflict(true, window, cx))),
                )
                .child(div().flex_1())
                .child(
                    button("conflict-current", cx.t("core.conflict.accept-current").to_string()).on_click(
                        cx.listener(|this, _, window, cx| this.resolve_conflict(Choice::Current, window, cx)),
                    ),
                )
                .child(
                    button("conflict-incoming", cx.t("core.conflict.accept-incoming").to_string()).on_click(
                        cx.listener(|this, _, window, cx| this.resolve_conflict(Choice::Incoming, window, cx)),
                    ),
                )
                .child(
                    button("conflict-both", cx.t("core.conflict.accept-both").to_string())
                        .on_click(cx.listener(|this, _, window, cx| this.resolve_conflict(Choice::Both, window, cx))),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_and_resolves_conflicts() {
        let text = "a\n<<<<<<< HEAD\nmine\n||||||| base\nold\n=======\ntheirs\n>>>>>>> feature\nb\n<<<<<<< x\nonly\n";
        let lines: Vec<&str> = text.split('\n').collect();
        let found = find(&lines);
        assert_eq!(
            found,
            vec![Conflict {
                start: 1,
                base: Some(3),
                separator: 5,
                end: 7
            }]
        );
        let c = &found[0];
        assert_eq!(resolved_lines(&lines, c, Choice::Current), ["mine"]);
        assert_eq!(resolved_lines(&lines, c, Choice::Incoming), ["theirs"]);
        assert_eq!(resolved_lines(&lines, c, Choice::Both), ["mine", "theirs"]);
        // `=======` だけの行（Markdown の見出しの下線など）は衝突ではない。
        assert!(find(&["Title", "======="]).is_empty());
        assert!(!is_marker("<<<<<<<<", "<<<<<<<"));
        assert!(has_marker(["ab<<<<", "<<<x"].into_iter()));
        assert!(!has_marker(["ab<<<", "<<x"].into_iter()));
        // 文字の途中で切らない（日本語の塊）。
        assert!(!has_marker(["文字列の布団と布", "日本語"].into_iter()));
        assert!(has_marker(["説明<<<", "<<<<"].into_iter()));
    }
}
