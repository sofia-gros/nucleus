//! 拡張機能を動かす（WASM の実行、探して読む、入れる・消す）。画面とは extension_host::wire で話す。
//!
//! すべての接続で 1 つを共有する。拡張機能から画面へのお願い（エディタの中身を読む、など）は、
//! 拡張機能を読み込ませた接続（`owner`）に [`Notice::Ask`] で送り、答え（`Call::Answer`）を待つ。

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use extension_host::{
    HostContext, UiRequest,
    loader::{self, LoadedExtension, Source},
    registry::{self, IndexEntry},
    runtime::{self, WasmExtension},
    wire::{self, Answer, Ask, Call, Notice, Package, Reply},
};
use futures::{StreamExt as _, channel::oneshot, executor::block_on};

use crate::Connection;

type Pending = Box<dyn FnOnce(Answer) + Send>;

pub struct Extensions {
    context: HostContext,
    running: Mutex<HashMap<String, Arc<WasmExtension>>>,
    pending: Mutex<HashMap<u64, Pending>>,
    next_ask: AtomicU64,
    /// お願いを送る相手（拡張機能を読み込ませた接続）。
    owner: Mutex<Option<Connection>>,
}

impl Extensions {
    pub fn new() -> Arc<Extensions> {
        let (context, mut requests) = HostContext::new();
        let this = Arc::new(Extensions {
            context,
            running: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            next_ask: AtomicU64::new(1),
            owner: Mutex::new(None),
        });
        let weak = Arc::downgrade(&this);
        std::thread::Builder::new()
            .name("extension-asks".into())
            .spawn(move || {
                while let Some(req) = block_on(requests.next()) {
                    let Some(this) = weak.upgrade() else { break };
                    this.ask(req);
                }
            })
            .ok();
        this
    }

