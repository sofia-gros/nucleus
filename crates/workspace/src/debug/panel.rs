//! デバッグのパネル（副サイドバー）: 操作のボタン、コールスタック、変数、ブレークポイント、式の評価。
//! 中身は Workspace が入れる（ここは並べて描き、押されたことを知らせるだけ）。

use std::path::PathBuf;

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled, Window,
    assets::IconName,
    component::{
        Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        dock::{BasePanel, Panel, PanelEvent},
        h_flex,
        input::{InputEvent, InputState},
        v_flex,
    },
    div, px,
};
use i18n::Translate as _;
use theme::{Token, TokenColors as _};

/// デバッグの様子。
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Status {
    Idle,
    Starting,
    Running,
    /// 止まっている（理由: `breakpoint`・`step` など）。
    Stopped(String),
}

/// 操作（ボタンとキー）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Start,
    Continue,
    Pause,
    StepOver,
    StepIn,
    StepOut,
    Restart,
    Stop,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FrameRow {
    pub name: String,
    /// ファイルの名前と行（`main.py:12`）。
    pub place: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VarRow {
    pub depth: usize,
    pub name: String,
    pub value: String,
    /// 0 より大きければ開ける（子の変数がある）。
    pub reference: i64,
    pub expanded: bool,
    /// スコープ（Locals など）の見出し。
    pub scope: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BreakpointRow {
    pub path: PathBuf,
    /// 0 から数える。
    pub line: usize,
    pub verified: bool,
}

pub(crate) enum DebugPanelEvent {
    Command(Command),
    SelectFrame(usize),
    ToggleVariable(usize),
    OpenBreakpoint(PathBuf, usize),
    RemoveBreakpoint(PathBuf, usize),
    Evaluate(String),
}

pub(crate) struct DebugPanel {
    focus: FocusHandle,
    pub status: Status,
    /// 動かしている構成の名前。
    pub name: Option<String>,
    pub frames: Vec<FrameRow>,
    pub selected_frame: usize,
    pub variables: Vec<VarRow>,
    pub breakpoints: Vec<BreakpointRow>,
    /// デバッガーの拡張機能が入っているか（無ければ案内を出す）。
    pub available: bool,
    input: Entity<InputState>,
    _subscription: gpui_kit::Subscription,
}

impl EventEmitter<PanelEvent> for DebugPanel {}
impl EventEmitter<DebugPanelEvent> for DebugPanel {}

impl DebugPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(cx.t("core.debug.evaluate-placeholder")));
        let sub = cx.subscribe_in(&input, window, |this, input, e: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = e {
                let text = input.read(cx).value().trim().to_string();
                if !text.is_empty() && matches!(this.status, Status::Stopped(_)) {
                    input.update(cx, |s, cx| s.set_value("", window, cx));
                    cx.emit(DebugPanelEvent::Evaluate(text));
                }
            }
        });
        DebugPanel {
            focus: cx.focus_handle(),
            status: Status::Idle,
            name: None,
            frames: Vec::new(),
            selected_frame: 0,
            variables: Vec::new(),
            breakpoints: Vec::new(),
            available: false,
            input,
            _subscription: sub,
        }
    }

    /// 止まっていない間は、コールスタックと変数を出さない。
    pub fn clear_stopped(&mut self, cx: &mut Context<Self>) {
        self.frames.clear();
        self.variables.clear();
        self.selected_frame = 0;
        cx.notify();
    }
}

impl Focusable for DebugPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for DebugPanel {
    fn panel_name(&self) -> &'static str {
        "nucleus.debug"
    }
}

