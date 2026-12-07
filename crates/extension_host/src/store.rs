//! 起動後の段階的な反映（docs/ARCHITECTURE.md §5）。画面側。
//!
//! 拡張機能を探して読み、WASM を動かすのはホスト（host クレート）。ここはホストに頼み（`wire::Call`）、
//! 届いた中身（テーマ・文言・言語の対応など）を画面に反映する。拡張機能から画面へのお願いは
//! ホストから届き（`wire::Notice::Ask`）、[`UiRequest`] にして workspace に渡し、答えをホストへ返す。

use std::{collections::HashMap, future::Future, pin::Pin, sync::Arc};

/// かかった時間を測る（ブラウザでは std の時計が使えないので測らない）。
#[cfg(not(target_family = "wasm"))]
use std::time::Instant;
#[cfg(target_family = "wasm")]
#[derive(Clone, Copy)]
struct Instant;
#[cfg(target_family = "wasm")]
impl Instant {
    fn now() -> Instant {
        Instant
    }
    fn elapsed(&self) -> std::time::Duration {
        std::time::Duration::ZERO
    }
}

use futures::{
    StreamExt as _,
    channel::{mpsc as async_mpsc, oneshot},
};
use gpui_kit::{App, BorrowAppContext as _, Global};
use remote::RemoteExt as _;
use theme::ExtTokenSet;

use crate::{
    api::UiRequest,
    loader::{self, FailedExtension, LoadedExtension, Source},
    manifest::{CommandContribution, ViewContribution},
    registry::{Index, IndexEntry},
    ui::{UiEvent, WorkspaceEvent},
    wire::{self, Answer, Ask, Call, Notice, Package, Rendered, Reply},
};

/// Extension が提供するコマンド。
#[derive(Clone, Debug)]
pub struct ExtensionCommand {
    pub extension: String,
    pub command: CommandContribution,
}

/// 返事を待つもの（取り消されたら Err）。
pub type Reply_<T> = Pin<Box<dyn Future<Output = Result<Result<T, String>, oneshot::Canceled>>>>;

/// ホストで動いている 1 つの拡張機能への窓口。
pub struct RemoteExtension {
    pub id: String,
    client: remote::Client,
}

impl RemoteExtension {
    /// コマンドを実行する。結果は WASM 側の戻り値か、打ち切りなどのエラー。
    pub fn run_command(&self, command: &str) -> Reply_<()> {
        done(call(
            &self.client,
            Call::RunCommand {
                extension: self.id.clone(),
                command: command.to_string(),
            },
        ))
    }

    /// ビューの中身を描く（要素の木を返す）。
    pub fn render(&self, view: &str) -> Reply_<Rendered> {
        let r = call(
            &self.client,
            Call::Render {
                extension: self.id.clone(),
                view: view.to_string(),
            },
        );
        Box::pin(async move {
            Ok(match r.await {
                Ok(Reply::Rendered(r)) => Ok(*r),
                Ok(other) => Err(format!("思っていたのと違う返事: {other:?}")),
                Err(e) => Err(e),
            })
        })
    }

    /// ビューの中のイベントを渡す。
    pub fn ui_event(&self, view: &str, key: &str, event: UiEvent) -> Reply_<()> {
        done(call(
            &self.client,
            Call::UiEvent {
                extension: self.id.clone(),
                view: view.to_string(),
                key: key.to_string(),
                event,
            },
        ))
    }
}

impl RemoteExtension {
    /// 補完・ホバーを尋ねる（1.6.0）。`view` は `$complete` か `$hover`。
    pub fn query(&self, view: &str, key: &str, json: String) -> Reply_<crate::ui::QueryResult> {
        let r = call(
            &self.client,
            Call::Query {
                extension: self.id.clone(),
                view: view.to_string(),
                key: key.to_string(),
                json,
            },
        );
        Box::pin(async move {
            Ok(match r.await {
                Ok(Reply::Query(q)) => Ok(q),
                Ok(other) => Err(format!("思っていたのと違う返事: {other:?}")),
                Err(e) => Err(e),
            })
        })
    }
}

