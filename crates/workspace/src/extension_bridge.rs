//! WASM の Extension と UI のつなぎ（段階3）。
//! コマンドの実行、ショートカットの登録、Extension からのお願い（通知・エディタの読み書き）を UI スレッドで処理する。

use std::collections::HashSet;

use futures::StreamExt as _;
use gpui_kit::{
    App, Context, KeyBinding, Window,
    component::{WindowExt as _, notification::Notification},
};
use i18n::Translate as _;
use serde::Deserialize;

use std::path::Path;

use extension_host::{ActiveDocument, NoticeLevel, UiRequest, WasmHost, WorkspaceEvent, manifest::ViewLocation};
use gpui_kit::{
    AppContext as _, WeakEntity,
    component::dock::{DockLayout, DockPlacement, panel_handle},
};

use gpui_kit::component::input::RopeExt as _;
use gpui_kit::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
};

use crate::{CONTEXT, Workspace, extension_view::ExtensionPanel};

/// Extension のコマンドを実行する（`contributes.commands`）。
#[derive(Clone, PartialEq, Eq, Deserialize, gpui_kit::Action)]
#[action(namespace = workspace, no_json)]
pub struct RunExtensionCommand {
    pub extension: String,
    pub command: String,
}

/// 拡張機能に UI のイベントを送る（タイトルバーの実行の選択など、1.6.0）。`value` があれば change、なければ click。
#[derive(Clone, PartialEq, Eq, Deserialize, gpui_kit::Action)]
#[action(namespace = workspace, no_json)]
pub struct ExtensionUiEvent {
    pub extension: String,
    pub view: String,
    pub key: String,
    pub value: Option<String>,
}

impl ExtensionUiEvent {
    pub(crate) fn send(&self, cx: &mut App) {
        let Some(e) = WasmHost::get(&self.extension, cx) else {
            return;
        };
        let event = match &self.value {
            Some(v) => extension_host::ui::UiEvent::Change(v.clone()),
            None => extension_host::ui::UiEvent::Click,
        };
        let rx = e.ui_event(&self.view, &self.key, event);
        let id = self.extension.clone();
        cx.spawn(async move |_| {
            if let Ok(Err(err)) = rx.await {
                log::warn!("Extension `{id}`: {err}");
            }
        })
        .detach();
    }
}

/// 利用者の Extension の設定を、動いている Extension から読めるようにする。値が変わったら true。
pub fn sync_extension_settings(cx: &mut App) -> bool {
    let settings = settings::ActiveSettings::get(cx).extension_settings.clone();
    WasmHost::set_extension_settings(settings, cx)
}

/// 有効な Extension のショートカットを登録する（まだのものだけ）。
pub fn bind_keys(bound: &mut HashSet<(String, String)>, cx: &mut App) {
    let Some(store) = extension_host::ExtensionStore::get(cx) else {
        return;
    };
    let mut bindings = Vec::new();
    for c in store.commands() {
        let Some(key) = c.command.key.clone() else { continue };
        if !bound.insert((c.extension.clone(), c.command.id.clone())) {
            continue;
        }
        match KeyBinding::load(
            &key,
            Box::new(RunExtensionCommand {
                extension: c.extension.clone(),
                command: c.command.id.clone(),
            }),
            gpui_kit::KeyBindingContextPredicate::parse(CONTEXT)
                .ok()
                .map(std::rc::Rc::new),
            false,
            None,
            cx,
        ) {
            Ok(b) => bindings.push(b),
            Err(e) => log::warn!("Extension `{}` のショートカット `{key}` を読めない: {e}", c.extension),
        }
    }
    cx.bind_keys(bindings);
}

/// コマンドの表示名。`%key%` なら Extension の文言から引く。
pub fn command_title(extension: &str, title: &str, cx: &App) -> String {
    match title.strip_prefix('%').and_then(|t| t.strip_suffix('%')) {
        Some(key) => {
            let full = format!("{extension}.{key}");
            let s = cx.t(&full);
            if s.as_ref() == full {
                title.to_string()
            } else {
                s.to_string()
            }
        }
        None => title.to_string(),
    }
}