impl Panel for DebugPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .child(Icon::new(IconName::Bug).small())
            .child(cx.t("core.panel.debug"))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl DebugPanel {
    fn tool(
        &self,
        id: &'static str,
        icon: IconName,
        tip: &str,
        command: Command,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        Button::new(id)
            .icon(icon)
            .ghost()
            .xsmall()
            .tooltip(cx.t(tip))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(DebugPanelEvent::Command(command))))
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = h_flex().gap_1();
        match self.status {
            Status::Idle => {
                row = row.child(self.tool("debug-start", IconName::BugPlay, "core.debug.start", Command::Start, cx));
            }
            Status::Starting | Status::Running => {
                row = row
                    .child(self.tool("debug-pause", IconName::Pause, "core.debug.pause", Command::Pause, cx))
                    .child(self.tool(
                        "debug-restart",
                        IconName::RotateCw,
                        "core.debug.restart",
                        Command::Restart,
                        cx,
                    ))
                    .child(self.tool("debug-stop", IconName::CircleStop, "core.debug.stop", Command::Stop, cx));
            }
            Status::Stopped(_) => {
                row = row
                    .child(self.tool(
                        "debug-continue",
                        IconName::Play,
                        "core.debug.continue",
                        Command::Continue,
                        cx,
                    ))
                    .child(self.tool(
                        "debug-step-over",
                        IconName::Redo,
                        "core.debug.step-over",
                        Command::StepOver,
                        cx,
                    ))
                    .child(self.tool(
                        "debug-step-in",
                        IconName::ArrowDownToDot,
                        "core.debug.step-in",
                        Command::StepIn,
                        cx,
                    ))
                    .child(self.tool(
                        "debug-step-out",
                        IconName::ArrowUpFromDot,
                        "core.debug.step-out",
                        Command::StepOut,
                        cx,
                    ))
                    .child(self.tool(
                        "debug-restart",
                        IconName::RotateCw,
                        "core.debug.restart",
                        Command::Restart,
                        cx,
                    ))
                    .child(self.tool("debug-stop", IconName::CircleStop, "core.debug.stop", Command::Stop, cx));
            }
        }
        let status = match &self.status {
            Status::Idle => cx.t("core.debug.status-idle"),
            Status::Starting => cx.t("core.debug.status-starting"),
            Status::Running => cx.t("core.debug.status-running"),
            Status::Stopped(reason) => cx.t_args("core.debug.status-stopped", &[("reason", reason.clone().into())]),
        };
        h_flex()
            .h(px(30.))
            .px_2()
            .gap_2()
            .border_b_1()
            .border_color(cx.token(Token::Border))
            .child(row)
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_xs()
                    .text_color(cx.token(Token::MutedForeground))
                    .child(status),
            )
    }

    fn heading(&self, key: &str, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .pt_2()
            .pb_1()
            .text_xs()
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .text_color(cx.token(Token::MutedForeground))
            .child(cx.t(key))
    }

    fn note(&self, key: &str, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .pb_1()
            .text_xs()
            .text_color(cx.token(Token::MutedForeground))
            .child(cx.t(key))
    }

    fn row_base(id: (&'static str, usize), cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        h_flex()
            .id(id)
            .min_h(px(22.))
            .px_3()
            .gap_2()
            .text_sm()
            .cursor_pointer()
            .hover(|d| d.bg(cx.token(Token::ListHoverBackground)))
    }

    fn frames_view(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        if self.frames.is_empty() {
            return self.note("core.debug.no-frames", cx).into_any_element();
        }
        let muted = cx.token(Token::MutedForeground);
        let selected_bg = cx.token(Token::ListActiveBackground);
        let rows = self.frames.iter().enumerate().map(|(i, f)| {
            Self::row_base(("debug-frame", i), cx)
                .when(i == self.selected_frame, |d| d.bg(selected_bg))
                .child(div().flex_none().child(f.name.clone()))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_xs()
                        .text_color(muted)
                        .child(f.place.clone()),
                )
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(DebugPanelEvent::SelectFrame(i))))
        });
        v_flex().children(rows).into_any_element()
    }

    fn variables_view(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        if self.variables.is_empty() {
            return self.note("core.debug.no-variables", cx).into_any_element();
        }
        let muted = cx.token(Token::MutedForeground);
        let name_color = cx.token(Token::ListHighlightForeground);
        let rows = self.variables.iter().enumerate().map(|(i, v)| {
            let arrow = match (v.reference > 0, v.expanded) {
                (false, _) => None,
                (true, true) => Some(IconName::ChevronDown),
                (true, false) => Some(IconName::ChevronRight),
            };
            Self::row_base(("debug-var", i), cx)
                .pl(px(8. + v.depth as f32 * 14.))
                .child(
                    div()
                        .w(px(14.))
                        .flex_none()
                        .children(arrow.map(|a| Icon::new(a).xsmall().text_color(muted))),
                )
                .child(
                    div()
                        .flex_none()
                        .when(v.scope, |d| d.font_weight(gpui_kit::FontWeight::MEDIUM))
                        .when(!v.scope, |d| d.text_color(name_color))
                        .child(v.name.clone()),
                )
                .when(!v.scope, |d| {
                    d.child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .font_family(cx.theme_mono_font())
                            .text_xs()
                            .child(v.value.clone()),
                    )
                })
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(DebugPanelEvent::ToggleVariable(i))))
        });
        v_flex().children(rows.collect::<Vec<_>>()).into_any_element()
    }

    fn breakpoints_view(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        if self.breakpoints.is_empty() {
            return self.note("core.debug.no-breakpoints", cx).into_any_element();
        }
        let muted = cx.token(Token::MutedForeground);
        let dot = cx.token(Token::DangerBackground);
        let rows = self.breakpoints.iter().enumerate().map(|(i, b)| {
            let name = b
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (open_path, remove_path, line) = (b.path.clone(), b.path.clone(), b.line);
            Self::row_base(("debug-bp", i), cx)
                .child(
                    div()
                        .size(px(8.))
                        .flex_none()
                        .rounded_full()
                        .bg(dot)
                        .when(!b.verified, |d| d.opacity(0.4)),
                )
                .child(div().flex_1().min_w_0().child(format!("{name}:{}", line + 1)))
                .child(
                    Button::new(("debug-bp-remove", i))
                        .icon(IconName::X)
                        .ghost()
                        .xsmall()
                        .text_color(muted)
                        .tooltip(cx.t("core.debug.remove-breakpoint"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(DebugPanelEvent::RemoveBreakpoint(remove_path.clone(), line))
                        })),
                )
                .on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(DebugPanelEvent::OpenBreakpoint(open_path.clone(), line))),
                )
        });
        v_flex().children(rows.collect::<Vec<_>>()).into_any_element()
    }
}

