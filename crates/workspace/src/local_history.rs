//! ローカルの履歴: 保存のたびに中身を控え、コマンドパレットの「ローカルの履歴を表示」で前の版と比べたり
//! 戻したりする（VS Code の Local History・JetBrains の Local History と同じ）。
//!
//! データの置き場の `history/<印>/` に、`entries.json`（パスと版の一覧）と、版ごとの中身 `<枠>.txt` を書く。
//! ホストには消す操作が無いので、版は `files.local_history_max_entries` 個の枠を古いものから使い回す。
//! デスクトップ版の持ち主だけ（入った人やブラウザ版は控えない）。

use std::path::{Path, PathBuf};

use editor::diff_view::DiffView;
use gpui_kit::{
    AppContext as _, Context, ParentElement as _, Styled as _, Window, actions,
    component::{
        Sizable as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        dock::{DockPlacement, panel_handle},
        notification::Notification,
        v_flex,
    },
    div,
};
use i18n::Translate as _;
use remote::RemoteExt as _;
use serde::{Deserialize, Serialize};
use theme::{Token, TokenColors as _};

use crate::Workspace;

actions!(workspace, [ShowLocalHistory]);

/// 控える中身の大きさの上限（VS Code と同じ 256 KB）。
const MAX_SIZE: usize = 256 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Entries {
    path: String,
    /// 古いものから新しいものの順。
    entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    /// 中身を書いた枠（`<slot>.txt`）。
    slot: usize,
    /// 保存した時刻（UNIX 時刻のミリ秒）。
    time: u64,
    /// 中身の印（同じ中身を続けて控えないため）。
    hash: u64,
}

