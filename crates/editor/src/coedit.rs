//! 同時編集（共同開発）。ホストの文書（coedit）とエディタの中身をそろえておく。
//!
//! 自分の編集は [`InputEditsEvent`] から文書に入れてホストへ送り、ほかの人の変更は
//! `apply_remote_edits` でエディタに入れる（カーソルはそのまま、元に戻すの履歴には入らない）。

use std::collections::HashMap;
use std::ops::Range;

use coedit::SharedText;
use futures::StreamExt as _;
use gpui_kit::{Context, Task, Window, component::input::InputEditsEvent};
use remote::RemoteExt as _;

use crate::EditorPanel;

pub(crate) struct CoEdit {
    text: SharedText,
    client: remote::Client,
    /// ほかの人のカーソル（[`remote::Peer::id`] → 選んでいるところ）。
    pub(crate) cursors: HashMap<u64, Vec<(u32, u32)>>,
    /// 最後に送った自分のカーソル。
    sent_cursor: Option<(u32, u32)>,
    _events: Task<()>,
}

impl EditorPanel {
    pub fn is_coediting(&self) -> bool {
        self.coedit.is_some()
    }

    /// 同時編集を始める。`send_text` なら、ホストにまだ文書がないときにこのエディタの中身で作ってもらう
    /// （持ち主。保存していない変更も渡す）。入った人はファイルの中身で。
    pub fn start_coedit(&mut self, send_text: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.coedit.is_some() || self.coedit_starting {
            return;
        }
        self.coedit_starting = true;
        let client = cx.remote();
        let path = self.path.clone();
        let text = send_text.then(|| self.state.read(cx).value().to_string());
        let open = client.doc_open(&path, text);
        let wire = remote::wire(&path);
        let events = client.subscribe_where(move |e| match e {
            remote::Event::DocUpdate { path, .. } | remote::Event::DocCursor { path, .. } => *path == wire,
            _ => false,
        });
        cx.spawn_in(window, async move |this, cx| {
            let state = match open.await {
                Ok(s) => s,
                Err(e) => {
                    log::warn!("同時編集を始められない（{}）: {e}", path.display());
                    this.update(cx, |this, _| this.coedit_starting = false).ok();
                    return;
                }
            };
            let Ok(text) = SharedText::from_state(&state) else {
                this.update(cx, |this, _| this.coedit_starting = false).ok();
                return;
            };
            this.update_in(cx, |this, window, cx| {
                this.coedit_starting = false;
                // ホストの中身と違えば（ほかの人が先に開いていた）、ホストの中身にそろえる。
                let shared = text.text();
                let mine = this.state.read(cx).value().to_string();
                if shared != mine {
                    let edit = minimal_edit(&mine, &shared);
                    this.state.update(cx, |s, cx| s.apply_remote_edits(&[edit], window, cx));
                }
                let task = cx.spawn_in(window, async move |this, cx| {
                    let mut events = events;
                    while let Some(event) = events.next().await {
                        let alive = this.update_in(cx, |this, window, cx| this.coedit_event(event, window, cx));
                        if alive.is_err() {
                            break;
                        }
                    }
                });
                this.coedit = Some(CoEdit {
                    text,
                    client,
                    cursors: HashMap::new(),
                    sent_cursor: None,
                    _events: task,
                });
                this.send_cursor(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 同時編集をやめる（公開をやめた、タブを閉じた）。
    pub fn stop_coedit(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = self.coedit.take() {
            c.client.doc_close(&self.path);
            cx.notify();
        }
    }

    fn coedit_event(&mut self, event: remote::Event, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = &mut self.coedit else { return };
        match event {
            remote::Event::DocUpdate { update, .. } => match c.text.apply(&update) {
                Ok(changes) if !changes.is_empty() => {
                    let edits = coedit::to_original_ranges(&changes);
                    self.state.update(cx, |s, cx| s.apply_remote_edits(&edits, window, cx));
                }
                Ok(_) => {}
                Err(e) => log::warn!("同時編集の変更を入れられない: {e}"),
            },
            remote::Event::DocCursor { peer, ranges, .. } => {
                if ranges.is_empty() {
                    c.cursors.remove(&peer);
                } else {
                    c.cursors.insert(peer, ranges);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// 自分の編集を文書に入れて、ホストへ送る。
    pub(crate) fn coedit_local(&mut self, event: &InputEditsEvent) {
        if event.is_remote() {
            return;
        }
        let Some(c) = &self.coedit else { return };
        for (edit, after) in event.edits() {
            let mut range = edit.start_byte..edit.old_end_byte;
            let mut new_text = after.slice(edit.start_byte..edit.new_end_byte).to_string();
            // 大きな置き換え（日本語入力の確定など）は、本当に変わったところだけにする。
            if range.len() > 256 {
                let old = c.text.text();
                if let Some(old_part) = old.get(range.clone()) {
                    let (r, t) = minimal_edit(old_part, &new_text);
                    range = range.start + r.start..range.start + r.end;
                    new_text = t;
                }
            }
            if range.is_empty() && new_text.is_empty() {
                continue;
            }
            let update = c.text.edit(range, &new_text);
            c.client.doc_update(&self.path, update);
        }
    }

    /// 自分のカーソルが動いたら知らせる。
    pub(crate) fn send_cursor(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &mut self.coedit else { return };
        let s = self.state.read(cx);
        let sel = s.selected_range();
        let cursor = s.cursor();
        let anchor = if cursor == sel.start { sel.end } else { sel.start };
        let now = (anchor as u32, cursor as u32);
        if c.sent_cursor != Some(now) {
            c.sent_cursor = Some(now);
            c.client.doc_cursor(&self.path, vec![now]);
        }
    }

    /// ほかの人のカーソル（描くため）。
    pub fn remote_cursors(&self) -> Vec<(u64, Vec<(u32, u32)>)> {
        self.coedit
            .as_ref()
            .map(|c| c.cursors.iter().map(|(k, v)| (*k, v.clone())).collect())
            .unwrap_or_default()
    }
}

/// `old` を `new` にする、いちばん小さな 1 つの置き換え（前と後ろの同じところを除く）。
pub(crate) fn minimal_edit(old: &str, new: &str) -> (Range<usize>, String) {
    let prefix = old
        .char_indices()
        .zip(new.chars())
        .find(|((_, a), b)| a != b)
        .map(|((i, _), _)| i)
        .unwrap_or(old.len().min(new.len()));
    // 文字の境目にそろえる。
    let mut prefix = prefix;
    while !old.is_char_boundary(prefix) || !new.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let (o, n) = (&old[prefix..], &new[prefix..]);
    let mut suffix = o
        .chars()
        .rev()
        .zip(n.chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();
    suffix = suffix.min(o.len()).min(n.len());
    (prefix..old.len() - suffix, n[..n.len() - suffix].to_string())
}

#[cfg(test)]
mod tests {
    use super::minimal_edit;

    #[test]
    fn minimal_edit_keeps_the_same_parts() {
        assert_eq!(
            minimal_edit("hello world", "hello there world"),
            (6..6, "there ".into())
        );
        assert_eq!(minimal_edit("日本語です", "日本です"), (6..9, String::new()));
        assert_eq!(minimal_edit("abc", "abc"), (3..3, String::new()));
        assert_eq!(minimal_edit("", "x"), (0..0, "x".into()));
        assert_eq!(minimal_edit("aaa", "aa"), (2..3, String::new()));
    }
}
