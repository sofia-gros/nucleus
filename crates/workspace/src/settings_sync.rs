//! 設定の読み込み・監視・反映（テーマ、表示言語、フォント、キーバインド）。

use std::{path::PathBuf, sync::Arc, time::Duration};

use futures::StreamExt as _;
use gpui_kit::KeyBindingContextPredicate;
use gpui_kit::{App, Context, KeyBinding, Window, component::WindowExt as _, component::notification::Notification};
use i18n::Translate as _;
use remote::RemoteExt as _;
use settings::{ActiveSettings, Settings};

use crate::Workspace;

/// 起動時に一度だけ同期的に読む（ウィンドウを開く前。小さな JSON なので最初のフレームを遅らせない）。
pub fn init(cx: &mut App) -> Vec<String> {
    // ホストがつないだときに渡したユーザー設定の中身から読む（ファイルはホストにある）。
    let info = cx.host_info();
    let loaded = settings::load_texts(&[(cx.user_settings_path(), Ok(info.user_settings_text.clone()))]);
    apply(&loaded.settings, None, cx);
    apply_keymap(&loaded.settings, cx);
    cx.set_global(ActiveSettings(Arc::new(loaded.settings)));
    for w in &loaded.warnings {
        log::warn!("{w}");
    }
    loaded.errors
}

/// 選べるテーマ（同梱テーマと、Extension が `theme.colors` で提供するもの）。
pub fn available_themes(cx: &App) -> Vec<theme::ThemeFile> {
    let mut all: Vec<theme::ThemeFile> = [theme::Mode::Dark, theme::Mode::Light]
        .into_iter()
        .map(theme::builtin)
        .collect();
    if let Some(store) = extension_host::ExtensionStore::get(cx) {
        all.extend(store.themes().cloned());
    }
    all
}

fn theme_file(name: &str, cx: &App) -> Option<theme::ThemeFile> {
    available_themes(cx).into_iter().find(|t| t.name == name)
}

/// Extension の読み込みが終わったら、テーマ（拡張 Token を含む）と言語の対応付けを反映し直す。
pub fn on_extensions_changed(cx: &mut App) {
    let Some(store) = extension_host::ExtensionStore::get(cx) else {
        return;
    };
    if store.stage != extension_host::Stage::Ready {
        return;
    }
    // 言語の対応と情報: 本体の一覧（gpui-kit に文法がある言語）に、有効な言語の拡張機能を重ねる。
    // 同じ言語を宣言した拡張機能が複数あれば、先のものを使う。
    let mut overrides = editor::LanguageOverrides::builtin();
    let mut seen = std::collections::HashSet::new();
    for l in store.languages() {
        if !seen.insert(l.name.as_str()) {
            continue;
        }
        let info = editor::LanguageInfo {
            title: l.title(),
            lsp_id: l.lsp_id().to_string(),
            line_comment: l.line_comment.clone(),
        };
        overrides.add(
            &l.name,
            info,
            l.extensions.iter().map(String::as_str),
            l.file_names.iter().map(String::as_str),
        );
    }
    // 色分けの文法（ブラウザ版はまだ色分けしない）。
    #[cfg(not(target_family = "wasm"))]
    {
        let grammars: Vec<_> = store.grammars().cloned().collect();
        crate::grammars::register(&grammars);
    }
    cx.set_global(overrides);
    let s = ActiveSettings::get(cx);
    apply_theme(&s, cx);
}

fn apply_theme(s: &Settings, cx: &mut App) {
    match theme_file(&s.theme, cx) {
        Some(mut file) => {
            let mut fonts = file.fonts.clone().unwrap_or_default();
            fonts.mono = s.editor.font_family.clone();
            // window.zoom_level はエディタの文字にも効かせる（画面のほかの部分は rem の大きさで変わる）。
            fonts.mono_size = s.editor.font_size * s.window.zoom();
            file.fonts = Some(fonts);
            if let Some(name) = &s.syntax_theme
                && let Some(store) = extension_host::ExtensionStore::get(cx)
            {
                match store.syntax_themes().find(|t| &t.name == name) {
                    Some(t) => t.apply_to(&mut file),
                    // 読み込みの前は、まだ見つからない（読み込み後に反映し直す）。
                    None if store.stage == extension_host::Stage::Ready => {
                        log::info!("syntax テーマ `{name}` が見つからない（UI テーマの色分けを使う）")
                    }
                    None => {}
                }
            }
            let tokens = extension_host::ExtensionStore::get(cx)
                .map(|e| e.tokens.clone())
                .unwrap_or_default();
            theme::apply(&file, &tokens, cx);
            update_editor_decor(s, cx);
        }
        None => {
            // Extension の読み込み前は、Extension のテーマはまだ見つからない（読み込み後に反映し直す）。
            let loading =
                extension_host::ExtensionStore::get(cx).is_none_or(|e| e.stage != extension_host::Stage::Ready);
            if !loading {
                log::warn!("テーマ `{}` が見つからない", s.theme);
            }
        }
    }
}