fn call(client: &remote::Client, c: Call) -> impl Future<Output = Result<Reply, String>> + use<> {
    let f = client.extension(wire::encode(&c));
    async move {
        let bytes = f.await.map_err(|e| e.message)?;
        wire::decode::<Result<Reply, String>>(&bytes)?
    }
}

fn done(f: impl Future<Output = Result<Reply, String>> + 'static) -> Reply_<()> {
    Box::pin(async move { Ok(f.await.map(drop)) })
}

/// 返事を待たずに送る（届いた順にホストが行う）。
fn send(client: &remote::Client, c: Call) {
    client.send(remote::Request::Extension(wire::encode(&c)));
}

/// 段階3: ホストで起動した WASM の Extension（gpui の Global）。
pub struct WasmHost {
    client: remote::Client,
    /// UI へのお願い。workspace が最初に1回だけ取り出す。
    requests: Option<async_mpsc::UnboundedReceiver<UiRequest>>,
    pub running: HashMap<String, Arc<RemoteExtension>>,
    /// 起動できなかったもの（ID, 理由）。
    pub failed: Vec<(String, String)>,
    /// 起動中の数。
    pub starting: usize,
    /// 最後にホストへ送った設定とルート（同じなら送らない）。
    settings: Option<crate::api::ExtensionSettings>,
    root: Option<Option<std::path::PathBuf>>,
}

impl Global for WasmHost {}

impl WasmHost {
    pub fn take_requests(cx: &mut App) -> Option<async_mpsc::UnboundedReceiver<UiRequest>> {
        if !cx.has_global::<WasmHost>() {
            return None;
        }
        cx.global_mut::<WasmHost>().requests.take()
    }

    /// コマンドを実行する。終わったら結果が返る。
    pub fn run_command(extension: &str, command: &str, cx: &App) -> Option<Reply_<()>> {
        let ext = cx.try_global::<WasmHost>()?.running.get(extension)?;
        Some(ext.run_command(command))
    }

    pub fn get(extension: &str, cx: &App) -> Option<Arc<RemoteExtension>> {
        cx.try_global::<WasmHost>()?.running.get(extension).cloned()
    }

    /// 起動中か（まだ起動していないなら true、起動に失敗したら false）。
    pub fn is_pending(extension: &str, cx: &App) -> bool {
        cx.try_global::<WasmHost>()
            .is_some_and(|h| !h.running.contains_key(extension) && !h.failed.iter().any(|(id, _)| id == extension))
    }

    pub fn failure(extension: &str, cx: &App) -> Option<String> {
        let h = cx.try_global::<WasmHost>()?;
        h.failed.iter().find(|(id, _)| id == extension).map(|(_, e)| e.clone())
    }

    /// 起動中のすべての Extension に知らせる。
    pub fn broadcast(event: WorkspaceEvent, cx: &App) {
        if let Some(h) = cx.try_global::<WasmHost>() {
            send(&h.client, Call::Broadcast(event));
        }
    }

    /// 利用者の設定を拡張機能に渡す。前に渡したものと違えば true。
    pub fn set_extension_settings(settings: crate::api::ExtensionSettings, cx: &mut App) -> bool {
        if !cx.has_global::<WasmHost>() {
            return false;
        }
        let h = cx.global_mut::<WasmHost>();
        if h.settings.as_ref() == Some(&settings) {
            return false;
        }
        let json = serde_json::to_string(&settings).unwrap_or_default();
        h.settings = Some(settings);
        send(&h.client, Call::SetSettings(json));
        true
    }

    /// ワークスペースのルート（拡張機能のファイル関数の基準）。
    pub fn set_workspace_root(root: Option<std::path::PathBuf>, cx: &mut App) {
        if !cx.has_global::<WasmHost>() {
            return;
        }
        let h = cx.global_mut::<WasmHost>();
        if h.root.as_ref() == Some(&root) {
            return;
        }
        h.root = Some(root.clone());
        send(&h.client, Call::SetRoot(root.as_deref().map(remote::wire)));
    }
}

