//! ユーザーのキーの割り当て（設定と同じ場所の `keybindings.json`）。
//!
//! ```json
//! [
//!   { "key": "ctrl-k ctrl-c", "command": "editor::ToggleComment" },
//!   { "key": "f5", "command": "workspace::NewTerminal", "context": "Workspace" }
//! ]
//! ```
//!
//! 後に書いたものほど優先される。起動したときと、ファイルを保存したときに読む（消した割り当ては、次の起動から外れる）。

use gpui_kit::{App, Context, KeyBinding, Window, component::WindowExt as _};
use i18n::Translate as _;
use remote::RemoteExt as _;
use serde::Deserialize;

use crate::Workspace;

#[derive(Deserialize)]
struct Entry {
    key: String,
    command: String,
    #[serde(default)]
    context: Option<String>,
    #[serde(default)]
    args: Option<serde_json::Value>,
}

pub(crate) const TEMPLATE: &str = r#"// キーの割り当て。後に書いたものほど優先されます。
// command はコマンドの名前です（例: editor::ToggleComment、workspace::GoToLine、workspace::NewTerminal）。
// context を書くと、その場所だけで効きます（Workspace、EditorPanel など）。
[
  // { "key": "ctrl-k ctrl-c", "command": "editor::ToggleComment" }
]
"#;

/// JSON（コメント可）を読んで、割り当てを足す。読めなかったものの説明を返す。
pub(crate) fn apply(text: &str, cx: &mut App) -> Vec<String> {
    let entries: Vec<Entry> = match serde_json::from_str(&settings::strip_comments(text)) {
        Ok(e) => e,
        Err(e) => return vec![e.to_string()],
    };
    let mut errors = Vec::new();
    let mut bindings = Vec::new();
    for e in entries {
        let action = match cx.build_action(&e.command, e.args) {
            Ok(a) => a,
            Err(err) => {
                errors.push(format!("{}: {err}", e.command));
                continue;
            }
        };
        let context = match e.context.as_deref().map(gpui_kit::KeyBindingContextPredicate::parse) {
            Some(Ok(p)) => Some(std::rc::Rc::new(p)),
            Some(Err(err)) => {
                errors.push(format!("{}: {err}", e.key));
                continue;
            }
            None => None,
        };
        match KeyBinding::load(&e.key, action, context, false, None, cx) {
            Ok(b) => bindings.push(b),
            Err(err) => errors.push(format!("{}: {err}", e.key)),
        }
    }
    cx.bind_keys(bindings);
    errors
}

pub(crate) fn path(cx: &App) -> std::path::PathBuf {
    cx.user_settings_path().with_file_name("keybindings.json")
}

impl Workspace {
    /// 起動したときに読む。
    pub(crate) fn load_keybindings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read = cx.remote().read_file(&path(cx), 1 << 20);
        cx.spawn_in(window, async move |_, cx| {
            let Ok(bytes) = read.await else { return };
            cx.update(|window, cx| {
                let errors = apply(&String::from_utf8_lossy(&bytes), cx);
                if !errors.is_empty() {
                    let msg = cx.t_args("core.keymap.errors", &[("errors", errors.join(" / ").into())]);
                    window.push_notification(gpui_kit::component::notification::Notification::error(msg), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// キーの割り当てのファイルを開く（なければ作る）。
    pub(crate) fn open_keybindings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = path(cx);
        let client = cx.remote();
        cx.spawn_in(window, async move |this, cx| {
            if !client.exists(&path).await.unwrap_or(false) {
                if let Some(dir) = path.parent() {
                    let _ = client.create_dir(dir).await;
                }
                if let Err(e) = client.write_file(&path, TEMPLATE.as_bytes().to_vec()).await {
                    log::error!("キーの割り当てのファイルを作れなかった: {e}");
                    return;
                }
            }
            this.update_in(cx, |this, window, cx| this.open_file(path, window, cx))
                .ok();
        })
        .detach();
    }
}