    /// 拡張機能からのお願いを、画面へ送る。答えの要るものは答えを待つ。
    fn ask(&self, req: UiRequest) {
        let id = self.next_ask.fetch_add(1, Ordering::Relaxed);
        let wait = |p: Pending| {
            self.pending.lock().unwrap().insert(id, p);
        };
        fn on<T: Send + 'static>(
            reply: oneshot::Sender<T>,
            pick: impl FnOnce(Answer) -> Option<T> + Send + 'static,
        ) -> Pending {
            Box::new(move |a| {
                if let Some(v) = pick(a) {
                    let _ = reply.send(v);
                }
            })
        }
        let request = match req {
            UiRequest::Notify {
                extension,
                level,
                message,
            } => Ask::Notify {
                extension,
                level,
                message,
            },
            UiRequest::ActiveDocument { reply } => {
                wait(on(reply, |a| match a {
                    Answer::ActiveDocument(d) => Some(d),
                    _ => None,
                }));
                Ask::ActiveDocument
            }
            UiRequest::ReplaceActiveText { text, reply } => {
                wait(on(reply, |a| match a {
                    Answer::ReplaceActiveText(r) => Some(r),
                    _ => None,
                }));
                Ask::ReplaceActiveText { text }
            }
            UiRequest::OpenFile { path, line } => Ask::OpenFile {
                path: remote::wire(&path),
                line,
            },
            UiRequest::EditorView { editor, reply } => {
                wait(on(reply, |a| match a {
                    Answer::EditorView(v) => Some(v),
                    _ => None,
                }));
                Ask::EditorView { editor }
            }
            UiRequest::EditorText { editor, reply } => {
                wait(on(reply, |a| match a {
                    Answer::EditorText(t) => Some(t),
                    _ => None,
                }));
                Ask::EditorText { editor }
            }
            UiRequest::EditorLines {
                editor,
                first,
                last,
                reply,
            } => {
                wait(on(reply, |a| match a {
                    Answer::EditorLines(l) => Some(l),
                    _ => None,
                }));
                Ask::EditorLines { editor, first, last }
            }
            UiRequest::ScrollEditor { editor, line } => Ask::ScrollEditor { editor, line },
            UiRequest::DecorateFiles { extension, marks } => Ask::DecorateFiles {
                extension,
                marks: marks.into_iter().map(|(p, s)| (remote::wire(&p), s)).collect(),
            },
            UiRequest::ShowDiff {
                extension,
                path,
                rel,
                base,
                base_label,
            } => Ask::ShowDiff {
                extension,
                path: remote::wire(&path),
                rel,
                base,
                base_label,
            },
            UiRequest::Invalidate { extension } => Ask::Invalidate { extension },
            UiRequest::OpenTab {
                extension,
                view,
                instance,
                title,
            } => Ask::OpenTab {
                extension,
                view,
                instance,
                title,
            },
            UiRequest::SetTab {
                extension,
                view,
                instance,
                title,
                dirty,
            } => Ask::SetTab {
                extension,
                view,
                instance,
                title,
                dirty,
            },
            UiRequest::SetStatus { extension, items } => Ask::SetStatus { extension, items },
            UiRequest::CopyText { text } => Ask::CopyText { text },
            UiRequest::PickFolder {
                extension,
                title,
                reply,
            } => {
                wait(on(reply, |a| match a {
                    Answer::Picked(p) => Some(p),
                    _ => None,
                }));
                Ask::PickFolder { extension, title }
            }
            UiRequest::QuickPick {
                extension,
                placeholder,
                items,
                input,
                reply,
            } => {
                wait(on(reply, |a| match a {
                    Answer::Picked(p) => Some(p),
                    _ => None,
                }));
                Ask::QuickPick {
                    extension,
                    placeholder,
                    items,
                    input,
                }
            }
            UiRequest::OpenFolder { path } => Ask::OpenFolder {
                path: path.to_string_lossy().into_owned(),
            },
            UiRequest::RunInTerminal {
                extension,
                title,
                command,
                args,
                cwd,
            } => Ask::RunInTerminal {
                extension,
                title,
                command,
                args,
                cwd: cwd.to_string_lossy().into_owned(),
            },
            UiRequest::TaskOutput {
                extension,
                id,
                title,
                text,
                start,
            } => Ask::TaskOutput {
                extension,
                id,
                title,
                text,
                start,
            },
            UiRequest::TaskDone { extension, id, code } => Ask::TaskDone { extension, id, code },
            UiRequest::SetDiagnostics { extension, path, items } => Ask::SetDiagnostics {
                extension,
                path: path.to_string_lossy().into_owned(),
                items,
            },
            UiRequest::SetAnnotations {
                extension,
                path,
                items,
                cursor_only,
            } => Ask::SetAnnotations {
                extension,
                path: path.to_string_lossy().into_owned(),
                items,
                cursor_only,
            },
            UiRequest::InsertText { text, reply } => {
                wait(on(reply, |a| match a {
                    Answer::ReplaceActiveText(r) => Some(r),
                    _ => None,
                }));
                Ask::InsertText { text }
            }
            UiRequest::SetRunConfigs {
                extension,
                items,
                selected,
            } => Ask::SetRunConfigs {
                extension,
                items,
                selected,
            },
        };
        let owner = self.owner.lock().unwrap().clone();
        match owner {
            Some(c) => c.extension_notice(&Notice::Ask { ask: id, request }),
            // 送る相手がいなければ、待っているものを落とす（拡張機能には「応えなかった」と返る）。
            None => {
                self.pending.lock().unwrap().remove(&id);
            }
        }
    }

    /// 画面からの頼みごと。届いた順に行うものはその場で、時間のかかるものは別のスレッドで。
    pub fn handle(self: &Arc<Self>, conn: &Connection, id: u64, call: Call) {
        let reply = {
            let conn = conn.clone();
            move |r: Result<Reply, String>| conn.extension_reply(id, r)
        };
        // 共同開発で入った人: 拡張機能は持ち主のものを見せるだけ（起動し直したり、ルートや設定を変えたりしない）。
        // 拡張機能を動かしているのは、最初に Start した画面（持ち主のアプリなど）。それがまだつながっていれば、
        // ほかの画面（入った人や、パスワードで入ったブラウザ）は、拡張機能を見せてもらうだけにする
        // （起動し直したり、お願いの送り先を取ったり、ルートや設定を変えたりしない）。
        let driver = self.owner.lock().unwrap().clone();
        let follower = !conn.peer().owner || driver.is_some_and(|d| !d.is_closed() && !d.same(conn));
        if follower {
            match call {
                Call::SetRoot(_) | Call::SetSettings(_) => return reply(Ok(Reply::Bool(false))),
                Call::Start { .. } => {
                    std::thread::Builder::new()
                        .name("extension-call".into())
                        .spawn(move || {
                            let (loaded, failed) = loader::discover(loader::user_extensions_dir().as_deref());
                            reply(Ok(Reply::Packages {
                                packages: loaded.iter().map(package).collect(),
                                failed: failed.into_iter().map(|f| (f.location, f.errors)).collect(),
                            }))
                        })
                        .ok();
                    return;
                }
                _ => {}
            }
        }
        match call {
            Call::Answer { ask, answer } => {
                if let Some(p) = self.pending.lock().unwrap().remove(&ask) {
                    p(answer);
                }
                reply(Ok(Reply::Done));
            }
            Call::Broadcast(event) => {
                for ext in self.running.lock().unwrap().values() {
                    ext.workspace_event(event.clone());
                }
                reply(Ok(Reply::Done));
            }
            Call::SetRoot(root) => {
                self.context.set_workspace_root(root.map(PathBuf::from));
                reply(Ok(Reply::Done));
            }
            Call::SetSettings(json) => {
                let r = serde_json::from_str(&json)
                    .map(|s| Reply::Bool(self.context.set_extension_settings(s)))
                    .map_err(|e| e.to_string());
                reply(r);
            }
            // 拡張機能のスレッドに頼むところまでは、その場で（届いた順に並ぶ）。返事は別のスレッドで待つ。
            Call::RunCommand { extension, command } => {
                let Some(ext) = self.get(&extension) else {
                    return reply(Err(not_running(&extension)));
                };
                let rx = ext.run_command(&command);
                wait(rx, move |r| reply(r.map(|()| Reply::Done)));
            }
            Call::Render { extension, view } => {
                let Some(ext) = self.get(&extension) else {
                    return reply(Err(not_running(&extension)));
                };
                let rx = ext.render(&view);
                wait(rx, move |r| reply(r.map(|r| Reply::Rendered(Box::new(r)))));
            }
            Call::UiEvent {
                extension,
                view,
                key,
                event,
            } => {
                let Some(ext) = self.get(&extension) else {
                    return reply(Err(not_running(&extension)));
                };
                let rx = ext.ui_event(&view, &key, event);
                wait(rx, move |r| reply(r.map(|()| Reply::Done)));
            }
            Call::Query {
                extension,
                view,
                key,
                json,
            } => {
                let Some(ext) = self.get(&extension) else {
                    return reply(Err(not_running(&extension)));
                };
                let rx = ext.query(&view, &key, json);
                wait(rx, move |r| reply(r.map(Reply::Query)));
            }
            slow => {
                let this = self.clone();
                let conn = conn.clone();
                std::thread::Builder::new()
                    .name("extension-call".into())
                    .spawn(move || reply(this.slow(&conn, slow)))
                    .ok();
            }
        }
    }

    fn get(&self, id: &str) -> Option<Arc<WasmExtension>> {
        self.running.lock().unwrap().get(id).cloned()
    }

    fn slow(self: &Arc<Self>, conn: &Connection, call: Call) -> Result<Reply, String> {
        match call {
            Call::Start { disabled } => {
                *self.owner.lock().unwrap() = Some(conn.clone());
                let (loaded, failed) = loader::discover(loader::user_extensions_dir().as_deref());
                let mut packages = Vec::new();
                for e in &loaded {
                    packages.push(package(e));
                }
                for e in loaded.into_iter().filter(|e| !disabled.contains(&e.manifest.id)) {
                    self.start_wasm(&e);
                }
                Ok(Reply::Packages {
                    packages,
                    failed: failed.into_iter().map(|f| (f.location, f.errors)).collect(),
                })
            }
            Call::AddInstalled { dir } => {
                let e = loader::load(Source::Dir(PathBuf::from(&dir))).map_err(|e| e.join(" / "))?;
                self.running.lock().unwrap().remove(&e.manifest.id);
                let p = package(&e);
                self.start_wasm(&e);
                Ok(Reply::Package(p))
            }
            Call::FetchIndex { url } => {
                let index = registry::fetch_index(&url)?;
                Ok(Reply::Json(serde_json::to_string(&index).map_err(|e| e.to_string())?))
            }
            Call::Install { entry, index_url } => {
                let entry: IndexEntry = serde_json::from_str(&entry).map_err(|e| e.to_string())?;
                let dest = loader::user_extensions_dir().ok_or("拡張機能を置く場所が分からない")?;
                let dir = registry::install(&entry, &index_url, &dest)?;
                Ok(Reply::Path(remote::wire(&dir)))
            }
            Call::Uninstall { id } => {
                let dest = loader::user_extensions_dir().ok_or("拡張機能を置く場所が分からない")?;
                self.running.lock().unwrap().remove(&id);
                registry::uninstall(&id, &dest)?;
                Ok(Reply::Done)
            }
            other => Err(format!("ここでは扱わない: {other:?}")),
        }
    }

    /// WASM を起動する。結果は持ち主に [`Notice::Started`] で知らせる。
    fn start_wasm(self: &Arc<Self>, e: &LoadedExtension) {
        let Some(wasm) = e.wasm.clone() else { return };
        let id = e.manifest.id.clone();
        let (ext, ready) = runtime::spawn(e.manifest.clone(), wasm, self.context.clone());
        let this = self.clone();
        std::thread::Builder::new()
            .name(format!("extension-start {id}"))
            .spawn(move || {
                let result = block_on(ready).unwrap_or_else(|_| Err("起動中に止まった".into()));
                let result = match result {
                    Ok(took) => {
                        this.running.lock().unwrap().insert(id.clone(), Arc::new(ext));
                        Ok(took.as_millis() as u64)
                    }
                    Err(e) => Err(e),
                };
                let owner = this.owner.lock().unwrap().clone();
                if let Some(c) = owner {
                    c.extension_notice(&Notice::Started { id, result });
                }
            })
            .ok();
    }
}

