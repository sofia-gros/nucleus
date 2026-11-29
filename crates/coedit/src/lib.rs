//! 同時編集の文書（yrs の CRDT）。ホストが 1 つ、開いている画面がそれぞれ 1 つ持ち、変更（update）を送り合う。
//! どの順に届いても、みんな同じ中身になる。
//!
//! 位置はすべて UTF-8 のバイト（エディタと同じ）。

use std::ops::Range;
use std::sync::{Arc, Mutex};

use yrs::{
    Doc, GetString as _, OffsetKind, Options, ReadTxn as _, StateVector, Text as _, TextRef, Transact as _, Update,
    types::{Delta, Observable as _},
    updates::decoder::Decode as _,
};

const NAME: &str = "text";

/// 置き換え（バイトの範囲と、新しい文字）。
pub type Edit = (Range<usize>, String);

pub struct SharedText {
    doc: Doc,
    text: TextRef,
    /// ほかの人の変更を入れたときに、何が変わったか（observe が書く）。
    changes: Arc<Mutex<Vec<Edit>>>,
}

impl SharedText {
    fn with_doc(doc: Doc) -> SharedText {
        let text = doc.get_or_insert_text(NAME);
        let changes: Arc<Mutex<Vec<Edit>>> = Arc::default();
        let sink = changes.clone();
        text.observe("coedit", move |txn, event| {
            // delta は前から順に: Retain は飛ばす、Inserted は入れる、Deleted は消す。位置は変更後の文書で数える。
            let mut at = 0usize;
            let mut out = sink.lock().unwrap();
            for d in event.delta(txn) {
                match d {
                    Delta::Retain(n, _) => at += *n as usize,
                    Delta::Inserted(value, _) => {
                        let s = match value {
                            yrs::Out::Any(yrs::Any::String(s)) => s.to_string(),
                            other => other.to_string(),
                        };
                        out.push((at..at, s.clone()));
                        at += s.len();
                    }
                    Delta::Deleted(n) => out.push((at..at + *n as usize, String::new())),
                }
            }
        });
        SharedText { doc, text, changes }
    }

    fn new_doc() -> Doc {
        Doc::with_options(Options {
            offset_kind: OffsetKind::Bytes,
            ..Options::default()
        })
    }

    /// 最初の中身から作る（ホストが、ファイルの中身か持ち主の画面の中身で）。
    pub fn new(initial: &str) -> SharedText {
        let this = SharedText::with_doc(Self::new_doc());
        {
            let mut txn = this.doc.transact_mut();
            this.text.insert(&mut txn, 0, initial);
        }
        this.changes.lock().unwrap().clear();
        this
    }

    /// ホストから受け取った全体（[`Self::state`]）から作る（画面が）。
    pub fn from_state(state: &[u8]) -> Result<SharedText, String> {
        let this = SharedText::with_doc(Self::new_doc());
        this.apply(state)?;
        this.changes.lock().unwrap().clear();
        Ok(this)
    }

    /// いまの全体（新しく開いた人に渡す）。
    pub fn state(&self) -> Vec<u8> {
        self.doc.transact().encode_state_as_update_v1(&StateVector::default())
    }

    pub fn text(&self) -> String {
        self.text.get_string(&self.doc.transact())
    }