use gpui_kit::prelude::FluentBuilder as _;

trait MonoFont {
    fn theme_mono_font(&self) -> SharedString;
}

impl<T> MonoFont for Context<'_, T> {
    fn theme_mono_font(&self) -> SharedString {
        settings::ActiveSettings::get(self).editor.font_family.clone().into()
    }
}

impl Render for DebugPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if !self.available {
            v_flex()
                .child(self.heading("core.panel.debug", cx))
                .child(self.note("core.debug.no-debugger", cx))
                .into_any_element()
        } else {
            v_flex()
                .children(self.name.clone().map(|n| {
                    div()
                        .px_3()
                        .pt_2()
                        .text_xs()
                        .text_color(cx.token(Token::Foreground))
                        .child(n)
                }))
                .child(self.heading("core.debug.call-stack", cx))
                .child(self.frames_view(cx))
                .child(self.heading("core.debug.variables", cx))
                .child(self.variables_view(cx))
                .child(self.heading("core.debug.breakpoints", cx))
                .child(self.breakpoints_view(cx))
                .into_any_element()
        };
        v_flex()
            .id("debug")
            .track_focus(&self.focus)
            .size_full()
            .bg(cx.token(Token::SidebarBackground))
            .child(self.toolbar(cx))
            .child(
                div()
                    .id("debug-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb_2()
                    .child(body),
            )
            .when(matches!(self.status, Status::Stopped(_)), |d| {
                d.child(
                    div()
                        .p_2()
                        .border_t_1()
                        .border_color(cx.token(Token::Border))
                        .child(editor::fields::input(&self.input, window, cx).small()),
                )
            })
    }
}