/// エディタのインデントの縦線と括弧の色を決める（テーマの色と、有効な拡張機能の
/// `indent_colors`・`bracket_colors` の宣言と、その設定の値から）。変わったときだけ置き直す。
pub fn update_editor_decor(s: &Settings, cx: &mut App) {
    use theme::{Token, TokenColors as _};
    let settings = &s.extension_settings;
    let mut decor = editor::EditorDecor::default();
    decor.indent.guide = Some(cx.token(Token::HighlightEditorIndentGuide));
    decor.indent.active_guide = Some(cx.token(Token::HighlightEditorIndentGuideActive));
    if let Some(store) = extension_host::ExtensionStore::get(cx) {
        for e in store.enabled() {
            let m = &e.manifest;
            let value = |key: &str| -> Option<serde_json::Value> {
                let decl = m.contributes.settings.iter().find(|s| s.key == key)?;
                Some(
                    settings
                        .get(&m.id)
                        .and_then(|v| v.get(key))
                        .filter(|v| decl.accepts(v))
                        .cloned()
                        .unwrap_or_else(|| decl.default.clone()),
                )
            };
            let colors = |keys: &[String]| -> Vec<gpui_kit::Hsla> {
                keys.iter()
                    .filter_map(|k| value(k)?.as_str().and_then(theme::Color::parse_hex))
                    .map(Into::into)
                    .collect()
            };
            // 同じ宣言が複数あれば、先の拡張機能を使う。
            if let Some(c) = &m.contributes.indent_colors
                && decor.indent.levels.is_empty()
            {
                decor.indent.levels = colors(&c.colors);
                decor.indent.fill = c
                    .style
                    .as_deref()
                    .and_then(value)
                    .is_some_and(|v| v.as_str() == Some("fill"));
                if decor.indent.fill {
                    // 塗りは、色をそのまま使うと文字が読みにくいので薄くする。
                    let opacity = c
                        .fill_opacity
                        .as_deref()
                        .and_then(value)
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.15) as f32;
                    for l in &mut decor.indent.levels {
                        *l = l.opacity(opacity);
                    }
                }
            }
            if let Some(c) = &m.contributes.bracket_colors
                && decor.brackets.is_empty()
            {
                decor.brackets = colors(&c.colors);
            }
        }
    }
    if cx.try_global::<editor::EditorDecor>() != Some(&decor) {
        cx.set_global(decor);
    }
}

/// 設定を反映する。`prev` と同じ項目は触らない（言語の切り替えなどで全画面を描き直さないため）。
pub fn apply(s: &Settings, prev: Option<&Settings>, cx: &mut App) {
    let theme_changed = prev.is_none_or(|p| {
        p.theme != s.theme
            || p.syntax_theme != s.syntax_theme
            || p.editor.font_family != s.editor.font_family
            || p.editor.font_size != s.editor.font_size
            || p.window.zoom_level != s.window.zoom_level
    });
    if theme_changed {
        apply_theme(s, cx);
    } else if prev.is_some_and(|p| p.extension_settings != s.extension_settings) {
        update_editor_decor(s, cx);
    }
    if prev.is_none_or(|p| p.language != s.language) {
        let lang = s
            .language
            .as_deref()
            .and_then(|l| l.parse().ok())
            .unwrap_or_else(i18n::detect_language);
        if cx.try_global::<i18n::I18n>().is_some() {
            i18n::set_language(lang, cx);
        }
    }
}

/// 設定のキーバインドを登録する（gpui は個別の解除ができないので、変更は再起動後に反映）。
fn apply_keymap(s: &Settings, cx: &mut App) {
    let mut bindings = Vec::new();
    for entry in &s.keymap {
        let action = match cx.build_action(&entry.command, None) {
            Ok(a) => a,
            Err(e) => {
                log::warn!("keymap: `{}` は使えない: {e}", entry.command);
                continue;
            }
        };
        let context = match entry.context.as_deref().map(KeyBindingContextPredicate::parse) {
            Some(Ok(p)) => Some(p.into()),
            Some(Err(e)) => {
                log::warn!("keymap: context `{:?}` が読めない: {e}", entry.context);
                continue;
            }
            None => None,
        };
        match KeyBinding::load(&entry.key, action, context, false, None, cx) {
            Ok(b) => bindings.push(b),
            Err(e) => log::warn!("keymap: `{}` が読めない: {e}", entry.key),
        }
    }
    cx.bind_keys(bindings);
}