/// Extension が提供するビュー。
#[derive(Clone, Debug)]
pub struct ExtensionView {
    pub extension: String,
    pub view: ViewContribution,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// データ系の権限（テーマ・Token・文言・言語）を読み込み中。
    Loading,
    Ready,
}

/// 読み込んだ Extension の一覧（gpui の Global）。変化は `cx.observe_global::<ExtensionStore>` で受け取る。
pub struct ExtensionStore {
    pub stage: Stage,
    pub extensions: Vec<Arc<LoadedExtension>>,
    pub failed: Vec<Arc<FailedExtension>>,
    pub disabled: Vec<String>,
    pub tokens: ExtTokenSet,
    /// 拡張子（小文字）→ 言語名
    pub languages_by_extension: HashMap<String, String>,
    /// ファイル名（小文字）→ 言語名
    pub languages_by_file_name: HashMap<String, String>,
    /// 段階1にかかった時間（ミリ秒）。
    pub load_ms: u128,
}

impl Global for ExtensionStore {}

impl ExtensionStore {
    pub fn get(cx: &App) -> Option<&ExtensionStore> {
        cx.try_global::<ExtensionStore>()
    }

    /// 有効な Extension が提供するテーマ。
    pub fn themes(&self) -> impl Iterator<Item = &theme::ThemeFile> {
        self.enabled().flat_map(|e| e.themes.iter())
    }

    /// 有効な Extension が提供する色分けの文法。
    pub fn grammars(&self) -> impl Iterator<Item = &crate::loader::Grammar> {
        self.enabled().flat_map(|e| e.grammars.iter())
    }

    /// 有効な Extension が宣言した言語（言語の拡張機能の順）。
    pub fn languages(&self) -> impl Iterator<Item = &crate::manifest::LanguageContribution> {
        self.enabled().flat_map(|e| e.manifest.contributes.languages.iter())
    }

    /// 有効な Extension が宣言した言語（名前ごとに最初のもの）。
    pub fn language(&self, name: &str) -> Option<&crate::manifest::LanguageContribution> {
        self.languages().find(|l| l.name == name)
    }

    /// 有効な Extension が提供するアイコンテーマ。
    pub fn icon_themes(&self) -> impl Iterator<Item = &crate::icon_theme::IconTheme> {
        self.enabled().flat_map(|e| e.icon_themes.iter())
    }

    /// 有効な Extension が宣言したデバッガー（DAP のアダプター）。
    pub fn debuggers(&self) -> impl Iterator<Item = &crate::manifest::DebuggerContribution> {
        self.enabled().flat_map(|e| e.manifest.contributes.debuggers.iter())
    }

    /// 有効な Extension が宣言した AI のエージェント（拡張機能の id と一緒に）。
    pub fn agent_servers(&self) -> impl Iterator<Item = (&str, &crate::manifest::AgentServerContribution)> {
        self.enabled().flat_map(|e| {
            e.manifest
                .contributes
                .agent_servers
                .iter()
                .map(move |a| (e.manifest.id.as_str(), a))
        })
    }

    /// 有効な Extension が提供する syntax テーマ。
    pub fn syntax_themes(&self) -> impl Iterator<Item = &theme::SyntaxTheme> {
        self.enabled().flat_map(|e| e.syntax_themes.iter())
    }

    /// 有効な Extension が提供するビュー。
    pub fn views(&self) -> Vec<ExtensionView> {
        self.enabled()
            .flat_map(|e| {
                e.manifest.contributes.views.iter().map(|v| ExtensionView {
                    extension: e.manifest.id.clone(),
                    view: v.clone(),
                })
            })
            .collect()
    }

