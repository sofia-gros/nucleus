//! コマンドパレット（Ctrl+Shift+P）とファイル検索（Ctrl+P）。gpui-kit の Command 部品で描く。
//! 絞り込みは自前のあいまい検索（ファイルはバックグラウンド）で行い、結果だけを渡す。

use std::sync::Arc;

use gpui_kit::{
    AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement, ParentElement,
    SharedString, Styled, Task, Window,
    assets::IconName,
    component::{
        Icon, Sizable as _,
        command::{Command, CommandItem, CommandState},
        h_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use i18n::Translate as _;
use remote::RemoteExt as _;
use theme::{Token, TokenColors as _};

use crate::{Workspace, commands, finder};

const MAX_RESULTS: usize = 60;

thread_local! {
    static PALETTE_SEQ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// テーマ・表示言語の選択肢: (設定に書く値, 表示名, 使用中か)。
pub(crate) fn choices(kind: PaletteKind, cx: &gpui_kit::App) -> Vec<(String, String, bool)> {
    match kind {
        PaletteKind::Themes => {
            let current = settings::ActiveSettings::get(cx).theme.clone();
            crate::settings_sync::available_themes(cx)
                .into_iter()
                .map(|t| {
                    let is_current = t.name == current;
                    (t.name.clone(), t.name, is_current)
                })
                .collect()
        }
        PaletteKind::Languages => {
            let current = cx
                .global::<i18n::I18n>()
                .localizer
                .language()
                .language
                .as_str()
                .to_string();
            let packs: Vec<(String, String)> = extension_host::ExtensionStore::get(cx)
                .map(|s| {
                    s.enabled()
                        .filter_map(|e| {
                            e.manifest
                                .locale
                                .as_ref()
                                .map(|l| (l.language.clone(), l.label.clone()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            cx.global::<i18n::I18n>()
                .catalog
                .languages()
                .into_iter()
                .map(|l| {
                    let tag = l.to_string();
                    let label = match tag.as_str() {
                        "en" => "English".to_string(),
                        "ja" => "日本語".to_string(),
                        t => packs
                            .iter()
                            .find(|(p, _)| p == t)
                            .map(|(_, label)| label.clone())
                            .unwrap_or_else(|| t.to_string()),
                    };
                    let is_current = l.language.as_str() == current;
                    (tag, label, is_current)
                })
                .collect()
        }
        PaletteKind::IconThemes => {
            // 値の "" は Nucleus のアイコン（設定は null）。
            let current = settings::ActiveSettings::get(cx)
                .workbench
                .icon_theme
                .clone()
                .unwrap_or_default();
            let mut names: Vec<String> = extension_host::ExtensionStore::get(cx)
                .map(|s| s.icon_themes().map(|t| t.name.clone()).collect())
                .unwrap_or_default();
            names.sort();
            names.dedup();
            let builtin_current = current.is_empty() || !names.contains(&current);
            std::iter::once((
                String::new(),
                cx.t("core.palette.builtin-icons").to_string(),
                builtin_current,
            ))
            .chain(names.into_iter().map(|n| {
                let is_current = n == current;
                (n.clone(), n, is_current)
            }))
            .collect()
        }
        PaletteKind::SyntaxThemes => {
            // 値の "" は UI テーマの色分けのまま（設定は null）。暗いものを先に、名前の順に並べる。
            let current = settings::ActiveSettings::get(cx)
                .syntax_theme
                .clone()
                .unwrap_or_default();
            let mut themes: Vec<(bool, String)> = extension_host::ExtensionStore::get(cx)
                .map(|s| {
                    s.syntax_themes()
                        .map(|t| (t.mode == Some(theme::Mode::Light), t.name.clone()))
                        .collect()
                })
                .unwrap_or_default();
            themes.sort();
            themes.dedup();
            let names: Vec<String> = themes.into_iter().map(|(_, n)| n).collect();
            let builtin_current = current.is_empty() || !names.contains(&current);
            std::iter::once((
                String::new(),
                cx.t("core.palette.theme-syntax").to_string(),
                builtin_current,
            ))
            .chain(names.into_iter().map(|n| {
                let is_current = n == current;
                (n.clone(), n, is_current)
            }))
            .collect()
        }
        _ => Vec::new(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PaletteKind {
    Commands,
    Files,
    Themes,
    /// ファイルのアイコンテーマ（`workbench.icon_theme`）。
    IconThemes,
    /// 色分けの色だけのテーマ（`syntax_theme`）。
    SyntaxThemes,
    Languages,
    /// 拡張機能の `quick-pick`（1.6.0）。
    Pick,
}

/// 拡張機能が出した候補（1.6.0）。
pub struct Pick {
    pub items: Vec<extension_host::ui::Choice>,
    pub placeholder: String,
    /// Some なら、候補ではなく打った文字を返す欄（1.8.0 の input-box）。中身は説明。
    pub input: Option<String>,
    pub reply: Option<futures::channel::oneshot::Sender<Option<String>>>,
}

pub struct Palette {
    /// パレットを開くたびに変わる番号。確定の処理が、別のパレットに効かないようにする。
    id: u64,
    pub kind: PaletteKind,
    state: Entity<CommandState>,
    prev_focus: Option<FocusHandle>,
    query: String,
    /// Commands: commands::all() の添字 / Files: file_index の添字
    matches: Vec<usize>,
    pick: Option<Pick>,
    _match_task: Option<Task<()>>,
}

impl Workspace {
    pub(crate) fn toggle_palette(&mut self, kind: PaletteKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.as_ref().is_some_and(|p| p.kind == kind) {
            self.close_palette(window, cx);
            return;
        }
        // パレットから別のパレットを開いた場合は、最初に開く前のフォーカスを引き継ぐ。
        let prev_focus = match self.palette.take() {
            Some(old) => old.prev_focus,
            None => window.focused(cx),
        };
        let state = cx.new(|cx| CommandState::new(window, cx));
        state.update(cx, |s, cx| s.focus(window, cx));
        PALETTE_SEQ.with(|n| n.set(n.get() + 1));
        self.palette = Some(Palette {
            id: PALETTE_SEQ.with(|n| n.get()),
            kind,
            state,
            prev_focus,
            query: String::new(),
            matches: Vec::new(),
            pick: None,
            _match_task: None,
        });
        if kind == PaletteKind::Files {
            self.refresh_file_index(cx);
        }
        self.update_palette_query(String::new(), cx);
        cx.notify();
    }

    /// 拡張機能の候補を出す（1.6.0）。選ばれたら key を、やめたら None を返す。
    pub(crate) fn open_pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
        }
        self.toggle_palette(PaletteKind::Pick, window, cx);
        if let Some(p) = self.palette.as_mut() {
            p.pick = Some(pick);
        }
        self.update_palette_query(String::new(), cx);
    }

    pub(crate) fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.palette.take() {
            // アクションがフォーカスを移していなければ、開く前の場所に戻す。
            let palette_focused = p.state.read(cx).focus_handle(cx).contains_focused(window, cx);
            if palette_focused || window.focused(cx).is_none() {
                match p.prev_focus {
                    Some(f) => f.focus(window, cx),
                    None => self.focus.focus(window, cx),
                }
            }
            cx.notify();
        }
    }

    /// プロジェクト内のファイル一覧をバックグラウンドで作り直す。
    pub(crate) fn refresh_file_index(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.project.read(cx).root() else {
            return;
        };
        self.indexing = true;
        let list = cx.remote().list_files(&root);
        let excludes = project::Excludes::new(&settings::ActiveSettings::get(cx).files.exclude);
        cx.spawn(async move |this, cx| {
            let mut files = list.await.unwrap_or_else(|e| {
                log::warn!("ファイルの一覧を作れない: {e}");
                Vec::new()
            });
            // files.exclude に当たるものは出さない。
            files.retain(|f| !excludes.is_excluded(f));
            this.update(cx, |this, cx| {
                this.indexing = false;
                this.file_index = Some(Arc::new(files));
                let q = this.palette.as_ref().map(|p| p.query.clone()).unwrap_or_default();
                this.update_palette_query(q, cx);
            })
            .ok();
        })
        .detach();
    }

    fn update_palette_query(&mut self, query: String, cx: &mut Context<Self>) {
        let Some(palette) = self.palette.as_mut() else { return };
        palette.query = query.clone();
        match palette.kind {
            PaletteKind::Commands => {
                let titles: Vec<String> = commands::all(cx).iter().map(|c| c.title.to_string()).collect();
                palette.matches = if query.trim().is_empty() {
                    (0..titles.len()).collect()
                } else {
                    finder::fuzzy_top(&titles, &query, MAX_RESULTS)
                };
                cx.notify();
            }
            PaletteKind::Themes | PaletteKind::IconThemes | PaletteKind::SyntaxThemes | PaletteKind::Languages => {
                let labels: Vec<String> = choices(palette.kind, cx).into_iter().map(|c| c.1).collect();
                palette.matches = if query.trim().is_empty() {
                    (0..labels.len()).collect()
                } else {
                    finder::fuzzy_top(&labels, &query, MAX_RESULTS)
                };
                cx.notify();
            }
            PaletteKind::Pick if palette.pick.as_ref().is_some_and(|p| p.input.is_some()) => {
                // 文字を打ってもらう欄: 打った文字を 1 つの候補にする（Enter で確定）。
                if let Some(pick) = palette.pick.as_mut() {
                    let text = query.trim().to_string();
                    pick.items = if text.is_empty() {
                        Vec::new()
                    } else {
                        vec![extension_host::ui::Choice {
                            key: text.clone(),
                            label: text,
                            detail: pick.input.clone(),
                            icon: Some("corner-down-left".into()),
                        }]
                    };
                    palette.matches = (0..pick.items.len()).collect();
                }
                cx.notify();
            }
            PaletteKind::Pick => {
                let labels: Vec<String> = palette
                    .pick
                    .as_ref()
                    .map(|p| {
                        p.items
                            .iter()
                            .map(|c| match &c.detail {
                                Some(d) => format!("{} {d}", c.label),
                                None => c.label.clone(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                palette.matches = if query.trim().is_empty() {
                    (0..labels.len()).collect()
                } else {
                    finder::fuzzy_top(&labels, &query, MAX_RESULTS * 4)
                };
                cx.notify();
            }
            PaletteKind::Files => {
                let Some(index) = self.file_index.clone() else { return };
                let task = cx.background_spawn(async move { finder::fuzzy_top(&index, &query, MAX_RESULTS) });
                palette._match_task = Some(cx.spawn(async move |this, cx| {
                    let matches = task.await;
                    this.update(cx, |this, cx| {
                        if let Some(p) = this.palette.as_mut() {
                            p.matches = matches;
                            cx.notify();
                        }
                    })
                    .ok();
                }));
            }
        }
    }

    fn confirm_palette(&mut self, id: u64, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        // コマンドの実行で別のパレットが開いた場合は、そちらを閉じない。
        let Some(p) = self.palette.as_ref().filter(|p| p.id == id) else {
            return;
        };
        let kind = p.kind;
        let Some(&ix) = p.matches.get(row) else { return };
        if kind == PaletteKind::Pick {
            if let Some(mut pick) = self.palette.as_mut().and_then(|p| p.pick.take())
                && let Some(reply) = pick.reply.take()
            {
                let _ = reply.send(pick.items.get(ix).map(|c| c.key.clone()));
            }
            self.close_palette(window, cx);
            return;
        }
        self.close_palette(window, cx);
        if matches!(
            kind,
            PaletteKind::Themes | PaletteKind::IconThemes | PaletteKind::SyntaxThemes | PaletteKind::Languages
        ) {
            if let Some((value, _, _)) = choices(kind, cx).into_iter().nth(ix) {
                let (key, value) = match kind {
                    PaletteKind::Themes => ("theme", serde_json::json!(value)),
                    PaletteKind::IconThemes if value.is_empty() => ("workbench.icon_theme", serde_json::Value::Null),
                    PaletteKind::IconThemes => ("workbench.icon_theme", serde_json::json!(value)),
                    PaletteKind::SyntaxThemes if value.is_empty() => ("syntax_theme", serde_json::Value::Null),
                    PaletteKind::SyntaxThemes => ("syntax_theme", serde_json::json!(value)),
                    _ => ("language", serde_json::json!(value)),
                };
                self.choose_setting(key, value, window, cx);
            }
            return;
        }
        if kind == PaletteKind::Files
            && let (Some(index), Some(root)) = (self.file_index.clone(), self.project.read(cx).root())
            && let Some(rel) = index.get(ix)
        {
            self.open_file(root.join(rel), window, cx);
        }
    }

    pub(crate) fn render_palette(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let p = self.palette.as_ref()?;
        let ws = cx.entity().downgrade();
        let items: Vec<CommandItem> = match p.kind {
            PaletteKind::Commands => {
                let all = commands::all(cx);
                p.matches
                    .iter()
                    .filter_map(|&i| all.get(i))
                    .map(|c| {
                        CommandItem::new()
                            .label(c.title.clone())
                            .icon(Icon::new(c.icon).text_color(cx.token(Token::MutedForeground)))
                            .action((c.action)())
                    })
                    .collect()
            }
            PaletteKind::Themes | PaletteKind::IconThemes | PaletteKind::SyntaxThemes | PaletteKind::Languages => {
                let all = choices(p.kind, cx);
                let icon = match p.kind {
                    PaletteKind::Themes => IconName::Palette,
                    PaletteKind::IconThemes => IconName::Folder,
                    PaletteKind::SyntaxThemes => IconName::SquareTerminal,
                    _ => IconName::Languages,
                };
                p.matches
                    .iter()
                    .filter_map(|&i| all.get(i).cloned())
                    .map(|(_, label, current)| {
                        let current_label = cx.t("core.palette.current");
                        CommandItem::new()
                            .label(SharedString::from(label.clone()))
                            .child(move |_, cx| {
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .child(Icon::new(icon).small().text_color(cx.token(Token::MutedForeground)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_sm()
                                            .text_color(cx.token(Token::PopoverForeground))
                                            .child(label.clone()),
                                    )
                                    .when(current, |d| {
                                        d.child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.token(Token::ListHighlightForeground))
                                                .child(current_label.clone()),
                                        )
                                    })
                            })
                    })
                    .collect()
            }
            PaletteKind::Pick => {
                let all = p.pick.as_ref().map(|p| p.items.clone()).unwrap_or_default();
                p.matches
                    .iter()
                    .filter_map(|&i| all.get(i).cloned())
                    .map(|c| {
                        let icon = c.icon.clone();
                        let (label, detail) = (c.label.clone(), c.detail.clone());
                        CommandItem::new()
                            .label(SharedString::from(c.label))
                            .child(move |_, cx| {
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .when_some(icon.clone(), |d, i| {
                                        d.child(
                                            crate::extension_view::icon(&i)
                                                .small()
                                                .text_color(cx.token(Token::ListHighlightForeground)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(cx.token(Token::PopoverForeground))
                                            .child(label.clone()),
                                    )
                                    .when_some(detail.clone(), |d, detail| {
                                        d.child(
                                            div()
                                                .flex_1()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .text_xs()
                                                .text_color(cx.token(Token::MutedForeground))
                                                .child(detail),
                                        )
                                    })
                            })
                    })
                    .collect()
            }
            PaletteKind::Files => {
                let index = self.file_index.clone().unwrap_or_default();
                p.matches
                    .iter()
                    .filter_map(|&i| index.get(i).cloned())
                    .map(|rel| {
                        let (dir, name) = match rel.rsplit_once('/') {
                            Some((d, n)) => (d.to_string(), n.to_string()),
                            None => (String::new(), rel.clone()),
                        };
                        CommandItem::new()
                            .label(SharedString::from(rel.clone()))
                            .child(move |_, cx| {
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .child(
                                        Icon::new(IconName::FileCode)
                                            .small()
                                            .text_color(cx.token(Token::ListHighlightForeground)),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(cx.token(Token::PopoverForeground))
                                            .child(name.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_xs()
                                            .text_color(cx.token(Token::MutedForeground))
                                            .child(dir.clone()),
                                    )
                            })
                    })
                    .collect()
            }
        };
        let placeholder = match p.kind {
            PaletteKind::Commands => cx.t("core.palette.commands-placeholder"),
            PaletteKind::Files => cx.t("core.palette.files-placeholder"),
            PaletteKind::Themes => cx.t("core.palette.themes-placeholder"),
            PaletteKind::IconThemes => cx.t("core.palette.icon-themes-placeholder"),
            PaletteKind::SyntaxThemes => cx.t("core.palette.syntax-themes-placeholder"),
            PaletteKind::Languages => cx.t("core.palette.languages-placeholder"),
            PaletteKind::Pick => SharedString::from(p.pick.as_ref().map(|p| p.placeholder.clone()).unwrap_or_default()),
        };
        let empty_key = match (p.kind, self.project.read(cx).root().is_some(), self.indexing) {
            (PaletteKind::Files, false, _) => "core.palette.no-project",
            (PaletteKind::Files, true, true) => "core.palette.indexing",
            _ => "core.palette.no-results",
        };
        let empty: SharedString = match p.pick.as_ref().and_then(|p| p.input.clone()) {
            // 文字を打ってもらう欄で、まだ何も打っていない: 説明を出す。
            Some(prompt) if p.kind == PaletteKind::Pick => prompt.into(),
            _ => cx.t(empty_key),
        };
        let (ws1, ws2, ws3) = (ws.clone(), ws.clone(), ws);
        let palette_id = p.id;
        let command = Command::new(&p.state)
            .items(items)
            .filterable(false)
            .highlight_matches(true)
            .placeholder(placeholder)
            .max_h(px(420.))
            .bordered(false)
            // 外枠は角丸だが、gpui の切り抜き（overflow_hidden）は四角なので、中の背景も同じ丸さにする
            // （外枠の 8px から枠線の 1px を引いた 7px）。そうしないと角に四角い背景がはみ出る。
            .rounded(px(7.))
            .empty(move |_, _, cx| {
                div()
                    .py_6()
                    .text_center()
                    .text_sm()
                    .text_color(cx.token(Token::MutedForeground))
                    .child(empty.clone())
            })
            .on_query(move |q, _, cx| {
                let q = q.to_string();
                ws1.update(cx, |ws, cx| ws.update_palette_query(q, cx)).ok();
            })
            .on_confirm(move |index, window, cx| {
                ws2.update(cx, |ws, cx| ws.confirm_palette(palette_id, index.row, window, cx))
                    .ok();
            })
            .on_cancel(move |window, cx| {
                // Command の更新の途中で呼ばれるので、閉じる（Command の状態を読む）のは終わってから。
                let ws = ws3.clone();
                window.defer(cx, move |window, cx| {
                    ws.update(cx, |ws, cx| ws.close_palette(window, cx)).ok();
                });
            });

        Some(
            div()
                .absolute()
                .top(px(40.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("palette")
                        .occlude()
                        .w(px(640.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(cx.token(Token::Border))
                        .bg(cx.token(Token::PopoverBackground))
                        .shadow_lg()
                        .overflow_hidden()
                        .child(command),
                ),
        )
    }
}
