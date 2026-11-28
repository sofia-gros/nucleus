//! 公式の MiniMap Extension。エディタの右側にファイル全体の縮図を描く。
//! 見えている範囲を重ねて描き、クリック・ドラッグでその場所へ動かす。
//!
//! 表示は設定 `mode` で切り替える（拡張機能の画面の設定、1.1.0）:
//! - `blocks`: 1 行 2px、1 文字 1px の四角形（軽い）。
//! - `text`: 実際の文字を小さく描く（1 行 4px、canvas-text を使う）。
//!
//! 色はエディタが描いている構文の色をそのまま使う（API 1.4.0 の `editor-lines`）。
//!
//! 設定 `zoom`（1.2.0）で縮図そのものを拡大する（既定 1.0）。大きくすると、縮図の上で文字が読める。

use std::cell::RefCell;

use nucleus_extension_api::{
    Extension, export_extension, host, setting_str,
    ui::{DrawRect, El, PointerKind, TextLine, TextSpan, UiEvent, canvas, canvas_text, h_stack, rect},
};

/// 左の余白（px）。
const LEFT: f32 = 6.0;
/// 1 行に描く文字数の上限。
const MAX_COLUMNS: usize = 120;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Blocks,
    Text,
}

impl Mode {
    fn current() -> Mode {
        match setting_str("mode").as_deref() {
            Some("text") => Mode::Text,
            _ => Mode::Blocks,
        }
    }

    /// 縮図の幅と 1 行の高さ（px）。拡大率（設定 `zoom`）を掛ける。幅は広がりすぎないように抑える。
    fn metrics(self) -> (f32, f32) {
        let z = zoom();
        let (w, h) = match self {
            Mode::Blocks => (96.0, 2.0),
            Mode::Text => (120.0, 4.0),
        };
        ((w * z).min(MAX_WIDTH), h * z)
    }
}

/// 縮図の幅の上限（px）。
const MAX_WIDTH: f32 = 320.0;

/// 拡大率（設定 `zoom`、1.2.0）。既定は 1.0。
fn zoom() -> f32 {
    nucleus_extension_api::host::get_setting("zoom")
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|z| z.is_finite())
        .map_or(1.0, |z| z.clamp(0.5, 4.0))
}

/// 文字の大きさ（text のとき）。等幅で 1 文字はおよそ 0.6 倍の幅になる。
const TEXT_SIZE: f32 = 3.2;

#[derive(Default)]
struct State {
    hidden: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn editor_id(view: &str) -> Option<u32> {
    view.strip_prefix("minimap@")?.parse().ok()
}

/// MiniMap の上端に来るエディタの行（ファイルが長いとき、見えている範囲に合わせて縮図も動かす）。
fn offset_lines(v: &host::EditorState, rows: f32) -> f32 {
    let total = v.line_count as f32;
    if total <= rows {
        return 0.0;
    }
    let visible = (v.last_line.saturating_sub(v.first_line) + 1) as f32;
    let scrollable = (total - visible).max(1.0);
    let fraction = (v.first_line as f32 / scrollable).clamp(0.0, 1.0);
    fraction * (total - rows)
}

struct Minimap;

impl Extension for Minimap {
    fn run_command(id: String) -> Result<(), String> {
        match id.as_str() {
            "minimap.toggle" => {
                STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    s.hidden = !s.hidden;
                });
                Ok(())
            }
            other => Err(format!("unknown command `{other}`")),
        }
    }

    fn render(view: String) -> El {
        let Some(id) = editor_id(&view) else { return h_stack() };
        if STATE.with(|s| s.borrow().hidden) {
            return h_stack();
        }
        let Some(v) = host::editor_view(id) else {
            return h_stack();
        };
        let mode = Mode::current();
        let (width, _) = mode.metrics();
        let rects = draw(id, &v, mode);
        h_stack().child(canvas("map", width, rects))
    }

    fn handle_ui_event(view: String, _key: String, event: UiEvent) -> Result<(), String> {
        let (Some(id), UiEvent::Pointer(p)) = (editor_id(&view), event) else {
            return Ok(());
        };
        if p.kind == PointerKind::Up {
            return Ok(());
        }
        let Some(v) = host::editor_view(id) else { return Ok(()) };
        let (_, line_h) = Mode::current().metrics();
        let rows = p.height / line_h;
        let line = offset_lines(&v, rows) + p.y / line_h;
        // 押した場所が見えている範囲の真ん中に来るようにする。
        let half = (v.last_line.saturating_sub(v.first_line) + 1) / 2;
        let top = (line.max(0.0) as u32).saturating_sub(half);
        host::scroll_editor(id, top.min(v.line_count.saturating_sub(1)));
        Ok(())
    }
}