    /// このファイル名をビューで開く Extension（`custom_editors` の `priority: default` で、最初に合ったもの）。
    pub fn custom_editor_for(&self, file_name: &str) -> Option<ExtensionView> {
        self.enabled().find_map(|e| {
            let c = e
                .manifest
                .contributes
                .custom_editors
                .iter()
                .find(|c| c.priority == crate::manifest::CustomEditorPriority::Default && c.matches(file_name))?;
            let view = e.manifest.contributes.views.iter().find(|v| v.id == c.view)?;
            Some(ExtensionView {
                extension: e.manifest.id.clone(),
                view: view.clone(),
            })
        })
    }

    /// 有効な Extension が提供するコマンド。
    pub fn commands(&self) -> Vec<ExtensionCommand> {
        self.enabled()
            .flat_map(|e| {
                e.manifest.contributes.commands.iter().map(|c| ExtensionCommand {
                    extension: e.manifest.id.clone(),
                    command: c.clone(),
                })
            })
            .collect()
    }

    pub fn enabled(&self) -> impl Iterator<Item = &Arc<LoadedExtension>> {
        self.extensions
            .iter()
            .filter(|e| !self.disabled.contains(&e.manifest.id))
    }
}

/// ホストから届いたファイルを読む。
fn unpack(p: Package) -> Result<LoadedExtension, Vec<String>> {
    loader::load(Source::Files {
        files: p.files.into_iter().collect(),
        builtin: p.builtin,
        dir: p.dir.map(Into::into),
    })
}

/// 段階1を始める。探して読むのも WASM の起動もホストが行い、ここは届いたものを反映する。
pub fn start(disabled: Vec<String>, cx: &mut App) {
    let client = cx.remote();
    let (tx, requests) = async_mpsc::unbounded();
    cx.set_global(WasmHost {
        client: client.clone(),
        requests: Some(requests),
        running: HashMap::new(),
        failed: Vec::new(),
        starting: 0,
        settings: None,
        root: None,
    });
    cx.set_global(ExtensionStore {
        stage: Stage::Loading,
        extensions: Vec::new(),
        failed: Vec::new(),
        disabled: disabled.clone(),
        tokens: ExtTokenSet::default(),
        languages_by_extension: HashMap::new(),
        languages_by_file_name: HashMap::new(),
        load_ms: 0,
    });
    // ホストからの知らせ（起動の結果と、拡張機能から画面へのお願い）。
    let mut notices = client.subscribe_where(|e| matches!(e, remote::Event::Extension(_)));
    let answers = client.clone();
    cx.spawn(async move |cx| {
        while let Some(remote::Event::Extension(bytes)) = notices.next().await {
            let notice = match wire::decode::<Notice>(&bytes) {
                Ok(n) => n,
                Err(e) => {
                    log::warn!("拡張機能の知らせを読めない: {e}");
                    continue;
                }
            };
            match notice {
                Notice::Started { id, result } => {
                    let client = answers.clone();
                    cx.update(|cx| started(id, result, client, cx));
                }
                Notice::Ask { ask, request } => {
                    let mut waiting = Vec::new();
                    forward(ask, request, &tx, &answers, &mut waiting);
                    for w in waiting {
                        cx.spawn(async move |_| w.await).detach();
                    }
                }
            }
        }
    })
    .detach();

    let started = Instant::now();
    let load = call(
        &client,
        Call::Start {
            disabled: disabled.clone(),
        },
    );
    cx.spawn(async move |cx| {
        let (loaded, failed) = match load.await {
            Ok(Reply::Packages { packages, failed }) => {
                let mut ok = Vec::new();
                let mut bad: Vec<FailedExtension> = failed
                    .into_iter()
                    .map(|(location, errors)| FailedExtension { location, errors })
                    .collect();
                for p in packages {
                    let location = p.dir.clone().unwrap_or_else(|| "builtin".into());
                    match unpack(p) {
                        Ok(e) => ok.push(e),
                        Err(errors) => bad.push(FailedExtension { location, errors }),
                    }
                }
                (ok, bad)
            }
            Ok(other) => {
                log::error!("拡張機能の読み込み: 思っていたのと違う返事 {other:?}");
                (Vec::new(), Vec::new())
            }
            Err(e) => {
                log::error!("拡張機能を読み込めなかった: {e}");
                (Vec::new(), Vec::new())
            }
        };
        cx.update(|cx| apply(loaded, failed, disabled, started, cx));
    })
    .detach();
}

