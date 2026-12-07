//! アウトライン（右のパネル）と、記号へ移動（Ctrl+Shift+O）・ワークスペースの記号を探す（Ctrl+T）。
//!
//! 記号は言語サーバー（documentSymbol / workspace/symbol）から。拡張機能が `contributes.outlines` で
//! 正規表現のアウトラインを宣言した言語（Markdown の見出しなど）は、それを使う。

use std::{path::PathBuf, time::Duration};

use gpui_kit::{
    App, AppContext as _, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled, Window,
    assets::IconName,
    component::{
        Icon, Sizable as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        dock::{BasePanel, DockPlacement, Panel, PanelEvent},
        h_flex,
        input::InputState,
        notification::Notification,
        v_flex,
    },
    div, px, uniform_list,
};
use i18n::Translate as _;
use lsp_types::{DocumentSymbolResponse, Position, SymbolKind};
use theme::{Token, TokenColors as _};

use crate::Workspace;

/// 1 つの記号。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Symbol {
    pub name: String,
    pub detail: Option<String>,
    pub kind: SymbolKind,
    pub depth: usize,
    pub position: Position,
    /// 記号の範囲の始まりと終わりの行（パンくず・スティッキースクロールが使う）。
    pub start_line: u32,
    pub end_line: u32,
}

#[derive(Clone, Debug, PartialEq)]
enum Status {
    NoEditor,
    /// このファイルでは記号を出せない（言語サーバーがない、など）。
    Unavailable,
    Loading,
    Ready,
}

pub enum OutlineEvent {
    Go(Position),
}

pub struct OutlinePanel {
    focus: FocusHandle,
    file: Option<SharedString>,
    symbols: Vec<Symbol>,
    status: Status,
}

impl EventEmitter<PanelEvent> for OutlinePanel {}
impl EventEmitter<OutlineEvent> for OutlinePanel {}

impl OutlinePanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        OutlinePanel {
            focus: cx.focus_handle(),
            file: None,
            symbols: Vec::new(),
            status: Status::NoEditor,
        }
    }

    fn set(&mut self, file: Option<SharedString>, status: Status, symbols: Vec<Symbol>, cx: &mut Context<Self>) {
        self.file = file;
        self.status = status;
        self.symbols = symbols;
        cx.notify();
    }
}

impl Focusable for OutlinePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for OutlinePanel {
    fn panel_name(&self) -> &'static str {
        "nucleus.outline"
    }
}

impl Panel for OutlinePanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .child(Icon::new(IconName::ListTree).small())
            .child(cx.t("core.panel.outline"))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

/// 記号の種類の短い印（アイコンの代わり）。
fn kind_mark(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::FUNCTION | SymbolKind::METHOD | SymbolKind::CONSTRUCTOR => "ƒ",
        SymbolKind::STRUCT | SymbolKind::CLASS | SymbolKind::OBJECT => "S",
        SymbolKind::ENUM => "E",
        SymbolKind::ENUM_MEMBER => "e",
        SymbolKind::INTERFACE => "I",
        SymbolKind::MODULE | SymbolKind::NAMESPACE | SymbolKind::PACKAGE => "M",
        SymbolKind::FIELD | SymbolKind::PROPERTY => "·",
        SymbolKind::CONSTANT => "C",
        SymbolKind::VARIABLE => "v",
        SymbolKind::TYPE_PARAMETER => "T",
        SymbolKind::STRING => "#",
        _ => "•",
    }
}

impl OutlinePanel {
    fn render_row(&self, i: usize, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let s = &self.symbols[i];
        let pos = s.position;
        let muted = cx.token(Token::MutedForeground);
        h_flex()
            .id(("outline-row", i))
            .h(px(24.))
            .pl(px(10. + s.depth as f32 * 14.))
            .pr_2()
            .gap_2()
            .text_sm()
            .cursor_pointer()
            .hover(|d| d.bg(cx.token(Token::ListHoverBackground)))
            .child(
                div()
                    .w(px(12.))
                    .flex_none()
                    .text_xs()
                    .text_color(cx.token(Token::ListHighlightForeground))
                    .child(kind_mark(s.kind)),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(cx.token(Token::Foreground))
                    .child(s.name.clone()),
            )
            .children(s.detail.clone().map(|d| {
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_xs()
                    .text_color(muted)
                    .child(d)
            }))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(OutlineEvent::Go(pos))))
            .into_any_element()
    }
}

