//! 言語サーバーを使う操作: 名前の変更（F2）と、使われている場所を探す（Shift+F12）。

use std::{collections::HashMap, path::PathBuf};

use gpui_kit::{
    AppContext as _, Context, ParentElement as _, Styled as _, Window,
    component::{
        Sizable as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        input::InputState,
        notification::Notification,
        v_flex,
    },
    div,
};
use i18n::Translate as _;
use lsp_types::{OneOf, Position, TextEdit, Uri, WorkspaceEdit};
use remote::RemoteExt as _;
use theme::{Token, TokenColors as _};

use crate::Workspace;

/// カーソルのある言葉（英数字と _）の範囲。
fn word_at(text: &str, offset: usize) -> std::ops::Range<usize> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let start = text[..offset.min(text.len())]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(offset, |(i, _)| i);
    let end = text[offset.min(text.len())..]
        .char_indices()
        .find(|(_, c)| !is_word(*c))
        .map_or(text.len(), |(i, _)| offset + i);
    start..end
}

/// WorkspaceEdit を、ファイルごとの置き換えにまとめる。
fn edits_by_file(edit: WorkspaceEdit) -> Vec<(PathBuf, Vec<TextEdit>)> {
    let mut out: HashMap<PathBuf, Vec<TextEdit>> = HashMap::new();
    let mut add = |uri: &Uri, edits: Vec<TextEdit>| {
        if let Some(path) = lsp::uri_to_path(uri) {
            out.entry(path).or_default().extend(edits);
        }
    };
    #[allow(clippy::mutable_key_type)]
    for (uri, edits) in edit.changes.unwrap_or_default() {
        add(&uri, edits);
    }
    if let Some(lsp_types::DocumentChanges::Edits(docs)) = edit.document_changes {
        for d in docs {
            let edits = d
                .edits
                .into_iter()
                .map(|e| match e {
                    OneOf::Left(t) => t,
                    OneOf::Right(a) => a.text_edit,
                })
                .collect();
            add(&d.text_document.uri, edits);
        }
    }
    out.into_iter().collect()
}

/// 言語サーバーの置き換えを、`text` のバイトの置き換え（後ろから順）にする。
fn to_byte_edits(text: &str, edits: Vec<TextEdit>, utf32: bool) -> Vec<(std::ops::Range<usize>, String)> {
    let rope = gpui_kit::component::input::Rope::from(text);
    let mut out: Vec<_> = edits
        .into_iter()
        .map(|e| {
            let start = crate::language_support::lsp_offset(&rope, e.range.start, utf32);
            let end = crate::language_support::lsp_offset(&rope, e.range.end, utf32);
            (start..end, e.new_text)
        })
        .collect();
    out.sort_by_key(|e| std::cmp::Reverse(e.0.start));
    out
}

/// コードアクション（言語サーバーの直し方の案）。
pub(crate) struct LspCodeActions {
    pub doc: std::rc::Rc<crate::language_support::DocSync>,
    pub workspace: gpui_kit::WeakEntity<Workspace>,
}

impl gpui_kit::component::input::CodeActionProvider for LspCodeActions {
    fn id(&self) -> gpui_kit::SharedString {
        "lsp".into()
    }

