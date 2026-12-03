//! 行の操作: 上下に動かす・複製・削除・コメントの切り替え（VS Code と同じキー）。
//!
//! どれも選んでいる行（選んでいなければカーソルの行）に対して行い、元に戻すで 1 回で戻せる。

use std::ops::Range;

use gpui_kit::{Context, Window, actions};

use crate::EditorPanel;

actions!(
    editor,
    [MoveLineUp, MoveLineDown, DuplicateLine, DeleteLine, ToggleComment]
);

/// 言語ごとの行コメントの印（ないものは切り替えない）。
pub(crate) fn line_comment(language: &str) -> Option<&'static str> {
    Some(match language {
        "rust" | "c" | "cpp" | "go" | "javascript" | "typescript" | "tsx" | "jsx" | "jsonc" | "scss" | "zig"
        | "java" | "kotlin" | "csharp" | "php" => "//",
        "lua" | "sql" => "--",
        "powershell" | "ruby" | "ini" => "#",
        "python" | "bash" | "toml" | "yaml" | "make" | "cmake" | "dockerfile" => "#",
        _ => return None,
    })
}

/// `text` の中で、`range` が触れている行の全体（最後の改行まで含む）。
pub(crate) fn line_block(text: &str, range: Range<usize>) -> Range<usize> {
    let start = text[..range.start.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
    // 選んだ範囲が次の行の頭で終わっていれば、その行は含めない。
    let mut end_at = range.end.min(text.len());
    if end_at > range.start && text[..end_at].ends_with('\n') {
        end_at -= 1;
    }
    let end = text[end_at..].find('\n').map_or(text.len(), |i| end_at + i + 1);
    start..end
}

/// 行を 1 つ下（`down`）か上に動かす置き換え。動かせなければ None。
pub(crate) fn move_lines(text: &str, block: Range<usize>, down: bool) -> Option<(Range<usize>, String)> {
    let mut lines = text[block.clone()].to_string();
    if down {
        if block.end >= text.len() {
            return None;
        }
        let next_end = text[block.end..].find('\n').map_or(text.len(), |i| block.end + i + 1);
        let mut next = text[block.end..next_end].to_string();
        // 最後の行（改行なし）と入れ替えるときは、改行の位置を整える。
        if !next.ends_with('\n') {
            next.push('\n');
            lines.pop();
        }
        Some((block.start..next_end, next + &lines))
    } else {
        if block.start == 0 {
            return None;
        }
        let prev_start = text[..block.start - 1].rfind('\n').map_or(0, |i| i + 1);
        let mut prev = text[prev_start..block.start].to_string();
        if !lines.ends_with('\n') {
            lines.push('\n');
            prev.pop();
        }
        Some((prev_start..block.end, lines + &prev))
    }
}

/// 行の頭にコメントの印を付ける、または外す（全部の行に付いていれば外す）。後ろから順の置き換え。
pub(crate) fn toggle_comment(text: &str, block: Range<usize>, mark: &str) -> Vec<(Range<usize>, String)> {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut at = block.start;
    for line in text[block.clone()].split_inclusive('\n') {
        lines.push((at, line.trim_end_matches(['\n', '\r'])));
        at += line.len();
    }
    let body: Vec<&(usize, &str)> = lines.iter().filter(|(_, l)| !l.trim().is_empty()).collect();
    if body.is_empty() {
        return Vec::new();
    }
    let all = body.iter().all(|(_, l)| l.trim_start().starts_with(mark));
    let mut edits = Vec::new();
    if all {
        for (start, line) in &body {
            let indent = line.len() - line.trim_start().len();
            let rest = &line[indent + mark.len()..];
            let len = mark.len() + usize::from(rest.starts_with(' '));
            edits.push((start + indent..start + indent + len, String::new()));
        }
    } else {
        let indent = body
            .iter()
            .map(|(_, l)| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        for (start, _) in &body {
            edits.push((start + indent..start + indent, format!("{mark} ")));
        }
    }
    edits.reverse();
    edits
}

impl EditorPanel {
    fn line_op(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&str, Range<usize>, &str) -> (Vec<(Range<usize>, String)>, i64),
    ) {
        if self.readonly {
            return;
        }
        let (text, sel) = {
            let s = self.state.read(cx);
            (s.value().to_string(), s.selected_range())
        };
        let block = line_block(&text, sel);
        let (edits, shift) = f(&text, block, &self.language.clone());
        if edits.is_empty() {
            return;
        }
        let cursor = self.cursor(cx);
        self.apply_edits(edits, window, cx);
        if shift != 0 {
            let line = (cursor.line as i64 + shift).max(0) as u32;
            self.state.update(cx, |s, cx| {
                s.set_cursor_position(lsp_types::Position { line, ..cursor }, window, cx)
            });
        }
    }

    pub(crate) fn move_line(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.line_op(window, cx, |text, block, _| match move_lines(text, block, down) {
            Some(e) => (vec![e], if down { 1 } else { -1 }),
            None => (Vec::new(), 0),
        });
    }

    pub(crate) fn duplicate_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.line_op(window, cx, |text, block, _| {
            // 最後の行（改行なし）なら、改行を前に付けて足す。
            let mut lines = text[block.clone()].to_string();
            if !lines.ends_with('\n') {
                lines.insert(0, '\n');
            }
            (vec![(block.end..block.end, lines)], 1)
        });
    }

    pub(crate) fn delete_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.line_op(window, cx, |text, block, _| {
            // 最後の行（改行なし）を消すときは、前の行の改行も消す。
            let range = if !text[block.clone()].ends_with('\n') && block.start > 0 {
                block.start - 1..block.end
            } else {
                block
            };
            (vec![(range, String::new())], 0)
        });
    }

    pub(crate) fn toggle_line_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.line_op(window, cx, |text, block, language| match line_comment(language) {
            Some(mark) => (toggle_comment(text, block, mark), 0),
            None => (Vec::new(), 0),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, edits: &[(Range<usize>, String)]) -> String {
        let mut s = text.to_string();
        for (r, t) in edits {
            s.replace_range(r.clone(), t);
        }
        s
    }

    #[test]
    fn moves_lines_up_and_down() {
        let t = "a\nb\nc";
        let b = line_block(t, 2..2);
        assert_eq!(apply(t, &[move_lines(t, b.clone(), true).unwrap()]), "a\nc\nb");
        assert_eq!(apply(t, &[move_lines(t, b, false).unwrap()]), "b\na\nc");
        assert!(move_lines(t, line_block(t, 0..0), false).is_none());
        assert!(move_lines(t, line_block(t, 4..4), true).is_none());
        // 2 行を選んで動かす。
        let b = line_block(t, 0..3);
        assert_eq!(apply(t, &[move_lines(t, b, true).unwrap()]), "c\na\nb");
    }

    #[test]
    fn toggles_comments() {
        let t = "fn a() {\n    x();\n\n    y();\n}\n";
        let b = line_block(t, 9..22);
        let on = apply(t, &toggle_comment(t, b, "//"));
        assert_eq!(on, "fn a() {\n    // x();\n\n    // y();\n}\n");
        let b = line_block(&on, 9..28);
        assert_eq!(apply(&on, &toggle_comment(&on, b, "//")), t);
        assert_eq!(line_comment("python"), Some("#"));
        assert_eq!(line_comment("markdown"), None);
    }
}
