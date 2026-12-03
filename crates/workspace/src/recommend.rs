//! ファイルを開いたとき、そのファイルを扱う拡張機能が入っていなければインストールを勧める（VS Code と同じ）。
//!
//! 勧めるものは、拡張機能の一覧（index.json）の `languages`（扱う言語の拡張子・ファイル名）から探す。
//! 1 つの拡張機能は、1 回の起動で 1 度だけ勧める。「今後表示しない」を選んだものは設定の
//! `ignored_recommendations` に覚え、`recommend_extensions` を切ればまったく勧めない。

use std::{collections::HashSet, path::Path, sync::Arc};

use extension_host::{
    ExtensionStore,
    registry::{Index, IndexEntry},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, IntoElement as _, ParentElement as _, Styled as _, Window,
    component::{
        Sizable as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        notification::{Notification, NotificationType},
        v_flex,
    },
    div,
};
use i18n::Translate as _;

use crate::Workspace;

/// この起動の間に勧めたもの・一覧を読んでいるか（gpui の Global）。
#[derive(Default)]
struct Recommended {
    asked: HashSet<String>,
    fetching: bool,
}

impl gpui_kit::Global for Recommended {}

/// 勧める拡張機能を一覧から選ぶ（入っているもの・勧めないもの・この起動で勧めたものは除く）。
/// 公式（publisher が `nucleus`）を先にする。
pub(crate) fn pick<'a>(
    index: &'a Index,
    file_name: &str,
    installed: &HashSet<String>,
    installed_languages: &HashSet<String>,
    skip: &HashSet<String>,
) -> Option<(&'a IndexEntry, String)> {
    let mut found: Vec<(&IndexEntry, String)> = index
        .extensions
        .iter()
        .filter(|e| !installed.contains(&e.id) && !skip.contains(&e.id))
        .filter_map(|e| {
            let l = e.language_for(file_name)?;
            // 同じ言語を、入っている拡張機能がもう扱っていれば勧めない。
            if installed_languages.contains(&l.name) {
                return None;
            }
            Some((e, l.title.clone().unwrap_or_else(|| l.name.clone())))
        })
        .collect();
    found.sort_by_key(|(e, _)| e.publisher != "nucleus");
    found.into_iter().next()
}

impl Workspace {
    /// 開いたファイルに合う拡張機能を勧める（設定で切れる）。
    pub(crate) fn recommend_extension(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let s = settings::ActiveSettings::get(cx);
        if !s.recommend_extensions || crate::is_guest(cx) {
            return;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
            return;
        };
        let Some(store) = ExtensionStore::get(cx) else { return };
        if store.stage != extension_host::Stage::Ready {
            return;
        }
        let index = cx
            .try_global::<crate::extensions_page::ExtensionUpdates>()
            .and_then(|u| u.index.clone());
        let Some(index) = index else {
            self.fetch_index_then_recommend(path, window, cx);
            return;
        };
        let installed: HashSet<String> = store.extensions.iter().map(|e| e.manifest.id.clone()).collect();
        let installed_languages: HashSet<String> = store.languages().map(|l| l.name.clone()).collect();
        let mut skip: HashSet<String> = s.ignored_recommendations.iter().cloned().collect();
        if let Some(r) = cx.try_global::<Recommended>() {
            skip.extend(r.asked.iter().cloned());
        }
        let Some((entry, language)) = pick(&index, &file_name, &installed, &installed_languages, &skip) else {
            return;
        };
        let entry = entry.clone();
        cx.default_global::<Recommended>().asked.insert(entry.id.clone());
        self.show_recommendation(entry, language, window, cx);
    }

    /// 一覧をまだ読んでいなければ読み、読めたらもう一度勧める（失敗したら何もしない）。
    fn fetch_index_then_recommend(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let r = cx.default_global::<Recommended>();
        if r.fetching {
            return;
        }
        r.fetching = true;
        let url = settings::ActiveSettings::get(cx)
            .extensions_registry
            .clone()
            .unwrap_or_else(|| extension_host::registry::DEFAULT_INDEX_URL.to_string());
        let task = extension_host::fetch_index(url, cx);
        let path = path.to_path_buf();
        cx.spawn_in(window, async move |this, cx| {
            let index = task.await;
            this.update_in(cx, |this, window, cx| {
                match index {
                    Ok(i) => {
                        crate::extensions_page::set_index(Arc::new(i), cx);
                        this.recommend_extension(&path, window, cx);
                    }
                    Err(e) => log::info!("拡張機能の一覧を読めなかった: {e}"),
                }
                cx.default_global::<Recommended>().fetching = false;
            })
            .ok();
        })
        .detach();
    }

