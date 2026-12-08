//! ホスト: ファイル・プロセス・拡張機能などを実際に扱う側。
//!
//! 画面とは `remote` の取り決め（[`remote::proto`]）で話す。画面 1 つにつき [`Connection`] が 1 つ。
//! デスクトップ版は同じプロセスの中で [`local`] を使ってつなぎ、サーバー版はネットワーク越しにつなぐ。
//! どちらも同じ符号化を通るので、動きは変わらない。

mod docs;
pub mod extensions;
pub mod fs;
pub mod lsp;
mod lsp_transport;
pub mod process;
pub mod search;
pub mod terminal;
mod watcher;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use remote::{
    ErrorKind, Event, RemoteError, Request, Response,
    proto::{self, Frame},
};

pub use watcher::DirWatcher;

/// すべての接続で共有するもの（共同開発では、ここにみんなが同じものを見る）。
#[derive(Clone, Default)]
pub struct Host {
    state: Arc<HostState>,
}

#[derive(Default)]
struct HostState {
    /// 拡張機能（すべての接続で共有。最初に頼まれたときに作る）。
    extensions: OnceLock<Arc<extensions::Extensions>>,
    /// ターミナルや言語サーバーの番号（接続をまたいで重ならないように）。
    next_id: std::sync::atomic::AtomicU64,
    /// つながっている人（共同開発）。
    peers: Mutex<Vec<(remote::Peer, std::sync::Weak<ConnInner>)>>,
    /// 持ち主の名前と UUID。
    owner: Mutex<Option<(String, String)>>,
    /// 持ち主が開いているフォルダ。入った人が触れてよいのは、この中だけ。
    shared_root: Mutex<Option<PathBuf>>,
    /// 同時編集の文書。
    docs: docs::Docs,
}

impl Host {
    pub fn new() -> Host {
        Host::default()
    }

    /// 持ち主の画面をつなぐ（すべてできる）。`send` は画面へフレームを届ける。
    pub fn connect(&self, send: remote::Sender) -> Connection {
        self.connect_as(send, None)
    }

    /// 画面をつなぐ。`peer` があれば共同開発で入った人で、その `role` だけが許される。
    pub fn connect_as(&self, send: remote::Sender, peer: Option<remote::Peer>) -> Connection {
        // 入った人の番号は、いまいない人の中でいちばん小さいもの（色が重ならないように。持ち主は 0）。
        let id = {
            let peers = self.state.peers.lock().unwrap();
            (1..)
                .find(|n| !peers.iter().any(|(p, c)| p.id == *n && c.strong_count() > 0))
                .expect("some number is free")
        };
        let me = peer.map(|p| remote::Peer { id, ..p });
        let conn = Connection(Arc::new(ConnInner {
            host: self.clone(),
            me: Mutex::new(me),
            send,
            terminals: Mutex::new(HashMap::new()),
            servers: Mutex::new(HashMap::new()),
            tasks: Mutex::new(HashMap::new()),
            cancels: Mutex::new(HashMap::new()),
            watcher: Mutex::new(None),
            closed: AtomicBool::new(false),
        }));
        self.add_peer(&conn);
        conn
    }

    /// 持ち主の名前と UUID（つながっている人の一覧に出す）。
    pub fn set_owner(&self, name: String, uuid: String) {
        *self.state.owner.lock().unwrap() = Some((name, uuid));
        self.broadcast_peers();
    }

    /// 入った人に見せるフォルダ（持ち主が開いているフォルダ）。入った人はこの中だけに触れる。
    pub fn share(&self, root: Option<PathBuf>) {
        *self.state.shared_root.lock().unwrap() = root.map(|r| std::fs::canonicalize(&r).unwrap_or(r));
    }

    pub(crate) fn owner_name(&self) -> Option<String> {
        self.state.owner.lock().unwrap().as_ref().map(|(n, _)| n.clone())
    }