/// 1 行を、タブを広げた（列, 文字, 色）の並びにする。長い行は切る。
fn columns(spans: &[host::ColoredText]) -> Vec<(usize, char, &str)> {
    let mut out = Vec::new();
    for s in spans {
        for c in s.text.chars() {
            if out.len() >= MAX_COLUMNS {
                return out;
            }
            if c == '\t' {
                for _ in 0..4 {
                    out.push((out.len(), ' ', s.color.as_str()));
                }
            } else {
                out.push((out.len(), c, s.color.as_str()));
            }
        }
    }
    out
}

fn draw(id: u32, v: &host::EditorState, mode: Mode) -> Vec<DrawRect> {
    let (width, line_h) = mode.metrics();
    let height = if v.height > 0.0 { v.height } else { 800.0 };
    let rows = height / line_h;
    let top = offset_lines(v, rows);
    let first = top.floor() as u32;
    let shift = (top - first as f32) * line_h;
    let mut out = Vec::new();
    // 見えている範囲（スクロールバーのつまみの色を薄く重ねる）。
    let y = (v.first_line as f32 - top) * line_h;
    let h = (v.last_line.saturating_sub(v.first_line) + 1) as f32 * line_h;
    out.push(rect(0.0, y, width, h.max(line_h), "scrollbar.thumb.background", 0.35));
    // エディタが描いている色のまま、見える行だけを受け取る。
    let lines = host::editor_lines(id, first, first + rows as u32 + 1).unwrap_or_default();
    match mode {
        Mode::Blocks => {
            let z = line_h / 2.0;
            for (i, line) in lines.iter().enumerate() {
                let y = i as f32 * line_h - shift;
                // 空白でない文字が続くところを、その色の四角形にする。
                let cols = columns(line);
                let mut k = 0;
                while k < cols.len() {
                    if cols[k].1.is_whitespace() {
                        k += 1;
                        continue;
                    }
                    let (start, _, color) = cols[k];
                    let mut end = k;
                    while end < cols.len() && !cols[end].1.is_whitespace() && cols[end].2 == color {
                        end += 1;
                    }
                    out.push(rect(
                        LEFT + start as f32 * z,
                        y,
                        (end - k) as f32 * z,
                        line_h - 0.5 * z,
                        color,
                        0.75,
                    ));
                    k = end;
                }
            }
        }
        Mode::Text => {
            let text_lines: Vec<TextLine> = lines
                .iter()
                .enumerate()
                .filter_map(|(i, line)| {
                    let spans = text_spans(&columns(line));
                    (!spans.is_empty()).then(|| TextLine {
                        x: LEFT,
                        y: i as f32 * line_h - shift,
                        size: TEXT_SIZE * line_h / 4.0,
                        alpha: 1.0,
                        spans,
                    })
                })
                .collect();
            canvas_text("map", &text_lines);
        }
    }
    out
}

/// 同じ色の文字をまとめる（列はそろったまま）。
fn text_spans(cols: &[(usize, char, &str)]) -> Vec<TextSpan> {
    let mut out: Vec<TextSpan> = Vec::new();
    for &(_, c, color) in cols {
        match out.last_mut() {
            Some(last) if last.color == color || c == ' ' => last.text.push(c),
            _ => out.push(TextSpan {
                text: c.to_string(),
                color: color.to_string(),
            }),
        }
    }
    out
}

export_extension!(Minimap);

#[cfg(test)]
mod tests {
    use super::*;

    fn t(text: &str, color: &str) -> host::ColoredText {
        host::ColoredText {
            text: text.into(),
            color: color.into(),
        }
    }

    #[test]
    fn columns_expand_tabs_and_keep_colors() {
        let line = [t("\tlet", "#ff0000"), t(" x = 1;", "#ffffff")];
        let cols = columns(&line);
        let text: String = cols.iter().map(|c| c.1).collect();
        assert_eq!(text, "    let x = 1;");
        assert_eq!(cols[4].2, "#ff0000");
        let spans = text_spans(&cols);
        let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(joined, text);
        assert_eq!(spans[0].color, "#ff0000");
    }
}
