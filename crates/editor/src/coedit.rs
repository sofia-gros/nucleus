//! 同時編集（共同開発）。ホストの文書（coedit）とエディタの中身をそろえておく。
//!
//! 自分の編集は [`InputEditsEvent`] から文書に入れてホストへ送り、ほかの人の変更は
//! `apply_remote_edits` でエディタに入れる（カーソルはそのまま、元に戻すの履歴には入らない）。

use std::collections::HashMap;
use std::ops::Range;

use coedit::SharedText;
use futures::StreamExt as _;
use gpui_kit::{
    Context, Hsla, SharedString, Task, Window,
    component::input::{InputEditsEvent, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle},
};
use remote::RemoteExt as _;
use theme::{Token, TokenColors as _};

use crate::EditorPanel;

pub(crate) struct CoEdit {
    text: SharedText,
    client: remote::Client,
    /// ほかの人のカーソル（[`remote::Peer::id`] → 名前と、選んでいるところ）。
    pub(crate) cursors: HashMap<u64, (String, Vec<(u32, u32)>)>,
    /// ほかの人が選んでいるところ（薄く塗る）。
    selections: Option<RangeDecorationCollection>,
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
            remote::Event::DocUpdate { path, .. }
            | remote::Event::DocCursor { path, .. }
            | remote::Event::DocSaved { path, .. } => *path == wire,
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
                    selections: None,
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
            if let Some(sel) = c.selections {
                sel.set(Vec::new(), cx);
            }
            self.state.update(cx, |s, cx| s.set_remote_carets(Vec::new(), cx));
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
            // ほかの人が保存した: 中身が同じなら、こちらも「保存済み」にする。
            remote::Event::DocSaved { hash, .. } => {
                if text_hash(&self.state.read(cx).value()) == hash {
                    self.saved_version = self.version;
                    cx.notify();
                }
            }
            remote::Event::DocCursor { peer, name, ranges, .. } => {
                if ranges.is_empty() {
                    c.cursors.remove(&peer);
                } else {
                    c.cursors.insert(peer, (name, ranges));
                }
                self.show_remote_cursors(cx);
            }
            _ => {}
        }
    }

    /// ほかの人のカーソルと選んでいるところを、エディタに描いてもらう。
    fn show_remote_cursors(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &mut self.coedit else { return };
        let mut carets = Vec::new();
        let mut fills = Vec::new();
        let mut peers: Vec<_> = c.cursors.iter().collect();
        peers.sort_by_key(|(id, _)| **id);
        for (id, (name, ranges)) in peers {
            let color = peer_color(*id, cx);
            for &(anchor, head) in ranges {
                carets.push((head as usize, color, SharedString::from(name.clone())));
                let (a, b) = (anchor.min(head) as usize, anchor.max(head) as usize);
                if a < b {
                    fills.push(
                        RangeDecoration::new(a..b)
                            .with_style(RangeDecorationStyle::Fill)
                            .with_color(color.opacity(0.25)),
                    );
                }
            }
        }
        if c.selections.is_none() {
            c.selections = Some(
                self.state
                    .update(cx, |s, cx| s.create_range_decorations_collection(Vec::new(), cx)),
            );
        }
        if let Some(sel) = &c.selections {
            sel.set(fills, cx);
        }
        self.state.update(cx, |s, cx| s.set_remote_carets(carets, cx));
        cx.notify();
    }

    /// 自分の編集を文書に入れて、ホストへ送る。
    pub(crate) fn coedit_local(&mut self, event: &InputEditsEvent, cx: &mut Context<Self>) {
        if event.is_remote() {
            return;
        }
        // ほかの人のカーソルも、自分の編集の分だけずらしておく（次の知らせまで）。
        if let Some(c) = &mut self.coedit {
            for (edit, _) in event.edits() {
                let (start, old_end, new_end) = (edit.start_byte, edit.old_end_byte, edit.new_end_byte);
                let shift = |o: u32| {
                    let o = o as usize;
                    let o = if o >= old_end {
                        o + new_end - old_end
                    } else if o > start {
                        new_end.min(o)
                    } else {
                        o
                    };
                    o as u32
                };
                for (_, ranges) in c.cursors.values_mut() {
                    for r in ranges.iter_mut() {
                        *r = (shift(r.0), shift(r.1));
                    }
                }
            }
            if !c.cursors.is_empty() {
                self.show_remote_cursors(cx);
            }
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
        // 選んだ向き（逆向きならカーソルは始まり）で、動かない端とカーソルを決める。
        let sel = s.selected_range();
        let (anchor, head) = if s.is_selection_reversed() {
            (sel.end, sel.start)
        } else {
            (sel.start, sel.end)
        };
        let now = (anchor as u32, head as u32);
        if c.sent_cursor != Some(now) {
            c.sent_cursor = Some(now);
            c.client.doc_cursor(&self.path, vec![now]);
        }
    }
}

/// 人ごとの色（つながった番号から。テーマの、見分けやすい色を順に）。カーソルとファイルの木の印で同じ色。
pub fn peer_color(id: u64, cx: &gpui_kit::App) -> Hsla {
    // 端末の色の青・紫・水色（Git の印が使う赤・黄・緑は使わない）。明るいほうも足して 6 色。
    const COLORS: [Token; 6] = [
        Token::TerminalAnsiBlue,
        Token::TerminalAnsiMagenta,
        Token::TerminalAnsiCyan,
        Token::TerminalAnsiBrightBlue,
        Token::TerminalAnsiBrightMagenta,
        Token::TerminalAnsiBrightCyan,
    ];
    cx.token(COLORS[(id % COLORS.len() as u64) as usize])
}

/// 保存した中身の印（どの環境でも同じ値になる FNV-1a）。
pub(crate) fn text_hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

impl EditorPanel {
    /// 保存したことを、同じファイルを開いているほかの人へ知らせる。
    pub(crate) fn coedit_saved(&self, text: &str) {
        if let Some(c) = &self.coedit {
            c.client.doc_saved(&self.path, text_hash(text));
        }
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
    use super::{minimal_edit, text_hash};

    #[test]
    fn saved_text_hash_is_stable() {
        // どの環境でも同じ値（FNV-1a の決まった値）。中身が違えば違う値。
        assert_eq!(text_hash(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(text_hash("a"), 0xaf63_dc4c_8601_ec8c);
        assert_ne!(text_hash("日本語"), text_hash("日本"));
    }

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
