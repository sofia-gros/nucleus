//! 未保存の変更の控え。アプリが落ちたり強く終わらされたりしても、次にそのファイルを開いたときに戻せる。
//!
//! 編集が止まって 2 秒たったら、データの置き場の `backups/<印>.json` に書く（パスと中身）。保存したり、
//! 保存せずに閉じたりしたら空にする。デスクトップ版の持ち主だけ（入った人やブラウザ版は控えない）。

use std::{path::Path, time::Duration};

use editor::EditorPanel;
use gpui_kit::{
    AppContext as _, Context, Entity, Window, component::WindowExt as _, component::notification::Notification,
};
use i18n::Translate as _;
use remote::RemoteExt as _;
use serde::{Deserialize, Serialize};

use crate::Workspace;

#[derive(Serialize, Deserialize)]
struct Backup {
    path: String,
    text: String,
}

fn enabled(cx: &gpui_kit::App) -> bool {
    !crate::is_guest(cx) && !cfg!(target_family = "wasm")
}

fn backup_path(path: &Path, cx: &gpui_kit::App) -> std::path::PathBuf {
    let h = remote::wire(path).bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    });
    cx.data_file("backups").join(format!("{h:016x}.json"))
}

impl Workspace {
    /// 編集のたびに呼ぶ。止まって 2 秒たったら控えを書く（未保存なら）。
    pub(crate) fn schedule_backup(&mut self, editor: &Entity<EditorPanel>, cx: &mut Context<Self>) {
        if !enabled(cx) {
            return;
        }
        let path = editor.read(cx).path().to_path_buf();
        let weak = editor.downgrade();
        let task = cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let Ok(Some((dirty, text, file))) =
                weak.update(cx, |e, cx| Some((e.is_dirty(), e.text(cx), backup_path(e.path(), cx))))
            else {
                return;
            };
            let client = cx.update(|cx| cx.remote());
            let body = if dirty {
                serde_json::to_vec(&Backup {
                    path: remote::wire(&path),
                    text,
                })
                .unwrap_or_default()
            } else {
                Vec::new()
            };
            if let Some(dir) = file.parent() {
                let _ = client.create_dir(dir).await;
            }
            let _ = client.write_file(&file, body).await;
        });
        self.backup_tasks.insert(editor.read(cx).path().to_path_buf(), task);
    }

    /// 保存した・保存せずに閉じた: 控えを空にする。
    pub(crate) fn clear_backup(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !enabled(cx) {
            return;
        }
        self.backup_tasks.remove(path);
        let file = backup_path(path, cx);
        let client = cx.remote();
        cx.background_spawn(async move {
            if client.exists(&file).await.unwrap_or(false) {
                let _ = client.write_file(&file, Vec::new()).await;
            }
        })
        .detach();
    }

    /// 開いたファイルに控えがあれば（前に落ちたなど）、その中身に戻して知らせる（未保存のまま）。
    pub(crate) fn restore_backup(&mut self, editor: &Entity<EditorPanel>, window: &mut Window, cx: &mut Context<Self>) {
        if !enabled(cx) {
            return;
        }
        let file = backup_path(editor.read(cx).path(), cx);
        let read = cx.remote().read_file(&file, 64 << 20);
        let weak = editor.downgrade();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(bytes) = read.await else { return };
            let Ok(b) = serde_json::from_slice::<Backup>(&bytes) else {
                return;
            };
            cx.update(|window, cx| {
                weak.update(cx, |e, cx| {
                    if remote::wire(e.path()) != b.path || e.text(cx) == b.text {
                        return;
                    }
                    e.restore_text(&b.text, window, cx);
                    let msg = cx.t_args(
                        "core.notify.restored-backup",
                        &[("file", e.file_name().to_string().into())],
                    );
                    window.push_notification(Notification::info(msg), cx);
                })
                .ok();
            })
            .ok();
        })
        .detach();
    }
}