impl Render for OutlinePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.token(Token::MutedForeground);
        let note = |key: &str, cx: &mut Context<Self>| {
            div()
                .p_3()
                .text_sm()
                .text_color(muted)
                .child(cx.t(key))
                .into_any_element()
        };
        let body = match self.status {
            Status::NoEditor => note("core.outline.no-editor", cx),
            Status::Unavailable => note("core.outline.unavailable", cx),
            Status::Loading if self.symbols.is_empty() => note("core.outline.loading", cx),
            _ if self.symbols.is_empty() => note("core.outline.empty", cx),
            // 記号は大きなファイル（JSON など）で数千になる。見えている行だけ描く。
            _ => uniform_list(
                "outline-rows",
                self.symbols.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                    range.map(|i| this.render_row(i, cx)).collect::<Vec<_>>()
                }),
            )
            .py_1()
            .flex_1()
            .min_h_0()
            .into_any_element(),
        };
        v_flex()
            .id("outline")
            .track_focus(&self.focus)
            .size_full()
            .bg(cx.token(Token::SidebarBackground))
            .children(
                self.file
                    .clone()
                    .map(|f| div().px_3().pt_2().pb_1().text_xs().text_color(muted).child(f)),
            )
            .child(body)
    }
}

/// エディタのパンくず・スティッキースクロールに渡す形にする。
fn to_editor(symbols: &[Symbol]) -> Vec<editor::OutlineSymbol> {
    symbols
        .iter()
        .map(|s| editor::OutlineSymbol {
            name: s.name.clone(),
            depth: s.depth,
            line: s.position.line,
            character: s.position.character,
            start_line: s.start_line,
            end_line: s.end_line,
        })
        .collect()
}

/// 言語サーバーの答えを、並べて出す順（深さつき）にする。
pub(crate) fn flatten(response: DocumentSymbolResponse) -> Vec<Symbol> {
    fn walk(out: &mut Vec<Symbol>, items: Vec<lsp_types::DocumentSymbol>, depth: usize) {
        for s in items {
            out.push(Symbol {
                name: s.name,
                detail: s.detail.filter(|d| !d.is_empty()),
                kind: s.kind,
                depth,
                position: s.selection_range.start,
                start_line: s.range.start.line,
                end_line: s.range.end.line,
            });
            walk(out, s.children.unwrap_or_default(), depth + 1);
        }
    }
    let mut out = Vec::new();
    match response {
        DocumentSymbolResponse::Nested(items) => walk(&mut out, items, 0),
        DocumentSymbolResponse::Flat(items) => {
            let mut items = items;
            items.sort_by_key(|s| (s.location.range.start.line, s.location.range.start.character));
            for s in items {
                out.push(Symbol {
                    name: s.name,
                    detail: s.container_name.filter(|c| !c.is_empty()),
                    kind: s.kind,
                    depth: 0,
                    position: s.location.range.start,
                    start_line: s.location.range.start.line,
                    end_line: s.location.range.end.line,
                });
            }
        }
    }
    out
}

