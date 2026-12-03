//! セッション: 開いていたフォルダ・ファイル・ドックの状態を保存し、次回の起動で復元する。

use std::path::PathBuf;

use gpui_kit::{App, Context, Window, component::dock::DockPlacement, px};
use serde::{Deserialize, Serialize};

use remote::RemoteExt as _;

use crate::Workspace;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub root: Option<PathBuf>,
    pub open_files: Vec<PathBuf>,
    pub active: Option<PathBuf>,
    pub docks: Vec<DockSession>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DockSession {
    pub placement: String,
    pub open: bool,
    pub size: f32,
}

const DOCKS: [(DockPlacement, &str); 3] = [
    (DockPlacement::Left, "left"),
    (DockPlacement::Bottom, "bottom"),
    (DockPlacement::Right, "right"),
];

/// 前回のセッション（ホストがつないだときに渡した session.json の中身）。
pub fn load(cx: &App) -> Option<Session> {
    serde_json::from_str(cx.host_info().session.as_deref()?).ok()
}

/// ホストの session.json に書く。
fn write(session: &Session, cx: &App) -> impl std::future::Future<Output = Result<(), remote::RemoteError>> + use<> {
    let client = cx.remote();
    let path = cx.data_file("session.json");
    let json = serde_json::to_vec_pretty(session).unwrap_or_default();
    async move {
        if let Some(dir) = path.parent() {
            client.create_dir(dir).await?;
        }
        client.write_file(&path, json).await
    }
}

impl Workspace {
    pub(crate) fn session(&self, cx: &App) -> Session {
        let area = self.dock_area.read(cx);
        Session {
            root: self.project.read(cx).root(),
            open_files: self
                .open_order
                .iter()
                .cloned()
                .chain(self.custom_files.iter().filter_map(|(p, w)| {
                    let id = gpui_kit::component::dock::PanelId::from(w.upgrade()?.entity_id());
                    area.panel(id).is_some().then(|| p.clone())
                }))
                .collect(),
            active: self.active_editor(cx).map(|e| e.read(cx).path().to_path_buf()),
            docks: DOCKS
                .iter()
                .filter_map(|(p, name)| {
                    Some(DockSession {
                        placement: name.to_string(),
                        open: area.is_dock_open(*p),
                        size: f32::from(area.dock_size(*p)?),
                    })
                })
                .collect(),
        }
    }

    /// バックグラウンドで保存する（ファイルを開いた・閉じたときなど）。
    pub(crate) fn save_session(&mut self, cx: &mut Context<Self>) {
        if crate::is_guest(cx) {
            return;
        }
        let session = self.session(cx);
        if self.last_saved_session.as_ref() == Some(&session) {
            return;
        }
        self.last_saved_session = Some(session.clone());
        let write = write(&session, cx);
        cx.spawn(async move |_, _| {
            if let Err(e) = write.await {
                log::warn!("セッションを保存できなかった: {e}");
            }
        })
        .detach();
    }

    /// 終了時に保存する（プロセスが終わる前に書き終えるため同期で書く）。
    pub(crate) fn save_session_now(&mut self, cx: &mut Context<Self>) {
        let session = self.session(cx);
        let write = write(&session, cx);
        // 終わる前に書き終える（ホストは別のスレッド、または別のマシンで動いている）。
        #[cfg(not(target_family = "wasm"))]
        if let Err(e) = futures::executor::block_on(write) {
            log::warn!("セッションを保存できなかった: {e}");
        }
        #[cfg(target_family = "wasm")]
        cx.spawn(async move |_, _| drop(write.await)).detach();
    }

    pub(crate) fn restore_session(&mut self, session: Session, window: &mut Window, cx: &mut Context<Self>) {
        // ルートは open_main_window がホストで確かめてある。
        if let Some(root) = session.root.clone() {
            self.open_resolved(root, true, window, cx);
        }
        // もう無いファイルは開かない（ホストで確かめてから開く）。
        let client = cx.remote();
        let files = session.open_files.clone();
        let active = session.active.clone();
        cx.spawn_in(window, async move |this, cx| {
            for file in files {
                if client.exists(&file).await.unwrap_or(false) {
                    this.update_in(cx, |this, window, cx| this.open_file(file, window, cx))
                        .ok();
                }
            }
            // 最後に開くファイルがアクティブになるよう、アクティブなものを最後にもう一度開く。
            if let Some(active) = active
                && client.exists(&active).await.unwrap_or(false)
            {
                this.update_in(cx, |this, window, cx| {
                    // 読み込みが済んでいればそのタブを選び、まだなら読み終わったときに選ぶ。
                    if this.loading.is_empty() {
                        this.open_file(active, window, cx);
                    } else {
                        this.pending_active = Some(active);
                    }
                })
                .ok();
            }
        })
        .detach();
        self.dock_area.update(cx, |area, cx| {
            for d in &session.docks {
                let Some((p, _)) = DOCKS.iter().find(|(_, n)| *n == d.placement) else {
                    continue;
                };
                area.set_dock_size(*p, px(d.size.max(120.)), window, cx);
                if area.is_dock_open(*p) != d.open {
                    area.toggle_dock(*p, window, cx);
                }
            }
        });
    }
}