/// WASM の起動が終わった。
fn started(id: String, result: Result<u64, String>, client: remote::Client, cx: &mut App) {
    if !cx.has_global::<WasmHost>() {
        return;
    }
    let h = cx.global_mut::<WasmHost>();
    h.starting = h.starting.saturating_sub(1);
    h.running.remove(&id);
    h.failed.retain(|(f, _)| *f != id);
    match result {
        Ok(ms) => {
            log::info!("Extension `{id}` を {ms}ms で起動した");
            h.running.insert(id.clone(), Arc::new(RemoteExtension { id, client }));
        }
        Err(e) => {
            log::error!("Extension `{id}` を起動できなかった: {e}");
            h.failed.push((id, e));
        }
    }
}

/// 答えを待って、ホストへ返す Future。
type Waiting = Pin<Box<dyn Future<Output = ()>>>;

/// 拡張機能からのお願いを [`UiRequest`] にして workspace へ渡す。答えの要るものは、
/// 答えを待ってホストへ返す Future を `waiting` に足す（呼んだ側が UI スレッドで動かす）。
fn forward(
    ask: u64,
    request: Ask,
    tx: &async_mpsc::UnboundedSender<UiRequest>,
    client: &remote::Client,
    waiting: &mut Vec<Waiting>,
) {
    fn answer<T: 'static>(
        ask: u64,
        client: &remote::Client,
        wrap: impl FnOnce(T) -> Answer + 'static,
        fallback: T,
        waiting: &mut Vec<Waiting>,
    ) -> oneshot::Sender<T> {
        let (tx, rx) = oneshot::channel::<T>();
        let client = client.clone();
        waiting.push(Box::pin(async move {
            let v = rx.await.unwrap_or(fallback);
            send(&client, Call::Answer { ask, answer: wrap(v) });
        }));
        tx
    }
    let req = match request {
        Ask::Notify {
            extension,
            level,
            message,
        } => UiRequest::Notify {
            extension,
            level,
            message,
        },
        Ask::ActiveDocument => UiRequest::ActiveDocument {
            reply: answer(ask, client, Answer::ActiveDocument, None, waiting),
        },
        Ask::ReplaceActiveText { text } => UiRequest::ReplaceActiveText {
            text,
            reply: answer(
                ask,
                client,
                Answer::ReplaceActiveText,
                Err("UI が応えなかった".into()),
                waiting,
            ),
        },
        Ask::OpenFile { path, line } => UiRequest::OpenFile {
            path: remote::unwire(&path),
            line,
        },
        Ask::EditorView { editor } => UiRequest::EditorView {
            editor,
            reply: answer(ask, client, Answer::EditorView, None, waiting),
        },
        Ask::EditorText { editor } => UiRequest::EditorText {
            editor,
            reply: answer(ask, client, Answer::EditorText, None, waiting),
        },
        Ask::EditorLines { editor, first, last } => UiRequest::EditorLines {
            editor,
            first,
            last,
            reply: answer(ask, client, Answer::EditorLines, None, waiting),
        },
        Ask::ScrollEditor { editor, line } => UiRequest::ScrollEditor { editor, line },
        Ask::DecorateFiles { extension, marks } => UiRequest::DecorateFiles {
            extension,
            marks: marks.into_iter().map(|(p, s)| (remote::unwire(&p), s)).collect(),
        },
        Ask::ShowDiff {
            extension,
            path,
            rel,
            base,
            base_label,
        } => UiRequest::ShowDiff {
            extension,
            path: remote::unwire(&path),
            rel,
            base,
            base_label,
        },
        Ask::Invalidate { extension } => UiRequest::Invalidate { extension },
        Ask::OpenTab {
            extension,
            view,
            instance,
            title,
        } => UiRequest::OpenTab {
            extension,
            view,
            instance,
            title,
        },
        Ask::SetTab {
            extension,
            view,
            instance,
            title,
            dirty,
        } => UiRequest::SetTab {
            extension,
            view,
            instance,
            title,
            dirty,
        },
        Ask::SetStatus { extension, items } => UiRequest::SetStatus { extension, items },
        Ask::CopyText { text } => UiRequest::CopyText { text },
        Ask::PickFolder { extension, title } => UiRequest::PickFolder {
            extension,
            title,
            reply: answer(ask, client, Answer::Picked, None, waiting),
        },
        Ask::QuickPick {
            extension,
            placeholder,
            items,
            input,
        } => UiRequest::QuickPick {
            extension,
            placeholder,
            items,
            input,
            reply: answer(ask, client, Answer::Picked, None, waiting),
        },
        Ask::OpenFolder { path } => UiRequest::OpenFolder { path: path.into() },
        Ask::RunInTerminal {
            extension,
            title,
            command,
            args,
            cwd,
        } => UiRequest::RunInTerminal {
            extension,
            title,
            command,
            args,
            cwd: cwd.into(),
        },
        Ask::TaskOutput {
            extension,
            id,
            title,
            text,
            start,
        } => UiRequest::TaskOutput {
            extension,
            id,
            title,
            text,
            start,
        },
        Ask::TaskDone { extension, id, code } => UiRequest::TaskDone { extension, id, code },
        Ask::SetDiagnostics { extension, path, items } => UiRequest::SetDiagnostics {
            extension,
            path: path.into(),
            items,
        },
        Ask::SetAnnotations {
            extension,
            path,
            items,
            cursor_only,
        } => UiRequest::SetAnnotations {
            extension,
            path: path.into(),
            items,
            cursor_only,
        },
        Ask::InsertText { text } => UiRequest::InsertText {
            text,
            reply: answer(
                ask,
                client,
                Answer::ReplaceActiveText,
                Err("UI が応えなかった".into()),
                waiting,
            ),
        },
        Ask::SetRunConfigs {
            extension,
            items,
            selected,
        } => UiRequest::SetRunConfigs {
            extension,
            items,
            selected,
        },
    };
    let _ = tx.unbounded_send(req);
}