    pub fn len(&self) -> usize {
        self.text.len(&self.doc.transact()) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 自分の編集を入れる（`range` はいまの文書のバイト）。ほかの人へ送る変更を返す。
    pub fn edit(&self, range: Range<usize>, new_text: &str) -> Vec<u8> {
        let mut txn = self.doc.transact_mut();
        let len = self.text.len(&txn) as usize;
        let (start, end) = (range.start.min(len), range.end.min(len));
        if end > start {
            self.text.remove_range(&mut txn, start as u32, (end - start) as u32);
        }
        if !new_text.is_empty() {
            self.text.insert(&mut txn, start as u32, new_text);
        }
        let update = txn.encode_update_v1();
        drop(txn);
        // 自分の編集の変化は要らない。
        self.changes.lock().unwrap().clear();
        update
    }

    /// ほかの人の変更を入れる。文書がどう変わったかを、前から順に（それぞれ、その前の変化を入れたあとの位置で）返す。
    pub fn apply(&self, update: &[u8]) -> Result<Vec<(Range<usize>, String)>, String> {
        let update = Update::decode_v1(update).map_err(|e| e.to_string())?;
        self.doc
            .transact_mut()
            .apply_update(update)
            .map_err(|e| e.to_string())?;
        Ok(std::mem::take(&mut *self.changes.lock().unwrap()))
    }
}

/// [`SharedText::apply`] の変化（前から順、その時点の位置）を、いまの文書（変化の前）の位置にそろえる
/// （重ならない、前から順の置き換え）。エディタにまとめて入れるときに使う。
pub fn to_original_ranges(changes: &[(Range<usize>, String)]) -> Vec<(Range<usize>, String)> {
    // 前から順に入れてあり、あとの変化は前の変化より後ろにある（delta の性質）。
    // それまでの変化で増えた分を引けば、元の位置になる。
    let mut out: Vec<(Range<usize>, String)> = Vec::new();
    let mut delta = 0isize;
    for (range, text) in changes {
        let start = (range.start as isize - delta) as usize;
        let end = (range.end as isize - delta) as usize;
        // すぐ前と隣り合うもの（消してから入れる）は、1 つにまとめる。
        if let Some(last) = out.last_mut()
            && last.0.end == start
        {
            last.0.end = end;
            last.1.push_str(text);
        } else {
            out.push((start..end, text.clone()));
        }
        delta += text.len() as isize - (range.end - range.start) as isize;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replay(text: &str, edits: &[(Range<usize>, String)]) -> String {
        let mut s = text.to_string();
        for (r, t) in edits.iter().rev() {
            s.replace_range(r.clone(), t);
        }
        s
    }

    #[test]
    fn two_people_converge() {
        let host = SharedText::new("hello world\n");
        let a = SharedText::from_state(&host.state()).unwrap();
        let b = SharedText::from_state(&host.state()).unwrap();
        assert_eq!(a.text(), "hello world\n");
        // 同時に: A は先頭に、B は後ろを書き換える。
        let ua = a.edit(0..0, "日本語 ");
        let ub = b.edit(6..11, "there");
        // ホストには A、B の順。A と B は相手のものを受け取る。
        host.apply(&ua).unwrap();
        host.apply(&ub).unwrap();
        let before_b = b.text();
        let changes = b.apply(&ua).unwrap();
        assert_eq!(replay(&before_b, &to_original_ranges(&changes)), b.text());
        let before_a = a.text();
        let changes = a.apply(&ub).unwrap();
        assert_eq!(replay(&before_a, &to_original_ranges(&changes)), a.text());
        assert_eq!(a.text(), "日本語 hello there\n");
        assert_eq!(a.text(), b.text());
        assert_eq!(host.text(), a.text());
    }

    #[test]
    fn several_regions_in_one_update() {
        let host = SharedText::new("aaaa bbbb cccc");
        let a = SharedText::from_state(&host.state()).unwrap();
        let b = SharedText::from_state(&host.state()).unwrap();
        // A が何度か編集してから、まとめて届く。
        let u1 = a.edit(10..14, "C");
        let u2 = a.edit(0..4, "AAAAAA");
        let u3 = a.edit(7..7, "+");
        let before = b.text();
        let mut all = Vec::new();
        for u in [u1, u2, u3] {
            let c = b.apply(&u).unwrap();
            all.push(c);
        }
        let mut s = before;
        for c in &all {
            s = replay(&s, &to_original_ranges(c));
        }
        assert_eq!(s, a.text());
        assert_eq!(b.text(), "AAAAAA +bbbb C");
    }
}
