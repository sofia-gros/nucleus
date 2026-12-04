//! テストのパネル（副サイドバー）: すべて動かす・探し直すボタン、結果の数、ファイル → まとまり → テストの木。
//! 中身は Workspace が入れる（ここは並べて描き、押されたことを知らせるだけ）。

use gpui_kit::{
    App, Context, EventEmitter, FocusHandle, Focusable, Hsla, InteractiveElement as _, IntoElement, ParentElement,
    Render, StatefulInteractiveElement as _, Styled, Window,
    assets::IconName,
    component::{
        Disableable as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        dock::{BasePanel, Panel, PanelEvent},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use i18n::Translate as _;
use theme::{Token, TokenColors as _};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    /// まだ動かしていない。
    Idle,
    Running,
    Passed,
    Failed,
    Skipped,
    /// 動かしたが、結果が読めなかった（コマンドが失敗した）。
    Unknown,
}

impl Status {
    /// まとまりの結果: 動いているもの → 失敗 → 分からない → 通った（全部が通ったか飛ばした）→ まだ。
    pub fn combine(all: &[Status]) -> Status {
        let has = |s: Status| all.contains(&s);
        if has(Status::Running) {
            Status::Running
        } else if has(Status::Failed) {
            Status::Failed
        } else if has(Status::Unknown) {
            Status::Unknown
        } else if !all.is_empty() && all.iter().all(|s| matches!(s, Status::Passed | Status::Skipped)) {
            if has(Status::Passed) {
                Status::Passed
            } else {
                Status::Skipped
            }
        } else {
            Status::Idle
        }
    }
}

/// 何を動かすか。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    All,
    /// プロジェクトからの相対パス。
    File(String),
    /// 相対パスとテストの `id`。
    Test(String, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowKind {
    File,
    Suite,
    Test,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub kind: RowKind,
    pub depth: usize,
    pub label: String,
    pub status: Status,
    /// 行の ▶ で動かすもの。
    pub scope: Scope,
    pub rel: String,
    /// 押したときに開く行（0 から）。
    pub line: usize,
}

pub(crate) enum TestPanelEvent {
    Run(Scope),
    Refresh,
    Open(String, usize),
}

pub(crate) struct TestPanel {
    focus: FocusHandle,
    pub rows: Vec<Row>,
    /// テストの拡張機能が入っているか（無ければ案内を出す）。
    pub available: bool,
    pub discovering: bool,
    pub running: bool,
    /// (通った数, 失敗した数)
    pub summary: (usize, usize),
}

impl EventEmitter<PanelEvent> for TestPanel {}
impl EventEmitter<TestPanelEvent> for TestPanel {}

impl TestPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        TestPanel {
            focus: cx.focus_handle(),
            rows: Vec::new(),
            available: false,
            discovering: false,
            running: false,
            summary: (0, 0),
        }
    }
}

impl Focusable for TestPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for TestPanel {
    fn panel_name(&self) -> &'static str {
        "nucleus.test"
    }
}

impl Panel for TestPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .child(Icon::new(IconName::FlaskConical).small())
            .child(cx.t("core.panel.test"))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

/// 結果の印と色。
fn status_icon(status: Status, cx: &App) -> (IconName, Hsla) {
    match status {
        Status::Idle => (IconName::Circle, cx.token(Token::MutedForeground)),
        Status::Running => (IconName::LoaderCircle, cx.token(Token::HighlightModified)),
        Status::Passed => (IconName::CircleCheck, cx.token(Token::HighlightCreated)),
        Status::Failed => (IconName::CircleX, cx.token(Token::HighlightError)),
        Status::Skipped => (IconName::CircleSlash, cx.token(Token::MutedForeground)),
        Status::Unknown => (IconName::CircleQuestionMark, cx.token(Token::HighlightModified)),
    }
}