fn apply(
    loaded: Vec<LoadedExtension>,
    failed: Vec<FailedExtension>,
    disabled: Vec<String>,
    started: Instant,
    cx: &mut App,
) {
    let mut tokens = ExtTokenSet::default();
    let mut by_ext = HashMap::new();
    let mut by_name = HashMap::new();
    for e in loaded.iter().filter(|e| !disabled.contains(&e.manifest.id)) {
        register(e, &mut tokens, &mut by_ext, &mut by_name, cx);
    }
    for f in &failed {
        log::error!(
            "Extension を読み込めなかった（{}）: {}",
            f.location,
            f.errors.join(" / ")
        );
    }
    let load_ms = started.elapsed().as_millis();
    log::info!(
        "Extension: {} 個を {load_ms}ms で読み込んだ（失敗 {} 個）",
        loaded.len(),
        failed.len()
    );
    let starting = loaded
        .iter()
        .filter(|e| !disabled.contains(&e.manifest.id) && e.manifest.main.is_some())
        .count();
    if cx.has_global::<WasmHost>() {
        // 起動の結果が先に届いていることもあるので、まだのものだけを数える。
        let h = cx.global_mut::<WasmHost>();
        let done = h.running.len() + h.failed.len();
        h.starting = starting.saturating_sub(done);
    }
    cx.set_global(ExtensionStore {
        stage: Stage::Ready,
        extensions: loaded.into_iter().map(Arc::new).collect(),
        failed: failed.into_iter().map(Arc::new).collect(),
        disabled,
        tokens,
        languages_by_extension: by_ext,
        languages_by_file_name: by_name,
        load_ms,
    });
}

