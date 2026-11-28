//! 最近開いたフォルダ（Welcome とメニューの「最近のプロジェクト」）。`~/.local/share/nucleus/recent.json`。

use std::path::{Path, PathBuf};

use gpui_kit::{App, Global};
use remote::RemoteExt as _;

/// 覚えておく数。
const MAX: usize = 10;

#[derive(Default)]
pub struct RecentProjects(pub Vec<PathBuf>);

impl Global for RecentProjects {}

/// 起動時に読む（ホストがつないだときに渡した recent.json の中身）。
pub fn init(cx: &mut App) {
    let list: Vec<PathBuf> = cx
        .host_info()
        .recent
        .as_deref()
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or_default();
    cx.set_global(RecentProjects(list));
}

/// 開いたフォルダを先頭に足す（書き込みはバックグラウンド）。
pub fn add(folder: &Path, cx: &mut App) {
    let mut list = cx
        .try_global::<RecentProjects>()
        .map(|r| r.0.clone())
        .unwrap_or_default();
    list.retain(|p| p != folder);
    list.insert(0, folder.to_path_buf());
    list.truncate(MAX);
    let json = serde_json::to_vec_pretty(&list).unwrap_or_default();
    cx.set_global(RecentProjects(list));
    // ホストの recent.json に書く（入っている人は、持ち主の一覧に書かない）。
    if crate::is_guest(cx) {
        return;
    }
    let client = cx.remote();
    let path = cx.data_file("recent.json");
    cx.spawn(async move |_| {
        if let Some(dir) = path.parent() {
            let _ = client.create_dir(dir).await;
        }
        let _ = client.write_file(&path, json).await;
    })
    .detach();
}

/// 表示用: （ホストの）ホームを `~` にしたパス。
pub fn display(path: &Path, cx: &App) -> String {
    if let Some(home) = cx.host_info().home.as_deref().map(remote::unwire)
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}
