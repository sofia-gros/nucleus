//! 出力パネル（下ドック）: 拡張機能が `spawn-task` で動かしたコマンドの出力を、流れてくるそばから出す。
//!
//! 出どころ（チャンネル）ごとに分けて持ち、上の札で切り替える（VS Code の出力パネルの一覧にあたる）。

use gpui_kit::{
    App, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, ParentElement, Render,
    ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled, UniformListScrollHandle, Window,
    assets::IconName,
    component::{
        Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        dock::{BasePanel, Panel, PanelEvent},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use i18n::Translate as _;
use theme::{Token, TokenColors as _};

/// 1 つのチャンネルにとっておく行の数。
const MAX_LINES: usize = 20_000;

struct Channel {
    /// `<拡張機能>/<id>`。
    key: String,
    title: String,
    lines: Vec<String>,
    /// 改行で終わっていない最後の行。
    partial: String,
    running: bool,
    code: Option<i32>,
}

pub struct OutputPanel {
    focus: FocusHandle,
    channels: Vec<Channel>,
    selected: usize,
    scroll: UniformListScrollHandle,
    /// いちばん下を追いかける。
    follow: bool,
}

impl OutputPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        OutputPanel {
            focus: cx.focus_handle(),
            channels: Vec::new(),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            follow: true,
        }
    }

    /// 出力を足す。`start` なら、そのチャンネルを空にして前に出す。
    pub fn append(&mut self, key: &str, title: &str, text: &str, start: bool, cx: &mut Context<Self>) {
        let ix = match self.channels.iter().position(|c| c.key == key) {
            Some(i) => i,
            None => {
                self.channels.push(Channel {
                    key: key.to_string(),
                    title: title.to_string(),
                    lines: Vec::new(),
                    partial: String::new(),
                    running: false,
                    code: None,
                });
                self.channels.len() - 1
            }
        };
        let c = &mut self.channels[ix];
        if start {
            c.lines.clear();
            c.partial.clear();
            c.running = true;
            c.code = None;
            c.title = title.to_string();
            self.selected = ix;
            self.follow = true;
        }
        let text = strip_ansi(text);
        let mut rest = text.as_str();
        while let Some(n) = rest.find('\n') {
            let mut line = std::mem::take(&mut c.partial);
            line.push_str(rest[..n].trim_end_matches('\r'));
            // `\r` だけで行を書き直す進み具合の表示は、最後のものだけ残す。
            let line = line.rsplit('\r').next().unwrap_or_default().to_string();
            c.lines.push(line);
            rest = &rest[n + 1..];
        }
        c.partial.push_str(rest);
        if c.lines.len() > MAX_LINES {
            let cut = c.lines.len() - MAX_LINES;
            c.lines.drain(..cut);
        }
        if self.selected == ix && self.follow {
            self.scroll_to_end();
        }
        cx.notify();
    }

    pub fn finish(&mut self, key: &str, code: i32, cx: &mut Context<Self>) {
        if let Some(c) = self.channels.iter_mut().find(|c| c.key == key) {
            if !c.partial.is_empty() {
                let p = std::mem::take(&mut c.partial);
                c.lines.push(p);
            }
            c.running = false;
            c.code = Some(code);
            cx.notify();
        }
    }

    fn scroll_to_end(&self) {
        if let Some(c) = self.channels.get(self.selected) {
            let n = c.lines.len() + usize::from(!c.partial.is_empty());
            if n > 0 {
                self.scroll.scroll_to_item(n - 1, ScrollStrategy::Bottom);
            }
        }
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = ix;
        self.follow = true;
        self.scroll_to_end();
        cx.notify();
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = self.channels.get_mut(self.selected) {
            c.lines.clear();
            c.partial.clear();
        }
        cx.notify();
    }

    fn render_line(&self, ix: usize, cx: &App) -> impl IntoElement + use<> {
        let c = &self.channels[self.selected];
        let text = c.lines.get(ix).map(String::as_str).unwrap_or(&c.partial).to_string();
        let lower = text.trim_start().to_ascii_lowercase();
        let color = if lower.starts_with("error") || lower.contains("] error") || lower.starts_with("failed") {
            Token::HighlightError
        } else if lower.starts_with("warning") || lower.contains("] warn") {
            Token::HighlightWarning
        } else if lower.starts_with("> ") && ix == 0 {
            Token::MutedForeground
        } else {
            Token::Foreground
        };
        div()
            .id(("output-line", ix))
            .h(px(18.))
            .px_3()
            .whitespace_nowrap()
            .font_family("JetBrains Mono")
            .text_size(px(12.5))
            .text_color(cx.token(color))
            .child(SharedString::from(text))
    }
}

