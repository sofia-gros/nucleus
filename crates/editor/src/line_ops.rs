//! 行の操作: 上下に動かす・複製・削除・コメントの切り替え（VS Code と同じキー）、
//! 並べ替え・重複の削除・行の結合、大文字/小文字の変換。
//!
//! どれも選んでいる行（選んでいなければカーソルの行）に対して行い、元に戻すで 1 回で戻せる。

use std::ops::Range;

use gpui_kit::{Context, Window, actions, component::input::RopeExt as _};

use crate::EditorPanel;

actions!(
    editor,
    [
        MoveLineUp,
        MoveLineDown,
        DuplicateLine,
        DeleteLine,
        ToggleComment,
        SortLinesAscending,
        SortLinesDescending,
        DeleteDuplicateLines,
        JoinLines,
        TransformToUppercase,
        TransformToLowercase,
        TransformToTitleCase
    ]
);

/// 並べ替え・重複の削除をする行の範囲: 2 行以上を選んでいればその行、そうでなければ全部の行（VS Code と同じ）。
fn lines_for_sort(text: &str, sel: Range<usize>) -> Range<usize> {
    let block = line_block(text, sel);
    if text[block.clone()].trim_end_matches('\n').contains('\n') {
        block
    } else {
        0..text.len()
    }
}

/// 行の並び（最後の改行は外して返し、付いていたかも返す）。
fn split_lines(chunk: &str) -> (Vec<&str>, bool) {
    let trailing = chunk.ends_with('\n');
    let body = chunk.strip_suffix('\n').unwrap_or(chunk);
    (body.split('\n').collect(), trailing)
}

fn join_back(lines: Vec<&str>, trailing: bool) -> String {
    let mut out = lines.join("\n");
    if trailing {
        out.push('\n');
    }
    out
}

/// 行を並べ替える（`descending` で逆順）。数字は数として比べる（"file2" < "file10"）。変わらなければ None。
pub(crate) fn sort_lines(text: &str, sel: Range<usize>, descending: bool) -> Option<(Range<usize>, String)> {
    let range = lines_for_sort(text, sel);
    let (mut lines, trailing) = split_lines(&text[range.clone()]);
    lines.sort_by(|a, b| natural_cmp(a.trim_end_matches('\r'), b.trim_end_matches('\r')));
    if descending {
        lines.reverse();
    }
    let new = join_back(lines, trailing);
    (new != text[range.clone()]).then_some((range, new))
}

/// 同じ行の 2 つ目からを消す（最初に出た順は保つ）。変わらなければ None。
pub(crate) fn delete_duplicate_lines(text: &str, sel: Range<usize>) -> Option<(Range<usize>, String)> {
    let range = lines_for_sort(text, sel);
    let (lines, trailing) = split_lines(&text[range.clone()]);
    let mut seen = std::collections::HashSet::new();
    let kept: Vec<&str> = lines
        .into_iter()
        .filter(|l| seen.insert(l.trim_end_matches('\r')))
        .collect();
    let new = join_back(kept, trailing);
    (new != text[range.clone()]).then_some((range, new))
}