    /// つながっている人（持ち主を含む）。持ち主のアプリやパスワードで入ったブラウザは、まとめて 1 人にする。
    pub fn peers(&self) -> Vec<remote::Peer> {
        let owner = self.state.owner.lock().unwrap().clone();
        let mut owner_seen = false;
        self.state
            .peers
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, c)| {
                if c.strong_count() == 0 {
                    return false;
                }
                if p.owner {
                    return !std::mem::replace(&mut owner_seen, true);
                }
                true
            })
            .map(|(p, _)| match (&owner, p.owner) {
                (Some((name, uuid)), true) => remote::Peer {
                    name: name.clone(),
                    uuid: uuid.clone(),
                    ..p.clone()
                },
                _ => p.clone(),
            })
            .collect()
    }

    /// つながりを切る（持ち主が外したとき）。
    pub fn kick(&self, id: u64) {
        let conn = self
            .state
            .peers
            .lock()
            .unwrap()
            .iter()
            .find(|(p, _)| p.id == id && !p.owner)
            .and_then(|(_, c)| c.upgrade());
        if let Some(c) = conn {
            Connection(c).close();
        }
    }

    fn add_peer(&self, conn: &Connection) {
        let peer = conn.peer();
        self.state.peers.lock().unwrap().push((peer, Arc::downgrade(&conn.0)));
        self.broadcast_peers();
    }

    /// つながりが切れた: 一覧から消す（入った人も、持ち主と同じ扱いの画面も。番号ではなく、つながりで見分ける）。
    fn remove_peer(&self, conn: &Arc<ConnInner>) {
        let me = Arc::downgrade(conn);
        self.state
            .peers
            .lock()
            .unwrap()
            .retain(|(_, c)| !c.ptr_eq(&me) && c.strong_count() > 0);
        self.broadcast_peers();
    }

    /// つながっている全員に、いまの一覧を知らせる。
    fn broadcast_peers(&self) {
        self.broadcast(Event::Peers(self.peers()));
    }

    /// つながっている全員に知らせる。
    pub(crate) fn broadcast(&self, event: Event) {
        let conns: Vec<_> = self
            .state
            .peers
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(_, c)| c.upgrade())
            .collect();
        for c in conns {
            Connection(c).event(event.clone());
        }
    }

    /// 誰がどのファイルにいるか（同時編集）。
    pub fn presence(&self) -> Vec<remote::Presence> {
        self.state.docs.presence()
    }
}

/// 画面 1 つとのつながり。
#[derive(Clone)]
pub struct Connection(Arc<ConnInner>);

struct ConnInner {
    host: Host,
    /// 共同開発で入った人（持ち主なら None）。
    me: Mutex<Option<remote::Peer>>,
    send: remote::Sender,
    terminals: Mutex<HashMap<u64, terminal::HostTerminal>>,
    servers: Mutex<HashMap<u64, lsp::HostServer>>,
    /// 動いているタスク（つながりが切れたら止める）。
    tasks: Mutex<HashMap<u64, process::HostTask>>,
    /// 打ち切れる頼みごと（検索など）。
    cancels: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    watcher: Mutex<Option<DirWatcher>>,
    closed: AtomicBool,
}

impl Connection {
    /// 画面から届いたフレーム。重い仕事は別のスレッドで行い、すぐ戻る。
    pub fn receive(&self, bytes: &[u8]) {
        match proto::decode(bytes) {
            Ok(Frame::Request { id, request }) => self.handle(id, request),
            Ok(Frame::Cancel { id }) => {
                if let Some(flag) = self.0.cancels.lock().unwrap().remove(&id) {
                    flag.store(true, Ordering::Relaxed);
                }
            }
            Ok(other) => log::warn!("画面から届くはずのないフレーム: {other:?}"),
            Err(e) => log::warn!("画面からのフレームを読めない: {e}"),
        }
    }

    /// もう切れたか。
    pub fn is_closed(&self) -> bool {
        self.0.closed.load(Ordering::SeqCst)
    }

    /// 同じつながりか。
    pub fn same(&self, other: &Connection) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// このつながりの人（持ち主ならすべてできる）。
    pub fn peer(&self) -> remote::Peer {
        self.0.me.lock().unwrap().clone().unwrap_or(remote::Peer {
            id: 0,
            name: String::new(),
            uuid: String::new(),
            role: remote::Role::All,
            owner: true,
        })
    }