impl TestPanel {
    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.running || self.discovering;
        let summary = if self.discovering {
            cx.t("core.test.discovering").to_string()
        } else if self.running {
            cx.t("core.test.running").to_string()
        } else {
            let (p, f) = self.summary;
            cx.t_args(
                "core.test.summary",
                &[("passed", (p as i64).into()), ("failed", (f as i64).into())],
            )
            .to_string()
        };
        h_flex()
            .h(px(30.))
            .px_2()
            .gap_1()
            .border_b_1()
            .border_color(cx.token(Token::Border))
            .child(
                Button::new("test-run-all")
                    .icon(IconName::Play)
                    .ghost()
                    .xsmall()
                    .disabled(busy || self.rows.is_empty())
                    .tooltip(cx.t("core.test.run-all"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(TestPanelEvent::Run(Scope::All)))),
            )
            .child(
                Button::new("test-refresh")
                    .icon(IconName::RefreshCw)
                    .ghost()
                    .xsmall()
                    .disabled(busy)
                    .tooltip(cx.t("core.test.refresh"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(TestPanelEvent::Refresh))),
            )
            .child(
                div()
                    .ml_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_xs()
                    .text_color(cx.token(Token::MutedForeground))
                    .child(summary),
            )
    }

    fn note(&self, key: &str, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_2()
            .text_xs()
            .text_color(cx.token(Token::MutedForeground))
            .child(cx.t(key))
    }

    fn rows_view(&self, cx: &mut Context<Self>) -> Vec<gpui_kit::AnyElement> {
        let muted = cx.token(Token::MutedForeground);
        let hover = cx.token(Token::ListHoverBackground);
        let busy = self.running;
        self.rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let (icon, color) = status_icon(r.status, cx);
                let (open_rel, line, scope) = (r.rel.clone(), r.line, r.scope.clone());
                let label = match r.kind {
                    RowKind::File => {
                        // ファイルは名前を先に、場所を薄く。
                        let (dir, name) = r.label.rsplit_once('/').unwrap_or(("", &r.label));
                        h_flex()
                            .gap_1p5()
                            .min_w_0()
                            .child(
                                div()
                                    .flex_none()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .child(name.to_string()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(dir.to_string()),
                            )
                            .into_any_element()
                    }
                    RowKind::Suite => div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .child(r.label.clone())
                        .into_any_element(),
                    RowKind::Test => div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(r.label.clone())
                        .into_any_element(),
                };
                let group = format!("test-row-{i}");
                h_flex()
                    .id(("test-row", i))
                    .group(group.clone())
                    .min_h(px(24.))
                    .pl(px(10. + r.depth as f32 * 14.))
                    .pr_1()
                    .gap_1p5()
                    .text_sm()
                    .cursor_pointer()
                    .hover(|d| d.bg(hover))
                    .when(r.kind == RowKind::File && i > 0, |d| d.mt_1())
                    .child(Icon::new(icon).xsmall().text_color(color).flex_none())
                    .child(div().flex_1().min_w_0().child(label))
                    .child(
                        div().flex_none().invisible().group_hover(group, |d| d.visible()).child(
                            Button::new(("test-run", i))
                                .icon(IconName::Play)
                                .ghost()
                                .xsmall()
                                .disabled(busy)
                                .tooltip(cx.t("core.test.run"))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(TestPanelEvent::Run(scope.clone()))
                                })),
                        ),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(TestPanelEvent::Open(open_rel.clone(), line))))
                    .into_any_element()
            })
            .collect()
    }
}

impl Render for TestPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body: Vec<gpui_kit::AnyElement> = if !self.available {
            vec![self.note("core.test.no-runner", cx).into_any_element()]
        } else if self.rows.is_empty() && !self.discovering {
            vec![self.note("core.test.no-tests", cx).into_any_element()]
        } else {
            self.rows_view(cx)
        };
        v_flex()
            .id("test")
            .track_focus(&self.focus)
            .size_full()
            .bg(cx.token(Token::SidebarBackground))
            .child(self.toolbar(cx))
            .child(
                div()
                    .id("test-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .py_1()
                    .children(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::Status::*;
    use super::*;

    #[test]
    fn a_group_shows_its_worst_result() {
        assert_eq!(Status::combine(&[Passed, Failed, Idle]), Failed);
        assert_eq!(Status::combine(&[Passed, Skipped]), Passed);
        assert_eq!(Status::combine(&[Passed, Idle]), Idle);
        assert_eq!(Status::combine(&[Passed, Running]), Running);
        assert_eq!(Status::combine(&[]), Idle);
    }
}
