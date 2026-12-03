//! ドックに置く Core のパネル（ようこそ）。

use gpui_kit::{
    App, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
    assets::IconName,
    component::{
        Icon, Sizable as _,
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
pub enum PanelKind {
    Welcome,
}

impl PanelKind {
    fn id(self) -> &'static str {
        match self {
            PanelKind::Welcome => "nucleus.welcome",
        }
    }

    fn title_key(self) -> &'static str {
        match self {
            PanelKind::Welcome => "core.welcome.tab",
        }
    }

    fn icon(self) -> IconName {
        match self {
            PanelKind::Welcome => IconName::Atom,
        }
    }
}

pub struct CorePanel {
    kind: PanelKind,
    focus: FocusHandle,
}

impl CorePanel {
    pub fn new(kind: PanelKind, cx: &mut Context<Self>) -> Self {
        CorePanel {
            kind,
            focus: cx.focus_handle(),
        }
    }
}

impl EventEmitter<PanelEvent> for CorePanel {}

impl Focusable for CorePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for CorePanel {
    fn panel_name(&self) -> &'static str {
        self.kind.id()
    }

    /// ドックの基本パネルは閉じられない（ようこそだけ閉じられる）。
    fn closable(&self, _: &App) -> bool {
        self.kind == PanelKind::Welcome
    }
}

impl Panel for CorePanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let color = if self.kind == PanelKind::Welcome {
            cx.token(Token::PrimaryBackground)
        } else {
            cx.token(Token::ListHighlightForeground)
        };
        h_flex()
            .gap_2()
            .child(Icon::new(self.kind.icon()).small().text_color(color))
            .child(cx.t(self.kind.title_key()))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for CorePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.kind {
            PanelKind::Welcome => welcome(cx),
        }
    }
}