/// 1 つの拡張機能のデータ（Token・文言・言語の対応）を反映する。
fn register(
    e: &LoadedExtension,
    tokens: &mut ExtTokenSet,
    by_ext: &mut HashMap<String, String>,
    by_name: &mut HashMap<String, String>,
    cx: &mut App,
) {
    let id = &e.manifest.id;
    for w in &e.warnings {
        log::warn!("Extension `{id}`: {w}");
    }
    for (key, decl) in &e.manifest.tokens {
        if let Err(err) = tokens.declare(id, key, decl.clone()) {
            log::warn!("Extension `{id}`: {err}");
        }
    }
    for m in &e.messages {
        if let Err(errs) = i18n::add_messages(m.clone(), cx) {
            for err in errs {
                log::warn!("Extension `{id}`: {err}");
            }
        }
    }
    for l in &e.manifest.contributes.languages {
        for x in &l.extensions {
            by_ext.insert(x.to_lowercase(), l.name.clone());
        }
        for f in &l.file_names {
            by_name.insert(f.to_lowercase(), l.name.clone());
        }
    }
}

/// 公開されている一覧を読む（ホストが取ってくる）。
pub fn fetch_index(url: String, cx: &App) -> impl Future<Output = Result<Index, String>> + use<> {
    let r = call(&cx.remote(), Call::FetchIndex { url });
    async move {
        match r.await? {
            Reply::Json(j) => serde_json::from_str(&j).map_err(|e| e.to_string()),
            other => Err(format!("思っていたのと違う返事: {other:?}")),
        }
    }
}

/// 一覧の項目を入れて、すぐに使えるようにする（同じ ID のものは置き換え、起動し直す）。
pub fn install(
    entry: &IndexEntry,
    index_url: String,
    cx: &App,
) -> impl Future<Output = Result<Package, String>> + use<> {
    let client = cx.remote();
    let entry = serde_json::to_string(entry).unwrap_or_default();
    async move {
        let dir = match call(&client, Call::Install { entry, index_url }).await? {
            Reply::Path(p) => p,
            other => return Err(format!("思っていたのと違う返事: {other:?}")),
        };
        match call(&client, Call::AddInstalled { dir }).await? {
            Reply::Package(p) => Ok(p),
            other => Err(format!("思っていたのと違う返事: {other:?}")),
        }
    }
}

/// [`install`] で届いた中身を画面に反映する（起動の結果は [`Notice::Started`] で別に届く）。
pub fn add_installed(package: Package, cx: &mut App) -> Result<(), String> {
    let e = unpack(package).map_err(|e| e.join(" / "))?;
    let id = e.manifest.id.clone();
    if !cx.has_global::<ExtensionStore>() {
        return Err("Extension の読み込みが始まっていない".into());
    }
    let mut tokens = ExtTokenSet::default();
    let mut by_ext = HashMap::new();
    let mut by_name = HashMap::new();
    register(&e, &mut tokens, &mut by_ext, &mut by_name, cx);
    let has_wasm = e.manifest.main.is_some();
    cx.update_global::<ExtensionStore, _>(|store, _| {
        for (key, decl) in &e.manifest.tokens {
            if let Err(err) = store.tokens.declare(&id, key, decl.clone()) {
                log::warn!("Extension `{id}`: {err}");
            }
        }
        store.languages_by_extension.extend(by_ext);
        store.languages_by_file_name.extend(by_name);
        store.disabled.retain(|d| *d != id);
        store.extensions.retain(|x| x.manifest.id != id);
        store.extensions.push(Arc::new(e));
    });
    if cx.has_global::<WasmHost>() {
        cx.update_global::<WasmHost, _>(|h, _| {
            h.running.remove(&id);
            h.failed.retain(|(f, _)| *f != id);
            if has_wasm {
                h.starting += 1;
            }
        });
    }
    log::info!("Extension `{id}` を入れた");
    Ok(())
}

/// 入れた拡張機能を消す（ホストのフォルダから）。
pub fn uninstall(id: String, cx: &App) -> impl Future<Output = Result<(), String>> + use<> {
    let r = call(&cx.remote(), Call::Uninstall { id });
    async move { r.await.map(drop) }
}