/// 拡張機能が宣言したアウトライン（`contributes.outlines`）で記号を作る。その言語の宣言が無ければ `None`。
pub(crate) fn declared_outline(language: &str, text: &str, cx: &App) -> Option<Vec<Symbol>> {
    let store = extension_host::ExtensionStore::get(cx)?;
    let outline = store.enabled().find_map(|e| {
        e.manifest
            .contributes
            .outlines
            .iter()
            .find(|o| o.languages.iter().any(|l| l == language))
            .cloned()
    })?;
    let items = outline.items(text);
    let last_line = text.lines().count().saturating_sub(1) as u32;
    Some(
        items
            .iter()
            .enumerate()
            .map(|(n, i)| {
                // 見出しの範囲は、次の同じ深さか浅い見出しの前の行まで。
                let end_line = items[n + 1..]
                    .iter()
                    .find(|next| next.depth <= i.depth)
                    .map_or(last_line, |next| (next.line as u32).saturating_sub(1));
                Symbol {
                    name: i.name.clone(),
                    detail: None,
                    kind: SymbolKind::STRING,
                    depth: i.depth,
                    position: Position::new(i.line as u32, 0),
                    start_line: i.line as u32,
                    end_line,
                }
            })
            .collect(),
    )
}

impl Workspace {
    /// いまのエディタの記号を、少し待ってから読み直す（打っているあいだは何度も頼まない）。
    pub(crate) fn schedule_outline(&mut self, cx: &mut Context<Self>) {
        self.outline_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            this.update(cx, |this, cx| this.refresh_outline(cx)).ok();
        }));
    }

    pub(crate) fn refresh_outline(&mut self, cx: &mut Context<Self>) {
        let outline = self.outline.clone();
        let Some(editor) = self.active_editor(cx) else {
            outline.update(cx, |o, cx| o.set(None, Status::NoEditor, Vec::new(), cx));
            return;
        };
        let (path, name, language) = {
            let e = editor.read(cx);
            (e.path().to_path_buf(), e.file_name(), e.language().to_string())
        };
        if let Some(root) = self.project.read(cx).root() {
            cx.set_global(editor::ProjectRoot(root));
        }
        if let Some(symbols) = declared_outline(&language, &editor.read(cx).text(cx), cx) {
            editor.update(cx, |e, cx| e.set_outline(to_editor(&symbols), cx));
            outline.update(cx, |o, cx| o.set(Some(name), Status::Ready, symbols, cx));
            return;
        }
        let Some(doc) = self
            .lsp_doc(&path)
            .filter(|d| d.server.capabilities.document_symbol_provider.is_some())
        else {
            outline.update(cx, |o, cx| o.set(Some(name), Status::Unavailable, Vec::new(), cx));
            return;
        };
        let rope = editor.read(cx).state().read(cx).text().clone();
        doc.sync(&rope);
        let params = lsp_types::DocumentSymbolParams {
            text_document: doc.text_position(&rope, 0).text_document,
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let keep = outline.read(cx).symbols.clone();
        outline.update(cx, |o, cx| o.set(Some(name.clone()), Status::Loading, keep, cx));
        let server = doc.server.clone();
        let task = cx.background_spawn(async move {
            server
                .request::<lsp_types::request::DocumentSymbolRequest>(params)
                .await
        });
        let weak = editor.downgrade();
        cx.spawn(async move |_, cx| {
            let symbols = match task.await {
                Ok(Some(r)) => flatten(r),
                _ => Vec::new(),
            };
            weak.update(cx, |e, cx| e.set_outline(to_editor(&symbols), cx)).ok();
            outline.update(cx, |o, cx| o.set(Some(name), Status::Ready, symbols, cx));
        })
        .detach();
    }

    /// 記号へ移動（Ctrl+Shift+O）: アウトラインのパネルを開いて、そこへフォーカスする。
    pub(crate) fn show_outline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (_, secondary) = crate::side_bars(cx);
        if !self.dock_area.read(cx).is_dock_open(secondary) {
            self.toggle(secondary, window, cx);
        }
        let id = gpui_kit::component::dock::PanelId::from(self.outline.entity_id());
        self.dock_area.update(cx, |a, cx| a.select_panel(id, window, cx));
        self.refresh_outline(cx);
        let _ = DockPlacement::Right;
    }

    /// ワークスペースの記号を探す（Ctrl+T）: 名前を入れてもらい、言語サーバーに探してもらう。
    pub(crate) fn find_workspace_symbol(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self
            .lsp
            .docs
            .values()
            .find(|d| d.server.capabilities.workspace_symbol_provider.is_some())
            .cloned()
        else {
            let msg = cx.t("core.lsp.not-available");
            window.push_notification(Notification::info(msg), cx);
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(cx.t("core.outline.symbol-placeholder")));
        let this = cx.entity().downgrade();
        let go = {
            let input = input.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let query = input.read(cx).value().trim().to_string();
                if query.is_empty() {
                    return;
                }
                window.close_dialog(cx);
                let params = lsp_types::WorkspaceSymbolParams {
                    query,
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                };
                let server = doc.server.clone();
                let task = cx.background_spawn(async move {
                    server
                        .request::<lsp_types::request::WorkspaceSymbolRequest>(params)
                        .await
                });
                let this = this.clone();
                window
                    .spawn(cx, async move |cx| {
                        let found: Vec<(PathBuf, Position, String)> = match task.await {
                            Ok(Some(lsp_types::WorkspaceSymbolResponse::Flat(items))) => items
                                .into_iter()
                                .filter_map(|s| {
                                    let path = lsp::uri_to_path(&s.location.uri)?;
                                    Some((path, s.location.range.start, s.name))
                                })
                                .collect(),
                            Ok(Some(lsp_types::WorkspaceSymbolResponse::Nested(items))) => items
                                .into_iter()
                                .filter_map(|s| match s.location {
                                    lsp_types::OneOf::Left(l) => {
                                        Some((lsp::uri_to_path(&l.uri)?, l.range.start, s.name))
                                    }
                                    lsp_types::OneOf::Right(w) => {
                                        Some((lsp::uri_to_path(&w.uri)?, Position::default(), s.name))
                                    }
                                })
                                .collect(),
                            _ => Vec::new(),
                        };
                        cx.update(|window, cx| {
                            this.update(cx, |this, cx| this.show_symbol_results(found, window, cx))
                                .ok();
                        })
                        .ok();
                    })
                    .detach();
            })
        };
        let title = cx.t("core.outline.workspace-symbol-title");
        let focus_input = input.clone();
        window.open_dialog(cx, move |dialog, window, cx| {
            dialog
                .title(title.clone())
                .w(px(460.))
                .on_ok({
                    let go = go.clone();
                    move |_, window, cx| {
                        go(window, cx);
                        false
                    }
                })
                .child(editor::fields::input(&input, window, cx))
        });
        focus_input.update(cx, |s, cx| s.focus(window, cx));
    }

    fn show_symbol_results(
        &mut self,
        found: Vec<(PathBuf, Position, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if found.is_empty() {
            let msg = cx.t("core.outline.no-symbols");
            window.push_notification(Notification::info(msg), cx);
            return;
        }
        let root = self.project.read(cx).root();
        let items: Vec<(PathBuf, Position, String)> = found
            .into_iter()
            .take(200)
            .map(|(path, pos, name)| {
                let shown = root
                    .as_deref()
                    .and_then(|r| path.strip_prefix(r).ok())
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                let label = format!("{name}  —  {shown}:{}", pos.line + 1);
                (path, pos, label)
            })
            .collect();
        let title = cx.t_args("core.outline.results-title", &[("count", items.len().into())]);
        let this = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, window, _| {
            let rows = items.iter().enumerate().map(|(i, (path, pos, label))| {
                let (path, pos, this) = (path.clone(), *pos, this.clone());
                Button::new(("symbol", i))
                    .ghost()
                    .small()
                    .label(label.clone())
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        this.update(cx, |this, cx| this.open_file_at(path.clone(), Some(pos), window, cx))
                            .ok();
                    })
            });
            dialog.title(title.clone()).w(px(620.)).child(
                div()
                    .id("symbol-results")
                    .max_h((window.viewport_size().height * 0.6).min(px(520.)))
                    .overflow_y_scroll()
                    .child(v_flex().children(rows)),
            )
        });
    }
}