/// キーボードショートカットの表示（Kbd 風）。
fn kbd(keys: &str, cx: &App) -> impl IntoElement {
    div()
        .px_1p5()
        .h(px(20.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(cx.token(Token::Border))
        .bg(cx.token(Token::MutedBackground))
        .text_xs()
        .text_color(cx.token(Token::MutedForeground))
        .child(SharedString::from(keys.to_string()))
}

fn card(title_key: &str, cx: &App) -> gpui_kit::Div {
    v_flex()
        .w(px(360.))
        .p_4()
        .gap_1()
        .rounded(px(8.))
        .border_1()
        .border_color(cx.token(Token::Border))
        .bg(cx.token(Token::SidebarBackground))
        .child(
            div()
                .pb_1()
                .text_xs()
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(cx.token(Token::MutedForeground))
                .child(cx.t(title_key).to_uppercase()),
        )
}

fn action_row(
    id: &'static str,
    icon: IconName,
    label_key: &str,
    keys: Option<&str>,
    highlighted: bool,
    cx: &App,
) -> impl IntoElement {
    h_flex()
        .id(id)
        .h(px(32.))
        .px_2()
        .gap(px(10.))
        .rounded(px(6.))
        .when(highlighted, |d| d.bg(cx.token(Token::AccentBackground)))
        .hover(|d| d.bg(cx.token(Token::ListHoverBackground)))
        .child(Icon::new(icon).text_color(cx.token(Token::ListHighlightForeground)))
        .child(
            div()
                .flex_1()
                .text_sm()
                .text_color(cx.token(Token::Foreground))
                .child(cx.t(label_key)),
        )
        .when_some(keys, |d, k| d.child(kbd(k, cx)))
        .on_click(move |_, window, cx| {
            let action: Box<dyn gpui_kit::Action> = match id {
                "w-open" => Box::new(crate::OpenFolder),
                "w-new" => Box::new(crate::menus::NewFile),
                "w-clone" => Box::new(crate::menus::CloneRepository),
                _ => Box::new(crate::CommandPalette),
            };
            window.dispatch_action(action, cx)
        })
}

/// 拡張機能が足した「始める」の項目（`contributes.welcome`、1.6.0）。
fn extension_rows(cx: &App) -> Vec<gpui_kit::AnyElement> {
    let Some(store) = extension_host::ExtensionStore::get(cx) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for e in store.enabled() {
        for (i, w) in e.manifest.contributes.welcome.iter().enumerate() {
            let ext = e.manifest.id.clone();
            let title = crate::extension_bridge::command_title(&ext, &w.title, cx);
            let description = w
                .description
                .as_deref()
                .map(|d| crate::extension_bridge::command_title(&ext, d, cx));
            let command = w.command.clone();
            let icon = w.icon.clone().unwrap_or_else(|| "puzzle".into());
            rows.push(
                h_flex()
                    .id(SharedString::from(format!("w-ext-{ext}-{i}")))
                    .min_h(px(32.))
                    .py_1()
                    .px_2()
                    .gap(px(10.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(cx.token(Token::ListHoverBackground)))
                    .child(crate::extension_view::icon(&icon).text_color(cx.token(Token::ListHighlightForeground)))
                    .child(
                        v_flex()
                            .flex_1()
                            .child(div().text_sm().text_color(cx.token(Token::Foreground)).child(title))
                            .when_some(description, |d, desc| {
                                d.child(div().text_xs().text_color(cx.token(Token::MutedForeground)).child(desc))
                            }),
                    )
                    .on_click(move |_, window, cx| {
                        window.dispatch_action(
                            Box::new(crate::extension_bridge::RunExtensionCommand {
                                extension: ext.clone(),
                                command: command.clone(),
                            }),
                            cx,
                        )
                    })
                    .into_any_element(),
            );
        }
    }
    rows
}

fn welcome(cx: &App) -> gpui_kit::AnyElement {
    let start = card("core.welcome.start", cx)
        .child(action_row(
            "w-open",
            IconName::FolderOpen,
            "core.welcome.open-folder",
            Some("Ctrl+O"),
            true,
            cx,
        ))
        .child(action_row(
            "w-new",
            IconName::FileCode,
            "core.welcome.new-file",
            Some("Ctrl+N"),
            false,
            cx,
        ))
        .child(action_row(
            "w-clone",
            IconName::GitPullRequest,
            "core.welcome.clone",
            None,
            false,
            cx,
        ))
        .child(action_row(
            "w-palette",
            IconName::Command,
            "core.welcome.command-palette",
            Some("Ctrl+Shift+P"),
            false,
            cx,
        ))
        .children(extension_rows(cx));
    let rows = crate::menus::recent_rows(cx);
    let recent = card("core.welcome.recent", cx).map(|c| {
        if rows.is_empty() {
            return c.child(
                div()
                    .py_2()
                    .px_2()
                    .text_sm()
                    .text_color(cx.token(Token::MutedForeground))
                    .child(cx.t("core.welcome.no-recent")),
            );
        }
        c.children(rows.into_iter().enumerate().map(|(i, (path, name, shown))| {
            h_flex()
                .id(("recent", i))
                .h(px(32.))
                .px_2()
                .gap_2()
                .rounded_md()
                .cursor_pointer()
                .hover(|d| d.bg(cx.token(Token::AccentBackground)))
                .child(
                    Icon::new(IconName::Folder)
                        .small()
                        .text_color(cx.token(Token::ListHighlightForeground)),
                )
                .child(div().text_sm().text_color(cx.token(Token::Foreground)).child(name))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_xs()
                        .text_color(cx.token(Token::MutedForeground))
                        .child(shown),
                )
                .on_click(move |_, window, cx| {
                    window.dispatch_action(Box::new(crate::menus::OpenRecent { path: path.clone() }), cx)
                })
        }))
    });
    let tip = |keys: &str, key: &str| {
        h_flex().gap_2().child(kbd(keys, cx)).child(
            div()
                .text_xs()
                .text_color(cx.token(Token::MutedForeground))
                .child(cx.t(key)),
        )
    };

    v_flex()
        .size_full()
        .items_center()
        .pt(px(72.))
        .gap_8()
        .bg(cx.token(Token::Background))
        .child(
            v_flex()
                .items_center()
                .gap_2()
                .child(
                    Icon::new(IconName::Atom)
                        .size(px(72.))
                        .text_color(cx.token(Token::PrimaryBackground)),
                )
                .child(
                    div()
                        .text_2xl()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(cx.token(Token::AccentForeground))
                        .child(cx.t("core.app-name")),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.token(Token::MutedForeground))
                        .child(cx.t("core.welcome.tagline")),
                ),
        )
        .child(h_flex().gap_6().items_start().child(start).child(recent))
        .child(
            h_flex()
                .gap_6()
                .child(tip("Ctrl+P", "core.welcome.tip-find-file"))
                .child(tip("Ctrl+Shift+F", "core.welcome.tip-search"))
                .child(tip("Ctrl+`", "core.welcome.tip-terminal"))
                .child(tip("Ctrl+,", "core.welcome.tip-settings")),
        )
        .into_any_element()
}
