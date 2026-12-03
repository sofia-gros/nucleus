//! 拡張機能のビューをエディタのタブに開く（1.5.0 の `open-tab` と `custom_editors`）と、
//! 拡張機能のステータスバーの項目。

use std::path::{Path, PathBuf};

use extension_host::{WasmHost, ui::UiEvent};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, ParentElement as _, PromptLevel,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window,
    component::{
        Sizable as _,
        dock::{DockPlacement, PanelId, panel_handle},
        h_flex,
        status_bar::StatusBar,
    },
    div,
    prelude::FluentBuilder as _,
};
use i18n::Translate as _;
use theme::{Token, TokenColors as _};

use crate::{
    Workspace,
    extension_view::{ExtensionPanel, ExtensionPanelEvent},
};

fn tab_key(extension: &str, view: &str, instance: &str) -> String {
    format!("{extension}/{view}@{instance}")
}

impl Workspace {
    /// 拡張機能のビューをエディタのタブに開く（同じものがあれば前に出す）。
    pub(crate) fn open_extension_tab(
        &mut self,
        extension: &str,
        view: &str,
        instance: &str,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = tab_key(extension, view, instance);
        if let Some(panel) = self.ext_tabs.get(&key).and_then(WeakEntity::upgrade) {
            let id = PanelId::from(panel.entity_id());
            if self.dock_area.read(cx).panel(id).is_some() {
                self.dock_area.update(cx, |a, cx| a.select_panel(id, window, cx));
                return;
            }
        }
        let Some(store) = extension_host::ExtensionStore::get(cx) else {
            return;
        };
        let Some(v) = store
            .views()
            .into_iter()
            .find(|v| v.extension == extension && v.view.id == view)
        else {
            return;
        };
        let instance = instance.to_string();
        let panel: Entity<ExtensionPanel> =
            cx.new(|cx| ExtensionPanel::for_tab(v.extension.clone(), v.view.clone(), &instance, title, window, cx));
        self._subscriptions
            .push(cx.subscribe_in(&panel, window, |this, panel, e, window, cx| match e {
                ExtensionPanelEvent::CloseRequested => this.close_extension_tab(panel.clone(), window, cx),
            }));
        self.ext_tabs.retain(|_, p| p.upgrade().is_some());
        self.ext_tabs.insert(key, panel.downgrade());
        self.extension_panels.push(panel.downgrade());
        self.dock_area.update(cx, |a, cx| {
            a.add_panel_view(panel_handle(panel), DockPlacement::Center, None, window, cx)
        });
    }

    /// 開いている拡張機能のタブの名前と未保存の印を変える。
    pub(crate) fn set_extension_tab(
        &mut self,
        extension: &str,
        view: &str,
        instance: &str,
        title: String,
        dirty: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = self
            .ext_tabs
            .get(&tab_key(extension, view, instance))
            .and_then(WeakEntity::upgrade)
        {
            panel.update(cx, |p, cx| p.set_tab(title, dirty, cx));
        }
    }