/// 選んだ行（1 行だけなら次の行と）を 1 行につなげる。つなぎ目は空白 1 つ（次の行の頭の空白は消す）。
pub(crate) fn join_lines(text: &str, sel: Range<usize>) -> Option<(Range<usize>, String)> {
    let block = line_block(text, sel);
    let body_end = if text[..block.end].ends_with('\n') {
        block.end - 1
    } else {
        block.end
    };
    let mut end = body_end;
    if !text[block.start..body_end].contains('\n') {
        // 1 行だけ: 次の行までつなぐ。
        if body_end >= text.len() {
            return None;
        }
        end = text[body_end + 1..].find('\n').map_or(text.len(), |i| body_end + 1 + i);
    }
    let chunk = &text[block.start..end];
    let mut out = String::new();
    for (i, line) in chunk.split('\n').enumerate() {
        let line = line.trim_end_matches('\r');
        if i == 0 {
            out.push_str(line.trim_end());
            continue;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(line);
    }
    Some((block.start..end, out))
}

/// 数字の並びを数として比べる。
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut a, mut b) = (a, b);
    loop {
        match (a.chars().next(), b.chars().next()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na = a.len() - a.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                let nb = b.len() - b.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                let (da, db) = (a[..na].trim_start_matches('0'), b[..nb].trim_start_matches('0'));
                let o = da.len().cmp(&db.len()).then_with(|| da.cmp(db));
                if o != Ordering::Equal {
                    return o;
                }
                a = &a[na..];
                b = &b[nb..];
            }
            (Some(x), Some(y)) => {
                let o = x.to_lowercase().cmp(y.to_lowercase()).then(x.cmp(&y));
                if o != Ordering::Equal {
                    return o;
                }
                a = &a[x.len_utf8()..];
                b = &b[y.len_utf8()..];
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Case {
    Upper,
    Lower,
    Title,
}

pub(crate) fn transform_case(s: &str, case: Case) -> String {
    match case {
        Case::Upper => s.to_uppercase(),
        Case::Lower => s.to_lowercase(),
        Case::Title => {
            let mut out = String::with_capacity(s.len());
            let mut start = true;
            for c in s.chars() {
                if c.is_alphanumeric() {
                    if start {
                        out.extend(c.to_uppercase());
                    } else {
                        out.extend(c.to_lowercase());
                    }
                    start = false;
                } else {
                    out.push(c);
                    start = c.is_whitespace() || c == '-' || c == '_';
                }
            }
            out
        }
    }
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

    /// 並べ替えなどの、範囲を 1 つ置き換える行の操作。カーソルは元の位置に戻す。
    fn replace_one(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&str, Range<usize>) -> Option<(Range<usize>, String)>,
    ) {
        if self.readonly {
            return;
        }
        let (text, sel) = {
            let s = self.state.read(cx);
            (s.value().to_string(), s.selected_range())
        };
        if let Some(edit) = f(&text, sel) {
            self.apply_edits(vec![edit], window, cx);
        }
    }

    pub(crate) fn sort_lines(&mut self, descending: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_one(window, cx, |t, s| sort_lines(t, s, descending));
    }

    pub(crate) fn delete_duplicate_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_one(window, cx, delete_duplicate_lines);
    }

    pub(crate) fn join_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_one(window, cx, join_lines);
    }

    /// 選んだ文字（選んでいないカーソルはその単語）の大文字/小文字を変える。カーソルが複数でも全部。
    pub(crate) fn transform_case(&mut self, case: Case, window: &mut Window, cx: &mut Context<Self>) {
        if self.readonly {
            return;
        }
        let (rope, ranges) = {
            let s = self.state.read(cx);
            (s.text().clone(), s.selected_ranges())
        };
        let text = rope.to_string();
        let ranges: Vec<Range<usize>> = ranges
            .into_iter()
            .filter_map(|r| {
                if r.is_empty() {
                    rope.word_range(r.start)
                } else {
                    Some(r)
                }
            })
            .collect();
        let mut edits: Vec<(Range<usize>, String)> = ranges
            .iter()
            .filter_map(|r| {
                let new = transform_case(&text[r.clone()], case);
                (new != text[r.clone()]).then(|| (r.clone(), new))
            })
            .collect();
        if edits.is_empty() {
            return;
        }
        // 後ろから置き換えると、前の範囲はずれない。
        edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
        let mut after: Vec<Range<usize>> = Vec::new();
        let mut shift: isize = 0;
        for r in &ranges {
            let new_len = edits.iter().find(|(e, _)| e == r).map_or(r.len(), |(_, t)| t.len());
            let start = (r.start as isize + shift) as usize;
            after.push(start..start + new_len);
            shift += new_len as isize - r.len() as isize;
        }
        self.apply_edits(edits, window, cx);
        // 変えた文字を選んだままにする。
        self.state.update(cx, |s, cx| {
            for (i, r) in after.into_iter().enumerate() {
                if i == 0 {
                    s.set_selected_range(r, cx);
                } else {
                    s.add_selection(r, cx);
                }
            }
        });
    }

    pub(crate) fn toggle_line_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 印は言語の拡張機能の `line_comment`（無い言語は切り替えない）。
        let Some(mark) = crate::line_comment(&self.language, cx) else {
            return;
        };
        self.line_op(window, cx, |text, block, _| (toggle_comment(text, block, &mark), 0));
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
    fn sorts_lines_naturally_and_whole_file_without_selection() {
        let t = "b\nfile10\nfile2\na\n";
        let (r, new) = sort_lines(t, 0..0, false).unwrap();
        assert_eq!(r, 0..t.len());
        assert_eq!(new, "a\nb\nfile2\nfile10\n");
        let (_, new) = sort_lines(t, 0..0, true).unwrap();
        assert_eq!(new, "file10\nfile2\nb\na\n");
        // 2 行を選んだときはその行だけ。
        let (r, new) = sort_lines(t, 0..4, true).unwrap();
        assert_eq!((r, new.as_str()), (0..9, "file10\nb\n"));
        assert!(sort_lines("a\nb", 0..0, false).is_none());
    }

    #[test]
    fn deletes_duplicates_and_joins_lines() {
        let (_, new) = delete_duplicate_lines("a\nb\na\nc\nb", 0..0).unwrap();
        assert_eq!(new, "a\nb\nc");
        let t = "let x = foo(\n    1,\n    2\n);\n";
        let (r, new) = join_lines(t, 0..0).unwrap();
        assert_eq!(apply(t, &[(r, new)]), "let x = foo( 1,\n    2\n);\n");
        let (r, new) = join_lines(t, 0..t.len()).unwrap();
        assert_eq!(apply(t, &[(r, new)]), "let x = foo( 1, 2 );\n");
        assert!(join_lines("one", 0..0).is_none());
    }

    #[test]
    fn transforms_case() {
        assert_eq!(transform_case("hello World", Case::Upper), "HELLO WORLD");
        assert_eq!(transform_case("Hello", Case::Lower), "hello");
        assert_eq!(transform_case("hello wORLD-foo", Case::Title), "Hello World-Foo");
    }

    #[test]
    fn toggles_comments() {
        let t = "fn a() {\n    x();\n\n    y();\n}\n";
        let b = line_block(t, 9..22);
        let on = apply(t, &toggle_comment(t, b, "//"));
        assert_eq!(on, "fn a() {\n    // x();\n\n    // y();\n}\n");
        let b = line_block(&on, 9..28);
        assert_eq!(apply(&on, &toggle_comment(&on, b, "//")), t);
    }
}