    fn show_recommendation(
        &mut self,
        entry: IndexEntry,
        language: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = cx.t_args(
            "core.recommend.message",
            &[("name", entry.name.clone().into()), ("language", language.into())],
        );
        let description = entry.description.clone().unwrap_or_default();
        let install = cx.t("core.recommend.install");
        let never = cx.t("core.recommend.never");
        let workspace = cx.entity().downgrade();
        let (w_install, w_never) = (workspace.clone(), workspace);
        let (e_install, id_never) = (entry.clone(), entry.id.clone());
        let n = Notification::new()
            .with_type(NotificationType::Info)
            .content(move |_, _, cx| {
                let this = cx.entity().downgrade();
                let (w, id) = (w_never.clone(), id_never.clone());
                v_flex()
                    .gap_1()
                    .child(div().text_sm().child(message.clone()))
                    .when(!description.is_empty(), |d| {
                        d.child(div().text_xs().opacity(0.8).child(description.clone()))
                    })
                    .child(
                        h_flex().pt_1().child(
                            Button::new("recommend-never")
                                .ghost()
                                .xsmall()
                                .label(never.clone())
                                .on_click(move |_, window, cx| {
                                    let id = id.clone();
                                    w.update(cx, |ws, cx| ws.ignore_recommendation(id, window, cx)).ok();
                                    this.update(cx, |n, cx| n.dismiss(window, cx)).ok();
                                }),
                        ),
                    )
                    .into_any_element()
            })
            .action(move |_, _, cx| {
                let this = cx.entity().downgrade();
                let (w, e) = (w_install.clone(), e_install.clone());
                Button::new("recommend-install")
                    .small()
                    .primary()
                    .label(install.clone())
                    .on_click(move |_, window, cx| {
                        let e = e.clone();
                        w.update(cx, |ws, cx| ws.install_recommended(e, window, cx)).ok();
                        this.update(cx, |n, cx| n.dismiss(window, cx)).ok();
                    })
            });
        window.push_notification(n, cx);
    }

    /// 拡張機能の画面を開き、権限を見せて確かめてからインストールする（画面のインストールと同じ）。
    fn install_recommended(&mut self, entry: IndexEntry, window: &mut Window, cx: &mut Context<Self>) {
        self.open_extensions(window, cx);
        if let Some(page) = self.extensions_page.as_ref().and_then(|p| p.upgrade()) {
            page.update(cx, |p, cx| p.confirm_install(entry, window, cx));
        }
    }

    /// 「今後表示しない」: 設定の `ignored_recommendations` に足す。
    fn ignore_recommendation(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let mut list = settings::ActiveSettings::get(cx).ignored_recommendations.clone();
        if !list.contains(&id) {
            list.push(id);
        }
        self.choose_setting("ignored_recommendations", serde_json::json!(list), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use extension_host::registry::IndexLanguage;

    use super::*;

    fn entry(id: &str, publisher: &str, exts: &[&str], files: &[&str]) -> IndexEntry {
        let mut e: IndexEntry = serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "version": "1.0.0", "publisher": publisher,
            "download": "x.tar.gz", "sha256": "0"
        }))
        .unwrap();
        e.languages = vec![IndexLanguage {
            name: id.trim_start_matches("x.").into(),
            title: None,
            extensions: exts.iter().map(|s| s.to_string()).collect(),
            file_names: files.iter().map(|s| s.to_string()).collect(),
        }];
        e
    }

    #[test]
    fn picks_an_extension_for_the_file() {
        let index = Index {
            version: 1,
            extensions: vec![
                entry("x.go", "someone", &["go"], &[]),
                entry("x.vue", "nucleus", &["vue"], &[]),
                entry("x.go2", "nucleus", &["go"], &[]),
                entry("x.make", "nucleus", &[], &["Makefile"]),
            ],
        };
        let none = HashSet::new();
        let id = |f: &str, installed: &HashSet<String>, langs: &HashSet<String>, skip: &HashSet<String>| {
            pick(&index, f, installed, langs, skip).map(|(e, _)| e.id.clone())
        };
        // 公式を先に。
        assert_eq!(id("main.go", &none, &none, &none).as_deref(), Some("x.go2"));
        assert_eq!(id("App.VUE", &none, &none, &none).as_deref(), Some("x.vue"));
        assert_eq!(id("makefile", &none, &none, &none).as_deref(), Some("x.make"));
        assert_eq!(id("README", &none, &none, &none), None);
        // 入っているもの・勧めないものは除く。
        let skip: HashSet<String> = ["x.go2".to_string()].into();
        assert_eq!(id("main.go", &none, &none, &skip).as_deref(), Some("x.go"));
        // その言語を入っている拡張機能が扱っていれば勧めない。
        let langs: HashSet<String> = ["vue".to_string()].into();
        assert_eq!(id("App.vue", &none, &langs, &none), None);
    }
}