    /// ファイルを、それを受け持つ拡張機能のビューで開く。受け持つものがなければ false。
    pub(crate) fn open_custom_editor(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return false;
        };
        let Some(store) = extension_host::ExtensionStore::get(cx) else {
            return false;
        };
        if store.stage != extension_host::Stage::Ready {
            return false;
        }
        let Some(v) = store.custom_editor_for(name) else {
            return false;
        };
        // ワークスペースの外のファイルは拡張機能から読めないので、ふつうに開く。
        let Some(root) = self.project.read(cx).root() else {
            return false;
        };
        let Ok(rel) = path.strip_prefix(&root) else {
            return false;
        };
        let instance = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        self.open_extension_tab(&v.extension, &v.view.id, &instance, name.to_string(), window, cx);
        let key = tab_key(&v.extension, &v.view.id, &instance);
        if let Some(panel) = self.ext_tabs.get(&key).cloned() {
            self.custom_files.retain(|(p, w)| w.upgrade().is_some() && p != path);
            self.custom_files.push((path.to_path_buf(), panel));
        }
        self.save_session(cx);
        true
    }

    /// テキストとして読めなかったファイル: 拡張機能のビューで開く。拡張機能をまだ読み込んでいなければ、
    /// 読み込んでから開き直す。どちらでもなければ false。
    pub(crate) fn defer_custom_editor(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let ready = extension_host::ExtensionStore::get(cx).is_some_and(|s| s.stage == extension_host::Stage::Ready);
        if ready {
            // 読んでいる間に拡張機能の読み込みが終わっていた。
            return self.open_custom_editor(path, window, cx);
        }
        let path: PathBuf = path.to_path_buf();
        if !self.pending_custom.contains(&path) {
            self.pending_custom.push(path);
        }
        true
    }

    /// 未保存の拡張機能のタブを閉じる: 保存する・保存しない・やめるを聞く。
    fn close_extension_tab(&mut self, panel: Entity<ExtensionPanel>, window: &mut Window, cx: &mut Context<Self>) {
        let message = cx.t_args(
            "core.prompt.unsaved-one",
            &[("file", panel.read(cx).tab_title().into())],
        );
        let detail = cx.t("core.prompt.unsaved-detail");
        let answers = [
            cx.t("core.prompt.save"),
            cx.t("core.prompt.dont-save"),
            cx.t("core.prompt.cancel"),
        ];
        let answer = window.prompt(
            PromptLevel::Warning,
            &message,
            Some(&detail),
            &answers.iter().map(|a| a.as_ref()).collect::<Vec<&str>>(),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(choice) = answer.await else { return };
            if choice > 1 {
                return;
            }
            this.update_in(cx, |this, window, cx| {
                if choice == 0 {
                    // 保存を頼んでから閉じる（拡張機能は `$save` を受けてから `$closed` を受ける）。
                    panel.update(cx, |p, cx| p.request_save(cx));
                }
                this.dock_area
                    .update(cx, |area, cx| area.remove_panel(panel, window, cx));
            })
            .ok();
        })
        .detach();
    }

    /// 拡張機能のステータスバーの項目を足す。押すと拡張機能に知らせる。
    pub(crate) fn ext_status_items(&self, mut bar: StatusBar, cx: &mut Context<Self>) -> StatusBar {
        for (extension, items) in &self.ext_status {
            for (i, item) in items.iter().enumerate() {
                let (ext, key) = (extension.clone(), item.key.clone());
                let el = div()
                    .id(gpui_kit::ElementId::Name(format!("ext-status-{extension}-{i}").into()))
                    .cursor_pointer()
                    .when_some(item.tooltip.clone(), |d, t| {
                        d.tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(t.clone()).build(window, cx)
                        })
                    })
                    .child(
                        h_flex()
                            .gap_1()
                            .px_2()
                            .text_xs()
                            .text_color(cx.token(Token::MutedForeground))
                            .when_some(item.icon.as_deref(), |d, name| {
                                d.child(crate::extension_view::icon(name).xsmall())
                            })
                            .child(item.text.clone()),
                    )
                    .on_click(move |_, _, cx| {
                        if let Some(e) = WasmHost::get(&ext, cx) {
                            let rx = e.ui_event("$status", &key, UiEvent::Click);
                            cx.spawn(async move |_| {
                                let _ = rx.await;
                            })
                            .detach();
                        }
                    });
                bar = bar.right(el);
            }
        }
        bar
    }

    /// タイトルバーの実行の選択（`set-run-configs`、1.6.0）: 選ぶボタンと ▶。
    pub(crate) fn ext_run_buttons(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        use gpui_kit::{
            InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _,
            component::{
                Sizable as _,
                button::{Button, ButtonVariants as _},
                h_flex,
                menu::{DropdownMenu as _, PopupMenu},
            },
        };
        let (ext, items, selected) = self.run_configs.last()?.clone();
        let label = items
            .iter()
            .find(|c| c.key == selected)
            .or(items.first())
            .map(|c| c.label.clone())
            .unwrap_or_default();
        let focus = self.focus.clone();
        let menu_items: Vec<(String, String, bool)> = items
            .iter()
            .map(|c| (c.key.clone(), c.label.clone(), c.key == selected))
            .collect();
        let ext_menu = ext.clone();
        let ext_run = ext.clone();
        let current = selected.clone();
        Some(
            h_flex()
                .id("ext-run")
                .occlude()
                .gap_0p5()
                .child(
                    Button::new("ext-run-select")
                        .ghost()
                        .small()
                        .label(label)
                        .icon(gpui_kit::assets::IconName::ChevronDown)
                        .dropdown_menu(move |m: PopupMenu, _, _| {
                            let mut m = m.action_context(focus.clone());
                            for (key, label, checked) in &menu_items {
                                m = m.menu_with_check(
                                    label.clone(),
                                    *checked,
                                    Box::new(crate::extension_bridge::ExtensionUiEvent {
                                        extension: ext_menu.clone(),
                                        view: "$run".into(),
                                        key: key.clone(),
                                        value: Some(key.clone()),
                                    }),
                                );
                            }
                            m
                        }),
                )
                .child(
                    Button::new("ext-run-play")
                        .ghost()
                        .small()
                        .icon(crate::extension_view::icon("play").text_color(cx.token(theme::Token::HighlightCreated)))
                        .tooltip(cx.t("core.run.start"))
                        .on_click(move |_, window, cx| {
                            window.dispatch_action(
                                Box::new(crate::extension_bridge::ExtensionUiEvent {
                                    extension: ext_run.clone(),
                                    view: "$run".into(),
                                    key: current.clone(),
                                    value: None,
                                }),
                                cx,
                            )
                        }),
                )
                .into_any_element(),
        )
    }
}