/// 画面へ送るファイル（WASM を除く）。
fn package(e: &LoadedExtension) -> Package {
    let source = match (&e.builtin_dir, &e.dir) {
        (Some(d), _) => Source::Builtin(d.clone()),
        (None, Some(dir)) => Source::Dir(dir.clone()),
        (None, None) => Source::Files {
            files: HashMap::new(),
            builtin: e.builtin,
            dir: None,
        },
    };
    Package {
        builtin: e.builtin,
        dir: e.dir.as_deref().map(remote::wire),
        files: loader::package_files(e, &source),
    }
}

fn not_running(id: &str) -> String {
    format!("Extension `{id}` は動いていない")
}

/// 拡張機能のスレッドからの返事を、別のスレッドで待つ。
fn wait<T: Send + 'static>(
    rx: oneshot::Receiver<Result<T, String>>,
    then: impl FnOnce(Result<T, String>) + Send + 'static,
) {
    std::thread::Builder::new()
        .name("extension-reply".into())
        .spawn(move || then(block_on(rx).unwrap_or_else(|_| Err("Extension が止まった".into()))))
        .ok();
}

/// 拡張機能の知らせを、ふつうの知らせ（[`remote::Event::Extension`]）として送る。
pub(crate) fn notice_event(n: &Notice) -> remote::Event {
    remote::Event::Extension(wire::encode(n))
}
