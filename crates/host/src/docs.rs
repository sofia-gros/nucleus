//! 同時編集の文書（ファイルごとに 1 つ）。開いている人の変更を入れて、ほかの人へ送る。

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};

use coedit::SharedText;
use remote::{ErrorKind, Event, RemoteError};

use crate::{ConnInner, Connection};

#[derive(Default)]
pub(crate) struct Docs {
    docs: Mutex<HashMap<String, Doc>>,
    /// 誰がどのファイルにいるか（カーソルを送ってきたファイル）。
    presence: Mutex<Vec<(Weak<ConnInner>, remote::Presence)>>,
}

struct Doc {
    text: SharedText,
    /// 開いている人と、その人が使ったパスの書き方。
    openers: Vec<(Weak<ConnInner>, String)>,
}

/// 同じファイルなら同じ鍵になるように（書き方の違い、`\\?\` など）。
fn key(path: &str) -> String {
    std::fs::canonicalize(path)
        .map(|p| remote::wire(&crate::fs::simplify(p)))
        .unwrap_or_else(|_| path.to_string())
}

impl Docs {
    pub(crate) fn open(&self, conn: &Connection, path: &str, text: Option<String>) -> Result<Vec<u8>, RemoteError> {
        let k = key(path);
        let mut docs = self.docs.lock().unwrap();
        if !docs.contains_key(&k) {
            let initial = match text {
                Some(t) => t,
                None => match std::fs::read(path) {
                    Ok(bytes) => String::from_utf8(bytes).map_err(|_| {
                        RemoteError::new(ErrorKind::Other, "UTF-8 ではないファイルは同時に編集できない")
                    })?,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                    Err(e) => return Err(e.into()),
                },
            };
            docs.insert(
                k.clone(),
                Doc {
                    text: SharedText::new(&initial),
                    openers: Vec::new(),
                },
            );
        }
        let doc = docs.get_mut(&k).expect("inserted above");
        doc.openers
            .retain(|(c, _)| c.strong_count() > 0 && !c.ptr_eq(&Arc::downgrade(&conn.0)));
        doc.openers.push((Arc::downgrade(&conn.0), path.to_string()));
        Ok(doc.text.state())
    }

    pub(crate) fn update(&self, conn: &Connection, path: &str, update: &[u8]) {
        let k = key(path);
        let targets = {
            let docs = self.docs.lock().unwrap();
            let Some(doc) = docs.get(&k) else { return };
            if let Err(e) = doc.text.apply(update) {
                log::warn!("同時編集の変更を入れられない（{path}）: {e}");
                return;
            }
            others(doc, conn)
        };
        for (c, p) in targets {
            c.event(Event::DocUpdate {
                path: p,
                update: update.to_vec(),
            });
        }
    }

    pub(crate) fn cursor(&self, conn: &Connection, path: &str, ranges: Vec<(u32, u32)>) {
        let targets = {
            let docs = self.docs.lock().unwrap();
            let Some(doc) = docs.get(&key(path)) else { return };
            others(doc, conn)
        };
        let me = conn.peer();
        let name = if me.owner {
            conn.0.host.owner_name().unwrap_or_default()
        } else {
            me.name.clone()
        };
        self.set_presence(conn, (!ranges.is_empty()).then(|| key(path)), path, &name);
        for (c, p) in targets {
            c.event(Event::DocCursor {
                path: p,
                peer: me.id,
                name: name.clone(),
                ranges: ranges.clone(),
            });
        }
    }

    pub(crate) fn saved(&self, conn: &Connection, path: &str, hash: u64) {
        let targets = {
            let docs = self.docs.lock().unwrap();
            let Some(doc) = docs.get(&key(path)) else { return };
            others(doc, conn)
        };
        for (c, p) in targets {
            c.event(Event::DocSaved { path: p, hash });
        }
    }

    pub(crate) fn close(&self, conn: &Connection, path: &str) {
        // ほかの人に、カーソルを消してもらう。
        self.cursor(conn, path, Vec::new());
        let k = key(path);
        let mut docs = self.docs.lock().unwrap();
        if let Some(doc) = docs.get_mut(&k) {
            let me = Arc::downgrade(&conn.0);
            doc.openers.retain(|(c, _)| c.strong_count() > 0 && !c.ptr_eq(&me));
            if doc.openers.is_empty() {
                docs.remove(&k);
            }
        }
    }

    /// つながりが切れた: 開いていたものをすべて閉じる。
    pub(crate) fn close_all(&self, conn: &Connection) {
        let me = Arc::downgrade(&conn.0);
        let paths: Vec<String> = self
            .docs
            .lock()
            .unwrap()
            .values()
            .flat_map(|d| d.openers.iter().filter(|(c, _)| c.ptr_eq(&me)).map(|(_, p)| p.clone()))
            .collect();
        for p in paths {
            self.close(conn, &p);
        }
        self.forget(conn);
    }

    /// いるファイルを変える（`at` が None なら、`path` から去った）。変わったら全員に知らせる。
    fn set_presence(&self, conn: &Connection, at: Option<String>, path: &str, name: &str) {
        let me = Arc::downgrade(&conn.0);
        let changed = {
            let mut list = self.presence.lock().unwrap();
            list.retain(|(c, _)| c.strong_count() > 0);
            let current = list.iter().position(|(c, _)| c.ptr_eq(&me));
            match (at, current) {
                (Some(at), Some(i)) if list[i].1.path == at && list[i].1.name == name => false,
                (Some(at), Some(i)) => {
                    list[i].1.path = at;
                    list[i].1.name = name.to_string();
                    true
                }
                (Some(at), None) => {
                    list.push((
                        me,
                        remote::Presence {
                            peer: conn.peer().id,
                            name: name.to_string(),
                            path: at,
                        },
                    ));
                    true
                }
                (None, Some(i)) if list[i].1.path == key(path) => {
                    list.remove(i);
                    true
                }
                (None, _) => false,
            }
        };
        if changed {
            self.broadcast_presence(&conn.0.host);
        }
    }

    pub(crate) fn presence(&self) -> Vec<remote::Presence> {
        self.presence
            .lock()
            .unwrap()
            .iter()
            .filter(|(c, _)| c.strong_count() > 0)
            .map(|(_, p)| p.clone())
            .collect()
    }

    fn broadcast_presence(&self, host: &crate::Host) {
        host.broadcast(Event::Presence(self.presence()));
    }

    /// つながりが切れた人を、一覧から消す。
    pub(crate) fn forget(&self, conn: &Connection) {
        let me = Arc::downgrade(&conn.0);
        let removed = {
            let mut list = self.presence.lock().unwrap();
            let before = list.len();
            list.retain(|(c, _)| !c.ptr_eq(&me) && c.strong_count() > 0);
            before != list.len()
        };
        if removed {
            self.broadcast_presence(&conn.0.host);
        }
    }

    #[cfg(test)]
    pub(crate) fn text(&self, path: &str) -> Option<String> {
        self.docs.lock().unwrap().get(&key(path)).map(|d| d.text.text())
    }
}

fn others(doc: &Doc, conn: &Connection) -> Vec<(Connection, String)> {
    let me = Arc::downgrade(&conn.0);
    doc.openers
        .iter()
        .filter(|(c, _)| !c.ptr_eq(&me))
        .filter_map(|(c, p)| c.upgrade().map(|c| (Connection(c), p.clone())))
        .collect()
}