impl Workspace {
    /// Extension からのお願いを受け取り始める（ウィンドウごとではなく最初の1つだけ）。
    pub(crate) fn start_extension_bridge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut rx) = WasmHost::take_requests(cx) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            while let Some(req) = rx.next().await {
                if this
                    .update_in(cx, |this, window, cx| this.handle_extension_request(req, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// Extension の基準のフォルダをいまのプロジェクトに合わせる。
    pub(crate) fn sync_extension_root(&self, cx: &mut App) {
        let root = self.project.read(cx).root();
        WasmHost::set_workspace_root(root, cx);
    }

    fn handle_extension_request(&mut self, req: UiRequest, window: &mut Window, cx: &mut Context<Self>) {
        match req {
            UiRequest::Notify {
                extension,
                level,
                message,
            } => {
                let text = format!("{extension}: {message}");
                let n = match level {
                    NoticeLevel::Info => Notification::info(text),
                    NoticeLevel::Warning => Notification::warning(text),
                    NoticeLevel::Error => Notification::error(text),
                };
                window.push_notification(n, cx);
            }
            UiRequest::ActiveDocument { reply } => {
                let doc = self.active_editor(cx).map(|e| {
                    let e = e.read(cx);
                    let root = self.project.read(cx).root();
                    let path = root
                        .as_deref()
                        .and_then(|r| e.path().strip_prefix(r).ok())
                        .unwrap_or(e.path());
                    ActiveDocument {
                        path: path.display().to_string(),
                        language: e.language().to_string(),
                        text: e.state().read(cx).value().to_string(),
                    }
                });
                let _ = reply.send(doc);
            }
            UiRequest::OpenFile { path, line } => {
                let pos = line.map(|l| lsp_types::Position::new(l.saturating_sub(1), 0));
                self.open_file_at(path, pos, window, cx);
            }
            UiRequest::EditorView { editor, reply } => {
                let info = self.slot_editor(editor).map(|e| {
                    let e = e.read(cx);
                    let s = e.state().read(cx);
                    let rows = s.visible_row_range().unwrap_or(0..0);
                    let lh = s.line_height().map_or(20., f32::from);
                    extension_host::EditorViewInfo {
                        version: e.edit_version().get(),
                        first_line: rows.start as u32,
                        last_line: rows.end.saturating_sub(1) as u32,
                        line_count: s.text().lines_len() as u32,
                        cursor_line: s.cursor_position().line,
                        height: rows.len() as f32 * lh,
                    }
                });
                let _ = reply.send(info);
            }
            UiRequest::EditorText { editor, reply } => {
                let text = self
                    .slot_editor(editor)
                    .map(|e| e.read(cx).state().read(cx).value().to_string());
                let _ = reply.send(text);
            }
            UiRequest::EditorLines {
                editor,
                first,
                last,
                reply,
            } => {
                let lines = self.slot_editor(editor).map(|e| {
                    let state = e.read(cx).state().read(cx);
                    editor_lines(state, first as usize, last as usize)
                });
                let _ = reply.send(lines);
            }
            UiRequest::ScrollEditor { editor, line } => {
                if let Some(e) = self.slot_editor(editor) {
                    let state = e.read(cx).state().clone();
                    state.update(cx, |s, cx| {
                        let lh = s.line_height().map_or(20., f32::from) as f64;
                        s.set_scroll_y_f64(-(line as f64 * lh), cx);
                    });
                }
            }
            UiRequest::ShowDiff {
                extension,
                path,
                rel,
                base,
                base_label,
            } => self.show_diff(extension, path, rel, base, base_label, window, cx),
            UiRequest::DecorateFiles { extension, marks } => {
                self.file_marks.insert(extension, marks.into_iter().collect());
                let merged: std::collections::HashMap<_, _> = self
                    .file_marks
                    .values()
                    .flat_map(|m| m.iter().map(|(p, s)| (p.clone(), *s)))
                    .collect();
                self.project.update(cx, |p, cx| p.set_marks(merged, cx));
            }
            UiRequest::Invalidate { extension } => {
                // Git の操作（ステージなど）の後は、変更の印の元の内容も変わりうる。
                let has_quick_diff = extension_host::ExtensionStore::get(cx).is_some_and(|s| {
                    s.enabled()
                        .any(|e| e.manifest.id == extension && e.manifest.contributes.quick_diff.is_some())
                });
                if has_quick_diff {
                    self.refresh_all_diff_bases(cx);
                }
                self.extension_panels.retain(|p| p.upgrade().is_some());
                for p in self.extension_panels.iter().filter_map(WeakEntity::upgrade) {
                    if p.read(cx).extension == extension {
                        p.update(cx, |p, cx| p.refresh(cx));
                    }
                }
            }
            UiRequest::ReplaceActiveText { text, reply } => {
                let r = match self.active_editor(cx) {
                    Some(e) => {
                        let state = e.read(cx).state().clone();
                        state.update(cx, |s, cx| s.replace_all(text, window, cx));
                        Ok(())
                    }
                    None => Err("ファイルが開かれていない".to_string()),
                };
                let _ = reply.send(r);
            }
            UiRequest::OpenTab {
                extension,
                view,
                instance,
                title,
            } => self.open_extension_tab(&extension, &view, &instance, title, window, cx),
            UiRequest::SetTab {
                extension,
                view,
                instance,
                title,
                dirty,
            } => self.set_extension_tab(&extension, &view, &instance, title, dirty, cx),
            UiRequest::CopyText { text } => cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text)),
            UiRequest::SetStatus { extension, items } => {
                self.ext_status.retain(|(e, _)| *e != extension);
                if !items.is_empty() {
                    self.ext_status.push((extension, items));
                }
                cx.notify();
            }
            UiRequest::PickFolder { title, reply, .. } => {
                let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(title.into()),
                });
                cx.spawn(async move |_, _| {
                    let path = match rx.await {
                        Ok(Ok(Some(mut paths))) => paths.pop().map(|p| p.to_string_lossy().into_owned()),
                        _ => None,
                    };
                    let _ = reply.send(path);
                })
                .detach();
            }
            UiRequest::QuickPick {
                placeholder,
                items,
                input,
                reply,
                ..
            } => self.open_pick(
                crate::palette::Pick {
                    items,
                    placeholder,
                    input,
                    reply: Some(reply),
                },
                window,
                cx,
            ),
            UiRequest::OpenFolder { path } => self.open_path(path, window, cx),
            UiRequest::RunInTerminal {
                title,
                command,
                args,
                cwd,
                ..
            } => self.run_in_terminal(cwd, title, &command, &args, window, cx),
            UiRequest::TaskOutput {
                extension,
                id,
                title,
                text,
                start,
            } => {
                let key = format!("{extension}/{id}");
                self.output.update(cx, |o, cx| o.append(&key, &title, &text, start, cx));
                if start {
                    self.show_output(window, cx);
                }
            }
            UiRequest::TaskDone { extension, id, code } => {
                let key = format!("{extension}/{id}");
                self.output.update(cx, |o, cx| o.finish(&key, code, cx));
            }
            UiRequest::SetDiagnostics { extension, path, items } => {
                self.set_ext_diagnostics(extension, path, items, cx)
            }
            UiRequest::SetAnnotations {
                extension,
                path,
                items,
                cursor_only,
            } => {
                if let Some(editor) = self.editors.get(&path).and_then(|e| e.upgrade()) {
                    let items = items
                        .into_iter()
                        .map(|(line, text)| editor::Annotation {
                            line: line as usize,
                            text,
                        })
                        .collect();
                    let source = format!("ext:{extension}");
                    editor.update(cx, |e, cx| {
                        if cursor_only {
                            e.set_cursor_annotations(source, items, cx)
                        } else {
                            e.set_annotations(source, items, cx)
                        }
                    });
                }
            }
            UiRequest::InsertText { text, reply } => {
                let _ = reply.send(self.insert_at_cursor(text, window, cx));
            }
            UiRequest::SetRunConfigs {
                extension,
                items,
                selected,
            } => {
                self.run_configs.retain(|(e, _, _)| *e != extension);
                if !items.is_empty() {
                    self.run_configs.push((extension, items, selected));
                }
                cx.notify();
            }
        }
    }

    /// Extension のビューをドックに置く（段階2: 中身は Extension の起動まで Skeleton）。
    pub(crate) fn add_extension_views(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = extension_host::ExtensionStore::get(cx) else {
            return;
        };
        let mut right = Vec::new();
        for v in store.views() {
            // 置いたものは置き直さない（あとから入れた Extension の分だけ足す）。
            if !self.ext_views_added.insert(format!("{}/{}", v.extension, v.view.id)) {
                continue;
            }
            let (primary, secondary) = crate::side_bars(cx);
            let placement = match v.view.location {
                ViewLocation::Left => primary,
                ViewLocation::Right => secondary,
                ViewLocation::Bottom => DockPlacement::Bottom,
                ViewLocation::Editor | ViewLocation::Tab => continue,
            };
            let panel = cx.new(|cx| ExtensionPanel::new(v.extension.clone(), v.view.clone(), window, cx));
            self.extension_panels.push(panel.downgrade());
            if placement == secondary {
                // 副サイドバー（ふつうは右ドック）は Extension のビュー（Git など）を先頭にする（デザイン 08）。
                right.push(panel_handle(panel));
            } else {
                self.dock_area.update(cx, |area, cx| {
                    area.add_panel_view(panel_handle(panel), placement, None, window, cx);
                });
            }
        }
        if right.is_empty() {
            return;
        }
        self.right_ext_panels.extend(right);
        // AI パネル → 拡張機能のビュー（Git など）→ アウトライン → デバッグ。
        let all: Vec<_> = self
            .agent_panel_view
            .clone()
            .into_iter()
            .chain(self.right_ext_panels.iter().cloned())
            .chain(self.outline_panel.clone())
            .chain(self.debug_panel_view.clone())
            .collect();
        let (_, secondary) = crate::side_bars(cx);
        self.dock_area.update(cx, |area, cx| {
            let open = area.is_dock_open(secondary);
            let mut layout = DockLayout::tabs();
            for h in all {
                layout = layout.panel_view(h, cx);
            }
            area.set_dock(secondary, layout, window, cx);
            area.set_dock_size(secondary, gpui_kit::px(320.), window, cx);
            if area.is_dock_open(secondary) != open {
                area.toggle_dock(secondary, window, cx);
            }
        });
    }

    /// エディタの横のビュー（`location: editor`）を付ける。Extension の読み込み前なら何もしない
    /// （読み込み後に開いているエディタへまとめて付ける）。
    pub(crate) fn attach_editor_views(
        &mut self,
        editor: &gpui_kit::Entity<editor::EditorPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = extension_host::ExtensionStore::get(cx) else {
            return;
        };
        if store.stage != extension_host::Stage::Ready {
            return;
        }
        let views: Vec<_> = store
            .views()
            .into_iter()
            .filter(|v| v.view.location == ViewLocation::Editor)
            .collect();
        if views.is_empty() {
            return;
        }
        let existing = self
            .editor_slots
            .iter()
            .find(|(_, w)| w.entity_id() == editor.entity_id())
            .map(|(id, _)| *id);
        let id = existing.unwrap_or_else(|| {
            let id = self.next_editor_slot;
            self.next_editor_slot += 1;
            id
        });
        self.editor_slots.insert(id, editor.downgrade());
        let views: Vec<_> = views
            .into_iter()
            .filter(|v| {
                self.ext_views_added
                    .insert(format!("{}/{}@{id}", v.extension, v.view.id))
            })
            .collect();
        let (state, version) = {
            let e = editor.read(cx);
            (e.state().clone(), e.edit_version())
        };
        for v in views {
            let (state, version) = (state.clone(), version.clone());
            let slot = cx.new(|cx| {
                ExtensionPanel::for_editor(v.extension.clone(), v.view.clone(), id, state, version, window, cx)
            });
            self.extension_panels.push(slot.downgrade());
            editor.update(cx, |e, cx| e.add_side_view(slot.into(), cx));
        }
    }

    fn slot_editor(&self, id: u32) -> Option<gpui_kit::Entity<editor::EditorPanel>> {
        self.editor_slots.get(&id).and_then(WeakEntity::upgrade)
    }

    /// 保存したファイルを Extension に知らせる（ワークスペースからの相対パス）。
    pub(crate) fn extension_file_saved(&self, path: &Path, cx: &App) {
        let root = self.project.read(cx).root();
        let rel = root.as_deref().and_then(|r| path.strip_prefix(r).ok()).unwrap_or(path);
        WasmHost::broadcast(WorkspaceEvent::FileSaved(rel.display().to_string()), cx);
    }

    /// 設定画面を開く（開いていればそのタブを選ぶ）。
    pub(crate) fn open_settings_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.settings_page.as_ref().and_then(WeakEntity::upgrade) {
            let id = gpui_kit::component::dock::PanelId::from(page.entity_id());
            if self.dock_area.read(cx).panel(id).is_some() {
                self.dock_area.update(cx, |a, cx| a.select_panel(id, window, cx));
                return;
            }
        }
        let page = cx.new(|cx| crate::settings_page::SettingsPage::new(window, cx));
        self._subscriptions
            .push(cx.subscribe_in(&page, window, |this, _, e, window, cx| match e {
                crate::settings_page::SettingsPageEvent::Set(key, value) => {
                    this.choose_setting(key.clone(), value.clone(), window, cx)
                }
                crate::settings_page::SettingsPageEvent::OpenJson => this.open_user_settings(window, cx),
            }));
        self.settings_page = Some(page.downgrade());
        self.dock_area.update(cx, |a, cx| {
            a.add_panel_view(panel_handle(page), DockPlacement::Center, None, window, cx)
        });
    }

    /// Extension の管理画面を開く（開いていればそのタブを選ぶ）。
    pub(crate) fn open_extensions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.extensions_page.as_ref().and_then(WeakEntity::upgrade) {
            let id = gpui_kit::component::dock::PanelId::from(page.entity_id());
            if self.dock_area.read(cx).panel(id).is_some() {
                self.dock_area.update(cx, |a, cx| a.select_panel(id, window, cx));
                return;
            }
        }
        let page = cx.new(|cx| crate::extensions_page::ExtensionsPage::new(window, cx));
        self._subscriptions
            .push(cx.subscribe_in(&page, window, |this, _, e, window, cx| match e {
                crate::extensions_page::ExtensionsPageEvent::SetDisabled(list) => {
                    this.choose_setting("disabled_extensions", serde_json::json!(list), window, cx)
                }
                crate::extensions_page::ExtensionsPageEvent::SetExtensionSettings(v) => {
                    this.choose_setting("extension_settings", v.clone(), window, cx)
                }
            }));
        self.extensions_page = Some(page.downgrade());
        self.dock_area.update(cx, |a, cx| {
            a.add_panel_view(panel_handle(page), DockPlacement::Center, None, window, cx)
        });
    }

    /// 起動後に一度だけ、入れてある Extension（組み込みを除く）の更新を確かめる。
    pub(crate) fn check_extension_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = settings::ActiveSettings::get(cx);
        if !s.check_extension_updates {
            return;
        }
        let url = s
            .extensions_registry
            .clone()
            .unwrap_or_else(|| extension_host::registry::DEFAULT_INDEX_URL.to_string());
        let any_user =
            extension_host::ExtensionStore::get(cx).is_some_and(|st| st.extensions.iter().any(|e| !e.builtin));
        if !any_user {
            return;
        }
        let task = extension_host::fetch_index(url, cx);
        cx.spawn_in(window, async move |_, cx| {
            let index = match task.await {
                Ok(i) => std::sync::Arc::new(i),
                Err(e) => {
                    log::info!("Extension の更新を確かめられなかった: {e}");
                    return;
                }
            };
            cx.update(|window, cx| {
                crate::extensions_page::set_index(index, cx);
                let updates = cx
                    .try_global::<crate::extensions_page::ExtensionUpdates>()
                    .map(|u| u.available.clone())
                    .unwrap_or_default();
                if updates.is_empty() {
                    return;
                }
                let list = updates
                    .iter()
                    .map(|u| format!("{} {} → {}", u.name, u.from, u.to))
                    .collect::<Vec<_>>()
                    .join(", ");
                let msg = cx.t_args(
                    "core.extensions.updates-available",
                    &[("count", updates.len().into()), ("list", list.into())],
                );
                let open = cx.t("core.extensions.open");
                let n = Notification::info(msg).action(move |_, _, cx| {
                    // 押したら拡張機能の画面を開き、この通知を閉じる。
                    let this = cx.entity().downgrade();
                    Button::new("open-extensions")
                        .small()
                        .primary()
                        .label(open.clone())
                        .on_click(move |_, window, cx| {
                            window.dispatch_action(Box::new(crate::OpenExtensions), cx);
                            this.update(cx, |n, cx| n.dismiss(window, cx)).ok();
                        })
                });
                window.push_notification(n, cx);
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn run_extension_command(
        &mut self,
        a: &RunExtensionCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(rx) = WasmHost::run_command(&a.extension, &a.command, cx) else {
            let msg = cx.t_args(
                "core.notify.extension-not-running",
                &[("id", a.extension.clone().into())],
            );
            window.push_notification(Notification::warning(msg), cx);
            return;
        };
        let name = a.command.clone();
        cx.spawn_in(window, async move |_, cx| {
            let result = rx.await.unwrap_or_else(|_| Err("Extension が止まった".into()));
            if let Err(e) = result {
                cx.update(|window, cx| {
                    let msg = cx.t_args(
                        "core.notify.extension-command-failed",
                        &[("command", name.into()), ("error", e.into())],
                    );
                    window.push_notification(Notification::error(msg), cx);
                })
                .ok();
            }
        })
        .detach();
    }
}

/// エディタの行を、描いている構文の色つきで（拡張機能の `editor-lines`）。
fn editor_lines(
    state: &gpui_kit::component::input::EditorState,
    first: usize,
    last: usize,
) -> Vec<Vec<(String, String)>> {
    use gpui_kit::component::input::RopeExt as _;
    let text = state.text();
    let end = last.min(text.lines_len());
    let fg = state.foreground();
    (first.min(end)..end)
        .map(|row| {
            let range = text.line_start_offset(row)..text.line_end_offset(row);
            state
                .syntax_styles(range.clone())
                .into_iter()
                .filter_map(|(r, style)| {
                    let r = r.start.max(range.start)..r.end.min(range.end);
                    (r.start < r.end).then(|| (text.slice(r).to_string(), hex(style.color.unwrap_or(fg))))
                })
                .collect()
        })
        .collect()
}

/// 色を `#rrggbbaa` にする（拡張機能へ渡す形）。
#[allow(clippy::disallowed_types)]
fn hex(c: gpui_kit::Hsla) -> String {
    let rgb = c.to_rgb();
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", b(rgb.r), b(rgb.g), b(rgb.b), b(rgb.a))
}

impl Workspace {
    /// エディタが前に出た: 行に飾りを付ける拡張機能（`editor: [decorate]`）に `$editor` の `active` で知らせる（1.7.0）。
    pub(crate) fn tell_extensions_active_editor(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        if self.active_told.as_deref() == Some(path) {
            return;
        }
        self.active_told = Some(path.to_path_buf());
        let Some(store) = extension_host::ExtensionStore::get(cx) else {
            return;
        };
        let shown = self
            .project
            .read(cx)
            .root()
            .and_then(|r| {
                path.strip_prefix(r)
                    .ok()
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
            })
            .unwrap_or_else(|| path.display().to_string());
        let ids: Vec<String> = store
            .enabled()
            .filter(|e| e.manifest.has("editor", "decorate"))
            .map(|e| e.manifest.id.clone())
            .collect();
        for id in ids {
            if let Some(running) = WasmHost::get(&id, cx) {
                // 答えは待たない（送った時点で Extension の待ち行列に入っている）。
                drop(running.ui_event("$editor", "active", extension_host::ui::UiEvent::Submit(shown.clone())));
            }
        }
    }
}