fn enabled(cx: &gpui_kit::App) -> bool {
    !crate::is_guest(cx) && !cfg!(target_family = "wasm") && settings::ActiveSettings::get(cx).files.local_history
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

fn history_dir(path: &Path, cx: &gpui_kit::App) -> PathBuf {
    let h = fnv(remote::wire(path).as_bytes());
    cx.data_file("history").join(format!("{h:016x}"))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// 新しい版を足す。足す枠を返す（同じ中身が続くなら None）。
fn push_entry(list: &mut Entries, hash: u64, time: u64, max: usize) -> Option<usize> {
    if list.entries.last().is_some_and(|e| e.hash == hash) {
        return None;
    }
    let max = max.max(1);
    // 多すぎる分は古いものから外す（設定を小さくしたときも）。
    while list.entries.len() >= max {
        list.entries.remove(0);
    }
    let slot = (0..max)
        .find(|s| list.entries.iter().all(|e| e.slot != *s))
        .unwrap_or(0);
    list.entries.push(Entry { slot, time, hash });
    Some(slot)
}

/// 「3 分前」のような書き方。
fn ago(cx: &gpui_kit::App, then: u64, now: u64) -> String {
    let seconds = now.saturating_sub(then) / 1000;
    let minutes = seconds / 60;
    match minutes {
        0 if seconds < 5 => cx.t("core.local-history.just-now").to_string(),
        0 => cx
            .t_args("core.local-history.seconds", &[("count", seconds.into())])
            .to_string(),
        1..60 => cx
            .t_args("core.local-history.minutes", &[("count", minutes.into())])
            .to_string(),
        60..1440 => cx
            .t_args("core.local-history.hours", &[("count", (minutes / 60).into())])
            .to_string(),
        _ => cx
            .t_args("core.local-history.days", &[("count", (minutes / 1440).into())])
            .to_string(),
    }
}

impl Workspace {
    /// 保存したときに呼ぶ。中身を履歴に控える。
    pub(crate) fn record_local_history(&mut self, path: &Path, text: &str, cx: &mut Context<Self>) {
        if !enabled(cx) || text.len() > MAX_SIZE {
            return;
        }
        let max = settings::ActiveSettings::get(cx).files.local_history_max_entries;
        let dir = history_dir(path, cx);
        let client = cx.remote();
        let wire = remote::wire(path);
        let text = text.to_string();
        cx.background_spawn(async move {
            let index = dir.join("entries.json");
            let mut list = match client.read_file(&index, 1 << 20).await {
                Ok(bytes) => serde_json::from_slice::<Entries>(&bytes).unwrap_or_default(),
                Err(_) => Entries::default(),
            };
            list.path = wire;
            let Some(slot) = push_entry(&mut list, fnv(text.as_bytes()), now_ms(), max) else {
                return;
            };
            let _ = client.create_dir(&dir).await;
            if client
                .write_file(&dir.join(format!("{slot}.txt")), text.into_bytes())
                .await
                .is_ok()
            {
                let _ = client
                    .write_file(&index, serde_json::to_vec(&list).unwrap_or_default())
                    .await;
            }
        })
        .detach();
    }

    /// いまのファイルの履歴を一覧にする。選ぶと、その版といまの中身を比べる。
    pub(crate) fn show_local_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor(cx) else { return };
        let path = editor.read(cx).path().to_path_buf();
        let file_name = editor.read(cx).file_name().to_string();
        let dir = history_dir(&path, cx);
        let read = cx.remote().read_file(&dir.join("entries.json"), 1 << 20);
        cx.spawn_in(window, async move |this, cx| {
            let list = read
                .await
                .ok()
                .and_then(|b| serde_json::from_slice::<Entries>(&b).ok())
                .filter(|l| l.path == remote::wire(&path))
                .unwrap_or_default();
            this.update_in(cx, |_, window, cx| {
                if list.entries.is_empty() {
                    let msg = cx.t("core.local-history.empty");
                    window.push_notification(Notification::info(msg), cx);
                    return;
                }
                let now = now_ms();
                let rows: Vec<(usize, String)> = list
                    .entries
                    .iter()
                    .rev()
                    .map(|e| (e.slot, ago(cx, e.time, now)))
                    .collect();
                let title = cx.t_args("core.local-history.title", &[("file", file_name.into())]);
                let weak = cx.entity().downgrade();
                window.open_dialog(cx, move |dialog, _, cx| {
                    let buttons = rows.iter().enumerate().map(|(i, (slot, when))| {
                        let (slot, when, weak, path, dir) =
                            (*slot, when.clone(), weak.clone(), path.clone(), dir.clone());
                        Button::new(("local-history", i))
                            .ghost()
                            .small()
                            .label(when.clone())
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                weak.update(cx, |this, cx| {
                                    this.open_local_version(
                                        path.clone(),
                                        dir.join(format!("{slot}.txt")),
                                        when.clone(),
                                        window,
                                        cx,
                                    )
                                })
                                .ok();
                            })
                    });
                    dialog.title(title.clone()).w(gpui_kit::px(420.)).child(
                        v_flex()
                            .max_h(gpui_kit::px(420.))
                            .overflow_hidden()
                            .text_color(cx.token(Token::Foreground))
                            .children(buttons)
                            .child(div()),
                    )
                });
            })
            .ok();
        })
        .detach();
    }

    /// 控えた版（左）といまの中身（右）を並べた差分を開く。「この版に戻す」で戻せる。
    fn open_local_version(
        &mut self,
        path: PathBuf,
        version: PathBuf,
        when: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let client = cx.remote();
        let read = client.read_file(&version, MAX_SIZE as u64 * 2);
        let current = self
            .editors
            .get(&path)
            .and_then(|e| e.upgrade())
            .map(|e| e.read(cx).text(cx));
        cx.spawn_in(window, async move |this, cx| {
            let base = match read.await {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(e) => {
                    cx.update(|window, cx| window.push_notification(Notification::error(e.message), cx))
                        .ok();
                    return;
                }
            };
            let current = match current {
                Some(t) => t,
                None => editor::file::load(client, path.clone())
                    .await
                    .map(|l| l.text)
                    .unwrap_or_default(),
            };
            this.update_in(cx, |this, window, cx| {
                let label = cx
                    .t_args("core.local-history.label", &[("when", when.into())])
                    .to_string();
                let rel = this
                    .project
                    .read(cx)
                    .root()
                    .and_then(|r| path.strip_prefix(r).ok().map(|p| p.display().to_string()))
                    .unwrap_or_else(|| path.display().to_string());
                let language = editor::language_for(&path, cx);
                let view =
                    cx.new(|cx| DiffView::new(path, rel, label, base, current, language, false, cx).restorable());
                this._subscriptions
                    .push(cx.subscribe_in(&view, window, |this, _, e, window, cx| {
                        this.on_diff_event(e, window, cx)
                    }));
                this.diff_views.push((view.downgrade(), String::new()));
                this.dock_area.update(cx, |a, cx| {
                    a.add_panel_view(panel_handle(view), DockPlacement::Center, None, window, cx)
                });
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_slots_and_skips_unchanged_content() {
        let mut list = Entries::default();
        assert_eq!(push_entry(&mut list, 1, 10, 3), Some(0));
        assert_eq!(push_entry(&mut list, 1, 20, 3), None);
        assert_eq!(push_entry(&mut list, 2, 30, 3), Some(1));
        assert_eq!(push_entry(&mut list, 3, 40, 3), Some(2));
        // 満杯なら一番古い枠（0）を使い回す。
        assert_eq!(push_entry(&mut list, 4, 50, 3), Some(0));
        let slots: Vec<usize> = list.entries.iter().map(|e| e.slot).collect();
        assert_eq!(slots, [1, 2, 0]);
        // 数を小さくしたら、古いものを外す。
        assert_eq!(push_entry(&mut list, 5, 60, 2), Some(1));
        assert_eq!(list.entries.len(), 2);
    }
}