    /// 画面が去った。見張りなどを止める。
    pub fn close(&self) {
        if self.0.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        self.0.host.remove_peer(&self.0);
        self.0.host.state.docs.close_all(self);
        self.0.watcher.lock().unwrap().take();
        self.0.terminals.lock().unwrap().clear();
        self.0.servers.lock().unwrap().clear();
        for (_, flag) in self.0.cancels.lock().unwrap().drain() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    fn send(&self, frame: &Frame) {
        if !self.0.closed.load(Ordering::SeqCst) {
            (self.0.send)(proto::encode(frame));
        }
    }

    fn reply(&self, id: u64, result: Result<Response, RemoteError>) {
        self.send(&Frame::Response { id, result });
    }

    /// 言語サーバー・デバッグアダプター・AI のエージェントを起動して、番号で覚える。
    fn start_server(
        &self,
        id: u64,
        command: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
        cwd: String,
        framing: lsp::Framing,
    ) {
        let n = self.0.host.state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let this = self.clone();
        match lsp::HostServer::start(n, &command, &args, &env, &cwd, framing, move |e| this.event(e)) {
            Ok(server) => {
                self.0.servers.lock().unwrap().insert(n, server);
                self.reply(id, Ok(Response::Server(n)))
            }
            Err(e) => {
                // 見つからない（PATH に無い）ときだけ NotFound。画面はこれで入れ方を案内する。
                let kind = if e.kind() == std::io::ErrorKind::NotFound {
                    remote::ErrorKind::NotFound
                } else {
                    remote::ErrorKind::Other
                };
                self.reply(
                    id,
                    Err(RemoteError::new(kind, format!("`{command}` を起動できない: {e}"))),
                )
            }
        }
    }

    fn event(&self, event: Event) {
        self.send(&Frame::Event(event));
    }

    pub(crate) fn extension_notice(&self, n: &extension_host::wire::Notice) {
        self.event(extensions::notice_event(n));
    }

    pub(crate) fn extension_reply(&self, id: u64, r: Result<extension_host::wire::Reply, String>) {
        self.reply(id, Ok(Response::Bytes(extension_host::wire::encode(&r))));
    }

    fn handle(&self, id: u64, request: Request) {
        // 共同開発で入った人には、許されたことだけをさせる。
        let peer = self.0.me.lock().unwrap().clone();
        if let Some(p) = &peer {
            if !allowed(p.role, &request) {
                return self.reply(
                    id,
                    Err(RemoteError::new(
                        ErrorKind::NotAllowed,
                        "この操作は許されていません（共同開発の権限）",
                    )),
                );
            }
            let root = self.0.host.state.shared_root.lock().unwrap().clone();
            if !paths_of(&request)
                .iter()
                .all(|path| root.as_deref().is_some_and(|r| inside(r, path)))
            {
                return self.reply(
                    id,
                    Err(RemoteError::new(
                        ErrorKind::NotAllowed,
                        "共有されているフォルダの外です（共同開発）",
                    )),
                );
            }
            // 入った人には、持ち主の設定・セッションを見せない。開くのは、持ち主が開いているフォルダ。
            if matches!(request, Request::Bootstrap) {
                let mut info = fs::host_info();
                info.user_settings_text = None;
                info.recent = None;
                info.session = Some(serde_json::json!({ "root": root.map(fs::simplify) }).to_string());
                info.me = Some(p.clone());
                info.presence = self.0.host.presence();
                return self.reply(id, Ok(Response::Bootstrap(info)));
            }
        } else if matches!(request, Request::Bootstrap) {
            let mut info = fs::host_info();
            info.presence = self.0.host.presence();
            return self.reply(id, Ok(Response::Bootstrap(info)));
        } else if let Request::Extension(bytes) = &request
            && let Ok(extension_host::wire::Call::SetRoot(root)) = extension_host::wire::decode(bytes)
        {
            // 持ち主がフォルダを開いた（入った人に見せる場所）。
            self.0.host.share(root.map(PathBuf::from));
        }
        // すぐ終わるものはその場で。
        match request {
            Request::Watch { dir } => {
                self.watch(Path::new(&dir));
                return self.reply(id, Ok(Response::Done));
            }
            Request::Unwatch { dir } => {
                if let Some(w) = self.0.watcher.lock().unwrap().as_mut() {
                    w.unwatch(Path::new(&dir));
                }
                return self.reply(id, Ok(Response::Done));
            }
            // 同時編集: 届いた順に、その場で。
            Request::DocOpen { path, text } => {
                let r = self.0.host.state.docs.open(self, &path, text).map(Response::Doc);
                return self.reply(id, r);
            }
            Request::DocUpdate { path, update } => {
                self.0.host.state.docs.update(self, &path, &update);
                return self.reply(id, Ok(Response::Done));
            }
            Request::DocCursor { path, ranges } => {
                self.0.host.state.docs.cursor(self, &path, ranges);
                return self.reply(id, Ok(Response::Done));
            }
            Request::DocSaved { path, hash } => {
                self.0.host.state.docs.saved(self, &path, hash);
                return self.reply(id, Ok(Response::Done));
            }
            Request::DocClose { path } => {
                self.0.host.state.docs.close(self, &path);
                return self.reply(id, Ok(Response::Done));
            }
            // ターミナルへの入力などは、届いた順に、その場で渡す。
            Request::TerminalInput { id: t, bytes } => {
                if let Some(term) = self.0.terminals.lock().unwrap().get(&t) {
                    term.input(bytes);
                }
                return self.reply(id, Ok(Response::Done));
            }
            Request::TerminalResize { id: t, size } => {
                if let Some(term) = self.0.terminals.lock().unwrap().get(&t) {
                    term.resize(size);
                }
                return self.reply(id, Ok(Response::Done));
            }
            Request::TerminalScroll { id: t, lines } => {
                if let Some(term) = self.0.terminals.lock().unwrap().get(&t) {
                    term.scroll(lines);
                }
                return self.reply(id, Ok(Response::Done));
            }
            Request::TerminalClose { id: t } => {
                self.0.terminals.lock().unwrap().remove(&t);
                return self.reply(id, Ok(Response::Done));
            }
            Request::LspSend { id: server, body } => {
                if let Some(s) = self.0.servers.lock().unwrap().get(&server) {
                    s.send(body);
                }
                return self.reply(id, Ok(Response::Done));
            }
            Request::LspStop { id: server } => {
                self.0.servers.lock().unwrap().remove(&server);
                return self.reply(id, Ok(Response::Done));
            }
            Request::TaskStop { id: t } => {
                if let Some(task) = self.0.tasks.lock().unwrap().remove(&t) {
                    task.kill();
                }
                return self.reply(id, Ok(Response::Done));
            }
            Request::TaskStart(spec) => {
                let t = self.0.host.state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
                let this = self.clone();
                let program = spec.program.clone();
                return match process::HostTask::start(t, spec, move |e| {
                    if let Event::TaskExited { id, .. } = &e {
                        this.0.tasks.lock().unwrap().remove(id);
                    }
                    this.event(e)
                }) {
                    Ok(task) => {
                        self.0.tasks.lock().unwrap().insert(t, task);
                        self.reply(id, Ok(Response::Server(t)))
                    }
                    Err(e) => {
                        let kind = if e.kind() == std::io::ErrorKind::NotFound {
                            remote::ErrorKind::NotFound
                        } else {
                            remote::ErrorKind::Other
                        };
                        self.reply(
                            id,
                            Err(RemoteError::new(kind, format!("`{program}` を起動できない: {e}"))),
                        )
                    }
                };
            }
            Request::LspStart { command, args, cwd } => {
                return self.start_server(id, command, args, Vec::new(), cwd, lsp::Framing::ContentLength);
            }
            Request::AgentStart {
                command,
                args,
                env,
                cwd,
            } => {
                return self.start_server(id, command, args, env, cwd, lsp::Framing::Lines);
            }
            Request::Extension(bytes) => {
                let call = match extension_host::wire::decode(&bytes) {
                    Ok(c) => c,
                    Err(e) => return self.reply(id, Err(RemoteError::new(ErrorKind::Protocol, e))),
                };
                let ext = self
                    .0
                    .host
                    .state
                    .extensions
                    .get_or_init(extensions::Extensions::new)
                    .clone();
                ext.handle(self, id, call);
                return;
            }
            Request::TerminalOpen(spec) => {
                let t = self.0.host.state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
                let this = self.clone();
                let result = terminal::HostTerminal::open(t, spec, move |e| this.event(e));
                return match result {
                    Ok(term) => {
                        self.0.terminals.lock().unwrap().insert(t, term);
                        self.reply(id, Ok(Response::Terminal(t)))
                    }
                    Err(e) => self.reply(id, Err(RemoteError::other(e.to_string()))),
                };
            }
            _ => {}
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.0.cancels.lock().unwrap().insert(id, cancel.clone());
        let this = self.clone();
        let spawned = std::thread::Builder::new().name("host-request".into()).spawn(move || {
            let result = run(request, &cancel);
            this.0.cancels.lock().unwrap().remove(&id);
            if !cancel.load(Ordering::Relaxed) {
                this.reply(id, result);
            }
        });
        if let Err(e) = spawned {
            self.reply(id, Err(RemoteError::other(e.to_string())));
        }
    }

    fn watch(&self, dir: &Path) {
        // まだないフォルダ（.nucleus など）は見張れない。できたら、親の変更で読み直される。
        if !dir.is_dir() {
            return;
        }
        let mut slot = self.0.watcher.lock().unwrap();
        if slot.is_none() {
            match DirWatcher::new() {
                Ok((w, rx)) => {
                    *slot = Some(w);
                    let this = self.clone();
                    std::thread::Builder::new()
                        .name("host-watch".into())
                        .spawn(move || {
                            for dir in futures::executor::block_on_stream(rx) {
                                this.event(Event::DirChanged(remote::wire(&dir)));
                            }
                        })
                        .ok();
                }
                Err(e) => {
                    log::warn!("ファイルの見張りを始められない: {e}");
                    return;
                }
            }
        }
        if let Some(w) = slot.as_mut() {
            w.watch(dir);
        }
    }
}

/// 共同開発の権限で、その頼みごとが許されるか。
/// 頼みごとが触れる場所（入った人には、共有しているフォルダの中だけを許す）。
fn paths_of(request: &Request) -> Vec<&str> {
    match request {
        Request::ReadFile { path, .. }
        | Request::WriteFile { path, .. }
        | Request::ReadDir { path }
        | Request::CreateFile { path }
        | Request::CreateDir { path }
        | Request::Trash { path }
        | Request::Exists { path }
        | Request::Resolve { path }
        | Request::DocOpen { path, .. }
        | Request::DocUpdate { path, .. }
        | Request::DocClose { path }
        | Request::DocCursor { path, .. }
        | Request::DocSaved { path, .. } => vec![path],
        Request::Rename { from, to } => vec![from, to],
        Request::Watch { dir } | Request::Unwatch { dir } => vec![dir],
        Request::ListFiles { root } | Request::Search { root, .. } => vec![root],
        Request::LspStart { cwd, .. } | Request::AgentStart { cwd, .. } => vec![cwd],
        Request::RunProcess(spec) | Request::TaskStart(spec) => spec.cwd.as_deref().into_iter().collect(),
        Request::TerminalOpen(spec) => spec.cwd.as_deref().into_iter().collect(),
        _ => Vec::new(),
    }
}

/// `path` が `root`（正規の形）の中か。`..` は使わせず、シンボリックリンクは辿った先で確かめる。
fn inside(root: &Path, path: &str) -> bool {
    let p = Path::new(path);
    if !p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return false;
    }
    // まだないファイル（作るとき）は、あるところまで遡って確かめる。
    let mut existing = p;
    let mut rest = Vec::new();
    let real = loop {
        match std::fs::canonicalize(existing) {
            Ok(r) => break r,
            Err(_) => match (existing.parent(), existing.file_name()) {
                (Some(parent), Some(name)) => {
                    rest.push(name.to_owned());
                    existing = parent;
                }
                _ => return false,
            },
        }
    };
    let full = rest.iter().rev().fold(real, |acc, n| acc.join(n));
    full.starts_with(root)
}

fn allowed(role: remote::Role, request: &Request) -> bool {
    use remote::Role::*;
    let needed = match request {
        Request::ReadFile { .. }
        | Request::ReadDir { .. }
        | Request::Exists { .. }
        | Request::Watch { .. }
        | Request::Unwatch { .. }
        | Request::ListFiles { .. }
        | Request::Search { .. }
        | Request::Bootstrap
        | Request::Resolve { .. }
        | Request::Join { .. }
        | Request::DocOpen { .. }
        | Request::DocClose { .. }
        | Request::DocCursor { .. } => View,
        Request::WriteFile { .. }
        | Request::CreateFile { .. }
        | Request::CreateDir { .. }
        | Request::Rename { .. }
        | Request::Trash { .. }
        | Request::LspStart { .. }
        | Request::LspSend { .. }
        | Request::LspStop { .. }
        | Request::DocUpdate { .. }
        | Request::DocSaved { .. } => Edit,
        // 拡張機能: 描く・設定やルートを伝える・お願いに答えるのは見るだけで足りる。ほかは全部。
        Request::Extension(bytes) => match extension_host::wire::decode::<extension_host::wire::Call>(bytes) {
            Ok(
                extension_host::wire::Call::Render { .. }
                | extension_host::wire::Call::Start { .. }
                | extension_host::wire::Call::SetRoot(_)
                | extension_host::wire::Call::SetSettings(_)
                | extension_host::wire::Call::Answer { .. }
                | extension_host::wire::Call::FetchIndex { .. }
                | extension_host::wire::Call::Broadcast(_),
            ) => View,
            _ => All,
        },
        // AI はコマンドを動かせるので、ターミナルと同じ。
        Request::RunProcess(_)
        | Request::TaskStart(_)
        | Request::TaskStop { .. }
        | Request::AgentStart { .. }
        | Request::TerminalOpen(_)
        | Request::TerminalInput { .. }
        | Request::TerminalResize { .. }
        | Request::TerminalScroll { .. }
        | Request::TerminalClose { .. } => All,
    };
    let rank = |r: remote::Role| match r {
        View => 0,
        Edit => 1,
        All => 2,
    };
    rank(role) >= rank(needed)
}

/// 時間のかかる頼みごとを実行する（別のスレッドで呼ぶ）。
fn run(request: Request, cancel: &AtomicBool) -> Result<Response, RemoteError> {
    let p = PathBuf::from;
    Ok(match request {
        Request::ReadFile { path, max_size } => match fs::read_limited(&p(path), max_size) {
            Ok(bytes) => Response::Bytes(bytes),
            Err(Ok(size)) => {
                return Err(RemoteError::new(
                    ErrorKind::TooLarge(size),
                    format!("file is too large ({size} bytes)"),
                ));
            }
            Err(Err(e)) => return Err(e.into()),
        },
        Request::WriteFile { path, bytes } => {
            fs::write_atomic(&p(path), &bytes)?;
            Response::Done
        }
        Request::ReadDir { path } => Response::Entries(fs::read_dir(&p(path))?),
        Request::CreateFile { path } => {
            fs::create_file(&p(path))?;
            Response::Done
        }
        Request::CreateDir { path } => {
            std::fs::create_dir_all(p(path))?;
            Response::Done
        }
        Request::Rename { from, to } => {
            fs::rename(&p(from), &p(to))?;
            Response::Done
        }
        Request::Trash { path } => {
            fs::trash(&p(path))?;
            Response::Done
        }
        Request::Exists { path } => Response::Bool(p(path).exists()),
        Request::ListFiles { root } => Response::Paths(fs::list_files(&p(root))),
        Request::Search { root, options, limit } => match search::search(&p(root), &options, limit, cancel) {
            Ok(r) => Response::Search(r),
            Err(e) if cancel.load(Ordering::Relaxed) => return Err(RemoteError::new(ErrorKind::Cancelled, e)),
            Err(e) => return Err(RemoteError::other(e)),
        },
        Request::RunProcess(spec) => Response::Output(process::run(spec)?),
        Request::Bootstrap => Response::Bootstrap(fs::host_info()),
        Request::Resolve { path } => {
            let p = std::fs::canonicalize(&path)?;
            let p = fs::simplify(p);
            Response::Resolved {
                is_dir: p.is_dir(),
                path: remote::wire(&p),
            }
        }
        Request::DocOpen { .. }
        | Request::DocUpdate { .. }
        | Request::DocClose { .. }
        | Request::DocCursor { .. }
        | Request::DocSaved { .. }
        | Request::Watch { .. }
        | Request::Unwatch { .. }
        | Request::TerminalOpen(_)
        | Request::TerminalInput { .. }
        | Request::TerminalResize { .. }
        | Request::TerminalScroll { .. }
        | Request::TerminalClose { .. }
        | Request::LspStart { .. }
        | Request::LspSend { .. }
        | Request::LspStop { .. }
        | Request::AgentStart { .. }
        | Request::TaskStart(_)
        | Request::TaskStop { .. }
        | Request::Extension(_)
        | Request::Join { .. } => Response::Done,
    })
}

/// 同じプロセスの中でホストと画面をつなぐ（デスクトップ版）。
pub fn local(host: &Host) -> remote::Client {
    local_as(host, None)
}

/// 同じプロセスの中で、共同開発で入った人としてつなぐ（試験用）。
pub fn local_as(host: &Host, peer: Option<remote::Peer>) -> remote::Client {
    let conn: Arc<OnceLock<Connection>> = Arc::new(OnceLock::new());
    let to_host = conn.clone();
    let client = remote::Client::new(Box::new(move |bytes| {
        if let Some(c) = to_host.get() {
            c.receive(&bytes);
        }
    }));
    let to_client = client.clone();
    let _ = conn.set(host.connect_as(Box::new(move |bytes| to_client.receive(&bytes)), peer));
    client
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;

    #[test]
    fn two_editors_share_one_document() {
        use futures::StreamExt as _;
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.txt");
        std::fs::write(&f, "hello\n").unwrap();
        let host = Host::new();
        host.share(Some(d.path().to_path_buf()));
        let owner = local(&host);
        let guest = local_as(
            &host,
            Some(remote::Peer {
                id: 0,
                name: "g".into(),
                uuid: "u".into(),
                role: remote::Role::Edit,
                owner: false,
            }),
        );
        let viewer = local_as(
            &host,
            Some(remote::Peer {
                id: 0,
                name: "v".into(),
                uuid: "v".into(),
                role: remote::Role::View,
                owner: false,
            }),
        );
        // 持ち主は、画面の中身（まだ保存していない）で開く。入った人は、それを受け取る。
        let a = coedit::SharedText::from_state(&block_on(owner.doc_open(&f, Some("hello world\n".into()))).unwrap())
            .unwrap();
        let mut guest_events =
            guest.subscribe_where(|e| matches!(e, Event::DocUpdate { .. } | Event::DocCursor { .. }));
        let b = coedit::SharedText::from_state(&block_on(guest.doc_open(&f, None)).unwrap()).unwrap();
        assert_eq!(b.text(), "hello world\n");
        // 持ち主の編集が、入った人に届く。
        owner.doc_update(&f, a.edit(0..5, "HELLO"));
        owner.doc_cursor(&f, vec![(5, 5)]);
        let Some(Event::DocUpdate { update, .. }) = block_on(guest_events.next()) else {
            panic!()
        };
        b.apply(&update).unwrap();
        assert_eq!(b.text(), "HELLO world\n");
        let Some(Event::DocCursor { peer, ranges, .. }) = block_on(guest_events.next()) else {
            panic!()
        };
        assert_eq!((peer, ranges), (0, vec![(5, 5)]));
        // 誰がどのファイルにいるか: 持ち主（0）が a.txt に。
        let here = host.presence();
        assert_eq!(here.len(), 1);
        assert_eq!((here[0].peer, here[0].path.ends_with("a.txt")), (0, true));
        // 閲覧のみの人は、開けるが変えられない。
        let c = coedit::SharedText::from_state(&block_on(viewer.doc_open(&f, None)).unwrap()).unwrap();
        let r = block_on(viewer.request(Request::DocUpdate {
            path: remote::wire(&f),
            update: c.edit(0..0, "x"),
        }));
        assert_eq!(r.unwrap_err().kind, ErrorKind::NotAllowed);
        assert_eq!(host.state.docs.text(&remote::wire(&f)).unwrap(), "HELLO world\n");
        // みんな閉じたら、文書はなくなる。
        for c in [&owner, &guest, &viewer] {
            block_on(c.request(Request::DocClose { path: remote::wire(&f) })).unwrap();
        }
        assert!(host.state.docs.text(&remote::wire(&f)).is_none());
        // 閉じたら、いなくなる。
        assert!(host.presence().is_empty());
    }

    #[test]
    fn local_client_reaches_the_file_system() {
        let d = tempfile::tempdir().unwrap();
        let client = local(&Host::new());
        let a = d.path().join("a.txt");
        block_on(client.create_file(&a)).unwrap();
        assert_eq!(
            block_on(client.create_file(&a)).unwrap_err().kind,
            ErrorKind::AlreadyExists
        );
        block_on(client.write_file(&a, b"hello".to_vec())).unwrap();
        assert_eq!(block_on(client.read_file(&a, 100)).unwrap(), b"hello");
        assert_eq!(
            block_on(client.read_file(&a, 2)).unwrap_err().kind,
            ErrorKind::TooLarge(5)
        );
        let entries = block_on(client.read_dir(d.path())).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            block_on(client.read_file(&d.path().join("missing"), 9))
                .unwrap_err()
                .kind,
            ErrorKind::NotFound
        );
    }