impl Workspace {
    /// ユーザー設定とワークスペース設定のファイルを監視し、保存されたら反映する。
    pub(crate) fn watch_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let user = Some(cx.user_settings_path());
        let workspace = self
            .project
            .read(cx)
            .root()
            // 制限モードでは、フォルダの設定（言語サーバーのコマンドなどを書ける）を読まない。
            .filter(|_| self.trusted())
            .map(|r| settings::workspace_settings_path(&r));
        let client = cx.remote();
        let mut rx = client.subscribe_where(|e| matches!(e, remote::Event::DirChanged(_)));
        let dirs: Vec<PathBuf> = [&user, &workspace]
            .into_iter()
            .flatten()
            .filter_map(|p| p.parent().map(PathBuf::from))
            .collect();
        for dir in &dirs {
            client.watch(dir);
        }
        let ours = move |e: &remote::Event| match e {
            remote::Event::DirChanged(d) => dirs.iter().any(|x| *x == remote::unwire(d)),
            _ => false,
        };
        self.reload_settings(user.clone(), workspace.clone(), window, cx);
        self._settings_task = Some(cx.spawn_in(window, async move |this, cx| {
            while let Some(e) = rx.next().await {
                if !ours(&e) {
                    continue;
                }
                cx.background_executor().timer(Duration::from_millis(100)).await;
                while rx.try_recv().is_ok() {}
                let (u, w) = (user.clone(), workspace.clone());
                if this
                    .update_in(cx, |this, window, cx| this.reload_settings(u, w, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn reload_settings(
        &mut self,
        user: Option<PathBuf>,
        workspace: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 設定のファイルはホストにある。読んでから重ねる。
        let client = cx.remote();
        cx.spawn_in(window, async move |_, cx| {
            let mut layers = Vec::new();
            for path in [user, workspace].into_iter().flatten() {
                let text = match client.read_file(&path, 4 << 20).await {
                    Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
                    Err(e) if e.kind == remote::ErrorKind::NotFound => Ok(None),
                    Err(e) => Err(e.message),
                };
                layers.push((path, text));
            }
            let loaded = settings::load_texts(&layers);
            cx.update(|window, cx| {
                for w in &loaded.warnings {
                    log::warn!("{w}");
                }
                for e in &loaded.errors {
                    let msg = cx.t_args("core.notify.settings-error", &[("error", e.clone().into())]);
                    window.push_notification(Notification::error(msg), cx);
                }
                let prev = ActiveSettings::get(cx);
                if *prev != loaded.settings {
                    if prev.keymap != loaded.settings.keymap {
                        window.push_notification(Notification::info(cx.t("core.notify.keymap-restart")), cx);
                    }
                    apply(&loaded.settings, Some(&prev), cx);
                    cx.set_global(ActiveSettings(Arc::new(loaded.settings)));
                }
            })
            .ok();
        })
        .detach();
    }

    /// ユーザー設定ファイルを開く（なければひな形を作る）。
    pub(crate) fn open_user_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = cx.user_settings_path();
        let create = create_if_missing(cx.remote(), path.clone(), settings::USER_TEMPLATE);
        cx.spawn_in(window, async move |this, cx| {
            if let Err(e) = create.await {
                log::error!("設定ファイルを作れなかった: {e}");
                return;
            }
            this.update_in(cx, |this, window, cx| {
                this.open_file(path, window, cx);
                // ファイルを新しく作った場合に備えて監視を張り直す。
                this.watch_settings(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// ワークスペース設定ファイルを開く（なければ空のファイルを作る）。
    pub(crate) fn open_workspace_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.project.read(cx).root() else {
            return;
        };
        let path = settings::workspace_settings_path(&root);
        let create = create_if_missing(
            cx.remote(),
            path.clone(),
            "// このフォルダだけの設定（ユーザー設定を上書きします）\n{\n}\n",
        );
        cx.spawn_in(window, async move |this, cx| {
            if create.await.is_ok() {
                this.update_in(cx, |this, window, cx| {
                    this.open_file(path, window, cx);
                    this.watch_settings(window, cx);
                })
                .ok();
            }
        })
        .detach();
    }
}

/// ファイルがなければ、中身 `text` で作る（ホストで）。
async fn create_if_missing(
    client: remote::Client,
    path: PathBuf,
    text: &'static str,
) -> Result<(), remote::RemoteError> {
    if client.exists(&path).await? {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        client.create_dir(dir).await?;
    }
    client.write_file(&path, text.as_bytes().to_vec()).await
}
