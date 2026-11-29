//! Markdown のプレビュー（Ctrl+Shift+V）。右のパネルに、いまの Markdown のファイルを描く。編集すると描き直す。

use editor::{EditorEvent, EditorPanel};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    assets::IconName,
    component::{
        Icon, Sizable as _,
        dock::{BasePanel, DockPlacement, Panel, PanelEvent, panel_handle},
        h_flex,
        text::TextView,
    },
    div,
};
use i18n::Translate as _;
use theme::{Token, TokenColors as _};

use crate::Workspace;

pub struct MarkdownPreview {
    focus: FocusHandle,
    name: SharedString,
    text: SharedString,
    _subscription: Subscription,
}

impl EventEmitter<PanelEvent> for MarkdownPreview {}

impl MarkdownPreview {
    fn new(editor: &Entity<EditorPanel>, cx: &mut Context<Self>) -> Self {
        let sub = cx.subscribe(editor, |this, editor, e: &EditorEvent, cx| {
            if matches!(e, EditorEvent::Edited) {
                this.text = editor.read(cx).text(cx).into();
                cx.notify();
            }
        });
        MarkdownPreview {
            focus: cx.focus_handle(),
            name: editor.read(cx).file_name(),
            text: editor.read(cx).text(cx).into(),
            _subscription: sub,
        }
    }
}

impl Focusable for MarkdownPreview {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for MarkdownPreview {
    fn panel_name(&self) -> &'static str {
        "nucleus.markdown-preview"
    }
}

impl Panel for MarkdownPreview {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .child(Icon::new(IconName::FileCode).small())
            .child(cx.t_args("core.markdown.preview-title", &[("file", self.name.to_string().into())]))
    }
}

impl Render for MarkdownPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("markdown-preview")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .p_4()
            .bg(cx.token(Token::Background))
            .text_color(cx.token(Token::Foreground))
            .child(TextView::markdown("markdown-preview-text", self.text.clone()))
    }
}

impl Workspace {
    /// いまのエディタが Markdown なら、右にプレビューを開く。
    pub(crate) fn open_markdown_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor(cx) else { return };
        if editor.read(cx).language().as_ref() != "markdown" {
            let msg = cx.t("core.markdown.not-markdown");
            gpui_kit::component::WindowExt::push_notification(
                window,
                gpui_kit::component::notification::Notification::info(msg),
                cx,
            );
            return;
        }
        let preview = cx.new(|cx| MarkdownPreview::new(&editor, cx));
        self.dock_area.update(cx, |a, cx| {
            a.add_panel_view(panel_handle(preview), DockPlacement::Right, None, window, cx)
        });
        if !self.dock_area.read(cx).is_dock_open(DockPlacement::Right) {
            self.toggle(DockPlacement::Right, window, cx);
        }
    }
}