    #[test]
    fn guests_can_do_only_what_their_role_allows() {
        let d = tempfile::tempdir().unwrap();
        let host = Host::new();
        let guest = |role| {
            local_as(
                &host,
                Some(remote::Peer {
                    id: 0,
                    name: "guest".into(),
                    uuid: "u".into(),
                    role,
                    owner: false,
                }),
            )
        };
        let shared = d.path().join("shared");
        std::fs::create_dir(&shared).unwrap();
        let a = shared.join("a.txt");
        std::fs::write(&a, "x").unwrap();
        let secret = d.path().join("secret.txt");
        std::fs::write(&secret, "s").unwrap();
        let viewer = guest(remote::Role::View);
        // 共有しているフォルダがなければ、何も読めない。
        assert_eq!(
            block_on(viewer.read_file(&a, 100)).unwrap_err().kind,
            ErrorKind::NotAllowed
        );
        host.share(Some(shared.clone()));
        assert_eq!(block_on(viewer.read_file(&a, 100)).unwrap(), b"x");
        assert_eq!(
            block_on(viewer.write_file(&a, b"y".to_vec())).unwrap_err().kind,
            ErrorKind::NotAllowed
        );
        // 共有しているフォルダの外は、読めない（`..` でも、外を指すリンクでも）。
        for outside in [secret.clone(), shared.join("../secret.txt")] {
            assert_eq!(
                block_on(viewer.read_file(&outside, 100)).unwrap_err().kind,
                ErrorKind::NotAllowed,
                "{outside:?}"
            );
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&secret, shared.join("link")).unwrap();
            assert_eq!(
                block_on(viewer.read_file(&shared.join("link"), 100)).unwrap_err().kind,
                ErrorKind::NotAllowed
            );
        }
        let editor = guest(remote::Role::Edit);
        block_on(editor.write_file(&a, b"y".to_vec())).unwrap();
        // まだないファイルも、中なら作れる。外には作れない。
        block_on(editor.write_file(&shared.join("new/b.txt"), b"b".to_vec())).ok();
        assert_eq!(
            block_on(editor.write_file(&d.path().join("c.txt"), b"c".to_vec()))
                .unwrap_err()
                .kind,
            ErrorKind::NotAllowed
        );
        let run = remote::ProcessSpec {
            program: "true".into(),
            ..Default::default()
        };
        assert_eq!(
            block_on(editor.run_process(run)).unwrap_err().kind,
            ErrorKind::NotAllowed
        );
        // 入った人には、持ち主の設定やセッションを見せない。
        // 開くのは、共有しているフォルダ。
        let info = block_on(editor.bootstrap()).unwrap();
        assert!(info.recent.is_none() && info.user_settings_text.is_none());
        assert!(info.session.unwrap().contains("shared"));
        assert_eq!(info.me.unwrap().role, remote::Role::Edit);
        // 一覧: 持ち主はいない（このテストでは）、入った人は 2 人。
        assert_eq!(host.peers().len(), 2);
        // 持ち主と同じ扱いの画面（パスワードで入ったブラウザなど）も、切れたら一覧から消える。
        let browser = host.connect(Box::new(|_| {}));
        let app = host.connect(Box::new(|_| {}));
        // 持ち主と同じ扱いの画面は、いくつあっても 1 人として出す。
        assert_eq!(host.peers().len(), 3);
        browser.close();
        app.close();
        assert_eq!(host.peers().len(), 2);
    }

    #[test]
    fn watched_dirs_report_changes() {
        let d = tempfile::tempdir().unwrap();
        let client = local(&Host::new());
        let mut events = client.subscribe();
        client.watch(d.path());
        // 見張りが始まるのを待ってから書く。
        std::thread::sleep(std::time::Duration::from_millis(200));
        std::fs::write(d.path().join("x"), "").unwrap();
        let got = block_on(async {
            use futures::StreamExt as _;
            events.next().await
        });
        let Some(Event::DirChanged(dir)) = got else {
            panic!("{got:?}")
        };
        assert_eq!(
            PathBuf::from(dir).canonicalize().unwrap(),
            d.path().canonicalize().unwrap()
        );
    }
}