/// 端末の色などの制御文字（`ESC [ ... 文字`）を取り除く。
pub(crate) fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            } else {
                chars.next();
            }
            continue;
        }
        out.push(c);
    }
    out
}

impl EventEmitter<PanelEvent> for OutputPanel {}

impl Focusable for OutputPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for OutputPanel {
    fn panel_name(&self) -> &'static str {
        "nucleus.output"
    }

    fn closable(&self, _: &App) -> bool {
        false
    }
}

impl Panel for OutputPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.channels.iter().any(|c| c.running);
        h_flex()
            .gap_2()
            .child(
                Icon::new(if running {
                    IconName::LoaderCircle
                } else {
                    IconName::ScrollText
                })
                .small()
                .text_color(cx.token(Token::ListHighlightForeground)),
            )
            .child(cx.t("core.panel.output"))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for OutputPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.channels.is_empty() {
            return v_flex()
                .id("output")
                .track_focus(&self.focus)
                .size_full()
                .bg(cx.token(Token::Background))
                .child(
                    div()
                        .p_3()
                        .text_sm()
                        .text_color(cx.token(Token::MutedForeground))
                        .child(cx.t("core.output.none")),
                );
        }
        let selected = self.selected.min(self.channels.len() - 1);
        self.selected = selected;
        let c = &self.channels[selected];
        let rows = c.lines.len() + usize::from(!c.partial.is_empty());
        let status: SharedString = match (c.running, c.code) {
            (true, _) => cx.t("core.output.running"),
            (false, Some(0)) => cx.t("core.output.done"),
            (false, Some(code)) => cx.t_args("core.output.failed", &[("code", code.to_string().into())]),
            (false, None) => SharedString::default(),
        };
        let status_color = match (c.running, c.code) {
            (false, Some(code)) if code != 0 => Token::HighlightError,
            _ => Token::MutedForeground,
        };
        let tabs =
            h_flex()
                .gap_1()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .children(self.channels.iter().enumerate().map(|(i, ch)| {
                    let active = i == selected;
                    h_flex()
                        .id(("output-channel", i))
                        .h(px(22.))
                        .px_2()
                        .gap_1()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .text_xs()
                        .when(active, |d| d.bg(cx.token(Token::AccentBackground)))
                        .hover(|d| d.bg(cx.token(Token::ListHoverBackground)))
                        .text_color(cx.token(if active {
                            Token::Foreground
                        } else {
                            Token::MutedForeground
                        }))
                        .when(ch.running, |d| {
                            d.child(
                                Icon::new(IconName::LoaderCircle)
                                    .size(px(12.))
                                    .text_color(cx.token(Token::HighlightInfo)),
                            )
                        })
                        .when(!ch.running && ch.code.is_some_and(|c| c != 0), |d| {
                            d.child(
                                Icon::new(IconName::CircleX)
                                    .size(px(12.))
                                    .text_color(cx.token(Token::HighlightError)),
                            )
                        })
                        .child(SharedString::from(ch.title.clone()))
                        .on_click(cx.listener(move |this, _, _, cx| this.select(i, cx)))
                }));
        v_flex()
            .id("output")
            .track_focus(&self.focus)
            .size_full()
            .bg(cx.token(Token::Background))
            .child(
                h_flex()
                    .h(px(30.))
                    .px_2()
                    .gap_2()
                    .border_b_1()
                    .border_color(cx.token(Token::Border))
                    .child(tabs)
                    .child(div().text_xs().text_color(cx.token(status_color)).child(status))
                    .child(
                        Button::new("output-follow")
                            .icon(IconName::ArrowDownToLine)
                            .ghost()
                            .xsmall()
                            .toggled(self.follow)
                            .tooltip(cx.t("core.output.follow"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.follow = !this.follow;
                                if this.follow {
                                    this.scroll_to_end();
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("output-clear")
                            .icon(IconName::Eraser)
                            .ghost()
                            .xsmall()
                            .tooltip(cx.t("core.output.clear"))
                            .on_click(cx.listener(|this, _, _, cx| this.clear(cx))),
                    ),
            )
            .child(
                uniform_list(
                    "output-lines",
                    rows,
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        range.map(|ix| this.render_line(ix, cx)).collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.scroll)
                .py_1()
                .flex_1()
                .min_h_0(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::strip_ansi;

    #[test]
    fn removes_color_codes() {
        assert_eq!(strip_ansi("\u{1b}[1;31merror\u{1b}[0m: x"), "error: x");
        assert_eq!(strip_ansi("plain"), "plain");
    }
}
