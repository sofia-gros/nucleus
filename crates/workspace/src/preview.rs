//! プレビュー（Ctrl+Shift+V）。いまのファイルを隣のタブに描く。編集すると描き直す。
//!
//! どの言語をどう描くかは拡張機能の `contributes.previews`（Markdown なら Markdown の拡張機能）。
//! Core は描く仕組み（`markdown`・`html`）だけを持つ。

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

pub struct Preview {
    focus: FocusHandle,
    /// 描き方（`markdown`・`html`）。
    format: SharedString,
    name: SharedString,
    /// リンクの基準（Markdown のファイルのあるフォルダ）と、リンクを開く先。
    dir: std::path::PathBuf,
    workspace: gpui_kit::WeakEntity<Workspace>,
    text: SharedString,
    _subscription: Subscription,
}

impl EventEmitter<PanelEvent> for Preview {}

impl Preview {
    fn new(
        editor: &Entity<EditorPanel>,
        format: SharedString,
        workspace: gpui_kit::WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        let sub = cx.subscribe(editor, |this, editor, e: &EditorEvent, cx| {
            if matches!(e, EditorEvent::Edited) {
                this.text = editor.read(cx).text(cx).into();
                cx.notify();
            }
        });
        Preview {
            focus: cx.focus_handle(),
            format,
            name: editor.read(cx).file_name(),
            dir: editor
                .read(cx)
                .path()
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_default(),
            workspace,
            text: editor.read(cx).text(cx).into(),
            _subscription: sub,
        }
    }
}

impl Focusable for Preview {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for Preview {
    fn panel_name(&self) -> &'static str {
        "nucleus.preview"
    }
}

impl Panel for Preview {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .child(Icon::new(IconName::FileCode).small())
            .child(cx.t_args("core.preview.title", &[("file", self.name.to_string().into())]))
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("preview")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .p_4()
            .bg(cx.token(Token::Background))
            .text_color(cx.token(Token::Foreground))
            .child({
                let (dir, workspace) = (self.dir.clone(), self.workspace.clone());
                let view = if self.format.as_ref() == "html" {
                    TextView::html("preview-text", self.text.clone())
                } else {
                    TextView::markdown("preview-text", self.text.clone())
                };
                view.on_link_click(move |url, _, window, cx| {
                    // http(s) などは外で開く。それ以外（docs/2.md など）は、このファイルからの場所として開く。
                    if url.contains("://") || url.starts_with("mailto:") {
                        cx.open_url(url);
                        return;
                    }
                    let target = url.split('#').next().unwrap_or_default();
                    if target.is_empty() {
                        return;
                    }
                    let target = percent_decode(target);
                    let path = normalize(&dir.join(target));
                    workspace.update(cx, |w, cx| w.open_link_target(path, window, cx)).ok();
                })
            })
    }
}

/// その言語を描く形（有効な拡張機能の `contributes.previews` から）。無ければ `None`。
fn preview_format(language: &str, cx: &App) -> Option<SharedString> {
    let store = extension_host::ExtensionStore::get(cx)?;
    store.enabled().find_map(|e| {
        e.manifest
            .contributes
            .previews
            .iter()
            .find(|p| p.languages.iter().any(|l| l == language))
            .map(|p| SharedString::from(p.format.clone()))
    })
}

impl Workspace {
    /// いまのエディタの言語にプレビューがあれば、隣のタブに開く。
    pub(crate) fn open_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor(cx) else { return };
        let language = editor.read(cx).language().to_string();
        let Some(format) = preview_format(&language, cx) else {
            let msg = cx.t("core.preview.unavailable");
            gpui_kit::component::WindowExt::push_notification(
                window,
                gpui_kit::component::notification::Notification::info(msg),
                cx,
            );
            return;
        };
        let workspace = cx.entity().downgrade();
        let preview = cx.new(|cx| Preview::new(&editor, format, workspace, cx));
        // エディタと同じ並び（タブ）で開く。
        self.dock_area.update(cx, |a, cx| {
            a.add_panel_view(panel_handle(preview), DockPlacement::Center, None, window, cx)
        });
    }

    /// プレビューのリンクの先を開く。その言語にもプレビューがあれば、それも開く。
    pub(crate) fn open_link_target(&mut self, path: std::path::PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file(path.clone(), window, cx);
        // 開いて読み込みが済んでから、言語を見てプレビューも開く。
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..50 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                let opened = this
                    .update_in(cx, |this, window, cx| {
                        let Some(editor) = this.editors.get(&path).and_then(|e| e.upgrade()) else {
                            return false;
                        };
                        let language = editor.read(cx).language().to_string();
                        if preview_format(&language, cx).is_some() {
                            this.open_file(path.clone(), window, cx);
                            this.open_preview(window, cx);
                        }
                        true
                    })
                    .unwrap_or(true);
                if opened {
                    break;
                }
            }
        })
        .detach();
    }
}

/// `%20` などを元の文字に戻す。
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `a/./b/../c` を `a/c` にする（ファイルがなくてもよい）。
fn normalize(path: &std::path::Path) -> std::path::PathBuf {
    let mut out = std::path::PathBuf::new();
    for c in path.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_links() {
        assert_eq!(percent_decode("a%20b.md"), "a b.md");
        assert_eq!(
            normalize(std::path::Path::new("/p/docs/./../docs/2.md")),
            std::path::PathBuf::from("/p/docs/2.md")
        );
    }
}
