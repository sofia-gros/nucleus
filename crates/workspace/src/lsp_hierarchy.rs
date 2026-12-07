//! 呼び出しの階層と型の階層（`callHierarchy/*`・`typeHierarchy/*`）。カーソルの関数や型について、
//! 呼び出し元・呼び出し先・上位の型・下位の型を一覧にし、選ぶとそこを開く。

use std::path::PathBuf;

use anyhow::Result;
use gpui_kit::{
    AppContext as _, Context, Window, actions,
    component::{WindowExt as _, notification::Notification},
};
use i18n::Translate as _;
use lsp_types::{
    CallHierarchyIncomingCallsParams, CallHierarchyOutgoingCallsParams, CallHierarchyPrepareParams, Position,
    TextDocumentPositionParams, TypeHierarchyPrepareParams, TypeHierarchySubtypesParams, TypeHierarchySupertypesParams,
    Uri,
    request::{
        CallHierarchyIncomingCalls, CallHierarchyOutgoingCalls, CallHierarchyPrepare, TypeHierarchyPrepare,
        TypeHierarchySubtypes, TypeHierarchySupertypes,
    },
};

use crate::Workspace;

actions!(
    workspace,
    [ShowIncomingCalls, ShowOutgoingCalls, ShowSupertypes, ShowSubtypes]
);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hierarchy {
    Incoming,
    Outgoing,
    Supertypes,
    Subtypes,
}

impl Hierarchy {
    fn title_key(self) -> &'static str {
        match self {
            Hierarchy::Incoming => "core.lsp.incoming-calls-title",
            Hierarchy::Outgoing => "core.lsp.outgoing-calls-title",
            Hierarchy::Supertypes => "core.lsp.supertypes-title",
            Hierarchy::Subtypes => "core.lsp.subtypes-title",
        }
    }
}

/// 見つかった 1 つ（名前・ファイル・開く位置）。
struct Found {
    name: String,
    uri: Uri,
    at: Position,
}

/// 問い合わせて、元の名前と見つかったものを返す。元が無ければ None。
async fn query(
    server: std::sync::Arc<lsp::LanguageServer>,
    pos: TextDocumentPositionParams,
    kind: Hierarchy,
) -> Result<Option<(String, Vec<Found>)>> {
    match kind {
        Hierarchy::Incoming | Hierarchy::Outgoing => {
            let items = server
                .request::<CallHierarchyPrepare>(CallHierarchyPrepareParams {
                    text_document_position_params: pos,
                    work_done_progress_params: Default::default(),
                })
                .await?
                .unwrap_or_default();
            let Some(item) = items.into_iter().next() else {
                return Ok(None);
            };
            let name = item.name.clone();
            let found = if kind == Hierarchy::Incoming {
                server
                    .request::<CallHierarchyIncomingCalls>(CallHierarchyIncomingCallsParams {
                        item,
                        work_done_progress_params: Default::default(),
                        partial_result_params: Default::default(),
                    })
                    .await?
                    .unwrap_or_default()
                    .into_iter()
                    .map(|c| Found {
                        // 呼んでいる場所へ。
                        at: c.from_ranges.first().map_or(c.from.selection_range.start, |r| r.start),
                        name: c.from.name,
                        uri: c.from.uri,
                    })
                    .collect()
            } else {
                server
                    .request::<CallHierarchyOutgoingCalls>(CallHierarchyOutgoingCallsParams {
                        item,
                        work_done_progress_params: Default::default(),
                        partial_result_params: Default::default(),
                    })
                    .await?
                    .unwrap_or_default()
                    .into_iter()
                    .map(|c| Found {
                        at: c.to.selection_range.start,
                        name: c.to.name,
                        uri: c.to.uri,
                    })
                    .collect()
            };
            Ok(Some((name, found)))
        }
        Hierarchy::Supertypes | Hierarchy::Subtypes => {
            let items = server
                .request::<TypeHierarchyPrepare>(TypeHierarchyPrepareParams {
                    text_document_position_params: pos,
                    work_done_progress_params: Default::default(),
                })
                .await?
                .unwrap_or_default();
            let Some(item) = items.into_iter().next() else {
                return Ok(None);
            };
            let name = item.name.clone();
            let list = if kind == Hierarchy::Supertypes {
                server
                    .request::<TypeHierarchySupertypes>(TypeHierarchySupertypesParams {
                        item,
                        work_done_progress_params: Default::default(),
                        partial_result_params: Default::default(),
                    })
                    .await?
            } else {
                server
                    .request::<TypeHierarchySubtypes>(TypeHierarchySubtypesParams {
                        item,
                        work_done_progress_params: Default::default(),
                        partial_result_params: Default::default(),
                    })
                    .await?
            };
            let found = list
                .unwrap_or_default()
                .into_iter()
                .map(|t| Found {
                    at: t.selection_range.start,
                    name: t.name,
                    uri: t.uri,
                })
                .collect();
            Ok(Some((name, found)))
        }
    }
}

impl Workspace {
    pub(crate) fn show_hierarchy(&mut self, kind: Hierarchy, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor(cx) else { return };
        let path = editor.read(cx).path().to_path_buf();
        let Some(doc) = self.lsp_doc(&path) else {
            let msg = cx.t("core.lsp.not-available");
            window.push_notification(Notification::info(msg), cx);
            return;
        };
        let rope = editor.read(cx).state().read(cx).text().clone();
        let offset = editor.read(cx).state().read(cx).cursor();
        doc.sync(&rope);
        let pos = doc.text_position(&rope, offset);
        let server = doc.server.clone();
        let task = cx.background_spawn(query(server, pos, kind));
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(Some((name, found))) if !found.is_empty() => {
                    let root = this.project.read(cx).root();
                    let items: Vec<(PathBuf, Position, String)> = found
                        .into_iter()
                        .filter_map(|f| {
                            let path = lsp::uri_to_path(&f.uri)?;
                            let shown = root
                                .as_deref()
                                .and_then(|r| path.strip_prefix(r).ok())
                                .unwrap_or(&path)
                                .display()
                                .to_string();
                            let label = format!("{}  —  {shown}:{}", f.name, f.at.line + 1);
                            Some((path, f.at, label))
                        })
                        .collect();
                    let title = cx.t_args(
                        kind.title_key(),
                        &[("name", name.into()), ("count", items.len().into())],
                    );
                    this.show_location_list(title, items, window, cx);
                }
                Ok(_) => {
                    let msg = cx.t("core.lsp.no-hierarchy");
                    window.push_notification(Notification::info(msg), cx);
                }
                // サーバーがこの問い合わせを知らない（-32601）なら、使えないとだけ伝える。
                Err(e) if is_method_not_found(&format!("{e:#}")) => {
                    let msg = cx.t("core.lsp.not-available");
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
}

fn is_method_not_found(error: &str) -> bool {
    error.contains("-32601") || error.to_ascii_lowercase().contains("unknown request")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_unsupported_requests() {
        assert!(is_method_not_found("server error -32601: unknown request"));
        assert!(!is_method_not_found("content modified"));
    }
}