    fn code_actions(
        &self,
        state: gpui_kit::Entity<gpui_kit::component::input::EditorState>,
        range: std::ops::Range<usize>,
        _: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> gpui_kit::Task<anyhow::Result<Vec<lsp_types::CodeAction>>> {
        let rope = state.read(cx).text().clone();
        self.doc.sync(&rope);
        let start = self.doc.position(&rope, range.start);
        let end = self.doc.position(&rope, range.end);
        let params = lsp_types::CodeActionParams {
            text_document: self.doc.text_position(&rope, range.start).text_document,
            range: lsp_types::Range { start, end },
            context: lsp_types::CodeActionContext::default(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let server = self.doc.server.clone();
        cx.background_spawn(async move {
            let items = server
                .request::<lsp_types::request::CodeActionRequest>(params)
                .await?
                .unwrap_or_default();
            // コマンドだけのもの（サーバーで動かすもの）は、いまは扱わない。
            Ok(items
                .into_iter()
                .filter_map(|a| match a {
                    lsp_types::CodeActionOrCommand::CodeAction(a) => Some(a),
                    lsp_types::CodeActionOrCommand::Command(_) => None,
                })
                .collect())
        })
    }

    fn perform_code_action(
        &self,
        _: gpui_kit::Entity<gpui_kit::component::input::EditorState>,
        action: lsp_types::CodeAction,
        _: bool,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> gpui_kit::Task<anyhow::Result<()>> {
        let server = self.doc.server.clone();
        let workspace = self.workspace.clone();
        // 中身（edit）がなければ、言語サーバーに埋めてもらう（codeAction/resolve）。
        let resolve = cx.background_spawn(async move {
            if action.edit.is_some() {
                return Ok(action);
            }
            server
                .request::<lsp_types::request::CodeActionResolveRequest>(action)
                .await
        });
        window.spawn(cx, async move |cx| {
            let action = resolve.await?;
            if let Some(edit) = action.edit {
                cx.update(|window, cx| {
                    workspace
                        .update(cx, |w, cx| w.apply_workspace_edit_quiet(edit, window, cx))
                        .ok();
                })
                .ok();
            }
            Ok(())
        })
    }
}

impl Workspace {
    /// 文書を整形する（Shift+Alt+F）。言語サーバーが整形できなければ知らせる。
    pub(crate) fn format_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor(cx) else { return };
        let path = editor.read(cx).path().to_path_buf();
        let Some(task) = self.format_task(&path, cx) else {
            let msg = if self.trusted() {
                cx.t("core.format.not-available")
            } else {
                cx.t("core.trust.blocked")
            };
            window.push_notification(Notification::info(msg), cx);
            return;
        };
        let weak = editor.downgrade();
        cx.spawn_in(window, async move |_, cx| match task.await {
            Ok(edits) if !edits.is_empty() => {
                cx.update(|window, cx| weak.update(cx, |e, cx| e.apply_edits(edits, window, cx)).ok())
                    .ok();
            }
            Ok(_) => {}
            Err(e) => {
                cx.update(|window, cx| {
                    let msg = cx.t_args("core.lsp.failed", &[("error", format!("{e:#}").into())]);
                    window.push_notification(Notification::error(msg), cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// 名前の変更（F2）: カーソルの言葉の新しい名前を入れてもらい、言語サーバーに直してもらう。
    pub(crate) fn rename_symbol(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor(cx) else { return };
        let path = editor.read(cx).path().to_path_buf();
        let Some(doc) = self.lsp_doc(&path) else {
            let msg = cx.t("core.lsp.not-available");
            window.push_notification(Notification::info(msg), cx);
            return;
        };
        if doc.server.capabilities.rename_provider.is_none() {
            let msg = cx.t("core.lsp.not-available");
            window.push_notification(Notification::info(msg), cx);
            return;
        }
        let (text, offset) = {
            let s = editor.read(cx).state().read(cx);
            (s.value().to_string(), s.cursor())
        };
        let word = text[word_at(&text, offset)].to_string();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(word));
        input.update(cx, |s, cx| s.focus(window, cx));
        let rope = editor.read(cx).state().read(cx).text().clone();
        doc.sync(&rope);
        let position = doc.text_position(&rope, offset);
        let this = cx.entity().downgrade();
        let go = {
            let input = input.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut gpui_kit::App| {
                let new_name = input.read(cx).value().trim().to_string();
                if new_name.is_empty() {
                    return;
                }
                window.close_dialog(cx);
                let params = lsp_types::RenameParams {
                    text_document_position: position.clone(),
                    new_name,
                    work_done_progress_params: Default::default(),
                };
                let server = doc.server.clone();
                let task =
                    cx.background_spawn(async move { server.request::<lsp_types::request::Rename>(params).await });
                let this = this.clone();
                window
                    .spawn(cx, async move |cx| {
                        let result = task.await;
                        cx.update(|window, cx| match result {
                            Ok(Some(edit)) => {
                                this.update(cx, |this, cx| this.apply_workspace_edit(edit, window, cx))
                                    .ok();
                            }
                            Ok(None) => {}
                            Err(e) => {
                                let msg = cx.t_args("core.lsp.failed", &[("error", format!("{e:#}").into())]);
                                window.push_notification(Notification::error(msg), cx);
                            }
                        })
                        .ok();
                    })
                    .detach();
            })
        };
        let title = cx.t("core.lsp.rename-title");
        let focus_input = input.clone();
        window.open_dialog(cx, move |dialog, window, cx| {
            dialog
                .title(title.clone())
                .w(gpui_kit::px(380.))
                // Enter はダイアログの「決定」になる。
                .on_ok({
                    let go = go.clone();
                    move |_, window, cx| {
                        go(window, cx);
                        false
                    }
                })
                .child(editor::fields::input(&input, window, cx))
        });
        // ダイアログを開くとフォーカスが移るので、開いたあとで入力欄に戻す。
        focus_input.update(cx, |s, cx| s.focus(window, cx));
    }

    /// WorkspaceEdit を入れる。開いているファイルはエディタで（元に戻せる）、開いていないファイルは直接書き換える。
    /// 知らせを出さずに WorkspaceEdit を入れる（コードアクション）。
    pub(crate) fn apply_workspace_edit_quiet(
        &mut self,
        edit: WorkspaceEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_edits_by_file(edit, window, cx);
    }

    pub(crate) fn apply_workspace_edit(&mut self, edit: WorkspaceEdit, window: &mut Window, cx: &mut Context<Self>) {
        let files = self.apply_edits_by_file(edit, window, cx);
        let msg = cx.t_args("core.lsp.renamed", &[("files", files.into())]);
        window.push_notification(Notification::success(msg), cx);
    }

    /// WorkspaceEdit を入れる。開いているファイルはエディタで（元に戻せる）、開いていないファイルは直接書き換える。
    /// 書き換えたファイルの数を返す。
    fn apply_edits_by_file(&mut self, edit: WorkspaceEdit, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let utf32 = self.lsp_utf32();
        let mut files = 0usize;
        for (path, edits) in edits_by_file(edit) {
            files += 1;
            log::info!(
                "名前の変更: {} に {} 個（開いている: {}）",
                path.display(),
                edits.len(),
                self.editors.contains_key(&path)
            );
            if let Some(editor) = self.editors.get(&path).and_then(|e| e.upgrade()) {
                let text = editor.read(cx).text(cx);
                let byte = to_byte_edits(&text, edits, utf32);
                editor.update(cx, |e, cx| e.apply_edits(byte, window, cx));
                continue;
            }
            let client = cx.remote();
            cx.background_spawn(async move {
                let Ok(bytes) = client.read_file(&path, 64 << 20).await else {
                    return;
                };
                let mut text = String::from_utf8_lossy(&bytes).into_owned();
                for (range, new) in to_byte_edits(&text, edits, utf32) {
                    text.replace_range(range, &new);
                }
                if let Err(e) = client.write_file(&path, text.into_bytes()).await {
                    log::error!("{} を書き換えられなかった: {e}", path.display());
                }
            })
            .detach();
        }
        files
    }

    /// 使われている場所を探す（Shift+F12）。一覧から選ぶと、そこを開く。
    pub(crate) fn find_references(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor(cx) else { return };
        let path = editor.read(cx).path().to_path_buf();
        let Some(doc) = self
            .lsp_doc(&path)
            .filter(|d| d.server.capabilities.references_provider.is_some())
        else {
            let msg = cx.t("core.lsp.not-available");
            window.push_notification(Notification::info(msg), cx);
            return;
        };
        let rope = editor.read(cx).state().read(cx).text().clone();
        let offset = editor.read(cx).state().read(cx).cursor();
        doc.sync(&rope);
        let params = lsp_types::ReferenceParams {
            text_document_position: doc.text_position(&rope, offset),
            context: lsp_types::ReferenceContext {
                include_declaration: true,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let server = doc.server.clone();
        let task = cx.background_spawn(async move { server.request::<lsp_types::request::References>(params).await });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(Some(locs)) if !locs.is_empty() => this.show_references(locs, window, cx),
                Ok(_) => {
                    let msg = cx.t("core.lsp.no-references");
                    window.push_notification(Notification::info(msg), cx);
                }
                Err(e) => {
                    let msg = cx.t_args("core.lsp.failed", &[("error", format!("{e:#}").into())]);
                    window.push_notification(Notification::error(msg), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn show_references(
        &mut self,
        locs: Vec<lsp_types::Location>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.project.read(cx).root();
        let items: Vec<(PathBuf, Position, String)> = locs
            .into_iter()
            .filter_map(|l| {
                let path = lsp::uri_to_path(&l.uri)?;
                let shown = root
                    .as_deref()
                    .and_then(|r| path.strip_prefix(r).ok())
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                let label = format!("{shown}:{}:{}", l.range.start.line + 1, l.range.start.character + 1);
                Some((path, l.range.start, label))
            })
            .collect();
        let title = cx.t_args("core.lsp.references-title", &[("count", items.len().into())]);
        self.show_location_list(title, items, window, cx);
    }

    /// 場所の一覧をダイアログに出す。選ぶとそこを開く（参照・呼び出しの階層など）。
    pub(crate) fn show_location_list(
        &mut self,
        title: gpui_kit::SharedString,
        items: Vec<(PathBuf, Position, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let rows = items.iter().enumerate().map(|(i, (path, pos, label))| {
                let (path, pos, this) = (path.clone(), *pos, this.clone());
                Button::new(("reference", i))
                    .ghost()
                    .small()
                    .label(label.clone())
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        this.update(cx, |this, cx| this.open_file_at(path.clone(), Some(pos), window, cx))
                            .ok();
                    })
            });
            dialog.title(title.clone()).w(gpui_kit::px(560.)).child(
                v_flex()
                    .max_h(gpui_kit::px(420.))
                    .overflow_hidden()
                    .text_color(cx.token(Token::Foreground))
                    .children(rows)
                    .child(div()),
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::word_at;

    #[test]
    fn finds_the_word_at_the_cursor() {
        let t = "let foo_bar = baz;";
        assert_eq!(&t[word_at(t, 6)], "foo_bar");
        assert_eq!(&t[word_at(t, 4)], "foo_bar");
        assert_eq!(&t[word_at(t, 11)], "foo_bar");
        assert_eq!(&t[word_at(t, 3)], "let");
        assert_eq!(&t[word_at(t, 13)], "");
    }
}
