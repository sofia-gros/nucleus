//! 段階3: WASM（Component Model）の Extension を動かす（docs/ARCHITECTURE.md §4.3, §5）。
//!
//! - Extension ごとに専用のスレッドを1本持ち、その上で wasmtime の Store を動かす。UI スレッドは止めない。
//! - ホスト関数は manifest の権限を毎回確かめる。権限がなければエラーを返す（WASM 側で扱える）。
//! - エディタや通知など UI に触る関数は [`UiRequest`] を UI スレッドに送り、返事を待つ。
//! - 1回の呼び出しは [`CALL_TIMEOUT`] まで、メモリは [`MEMORY_LIMIT`] まで。超えたら打ち切る。
//! - WASI は p2。ファイル・ネットワーク・環境変数は渡さない（標準出力・標準エラーはログに流す）。

use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
    sync::{
        Arc, OnceLock, RwLock,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

use futures::channel::{mpsc as async_mpsc, oneshot};
use wasmtime::{
    Config, Engine, Store, StoreLimits, StoreLimitsBuilder,
    component::{Component as WasmComponent, HasSelf, Linker, ResourceTable},
};
use wasmtime_wasi::{WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

use crate::manifest::Manifest;

mod bindings {
    wasmtime::component::bindgen!({
        path: "../extension_api/wit",
        world: "extension",
    });
}

use bindings::nucleus::extension::host::{self, Document, LogLevel, NotificationLevel, ProcessOutput};
/// WIT が作った ui@1 の型（ホストの中だけで使い、外へは crate::ui の型にして渡す）。
use bindings::nucleus::extension::{events as wit_events, ui as wit_ui};

pub use crate::api::{ActiveDocument, EditorViewInfo, FileState, NoticeLevel, UiRequest};
pub use crate::ui::{self, WorkspaceEvent};

/// 1回の呼び出し（activate / run-command）に使える時間。
pub const CALL_TIMEOUT: Duration = Duration::from_secs(5);
/// 1つの Extension が使えるメモリ。
pub const MEMORY_LIMIT: usize = 64 << 20;
/// epoch を進める間隔。
const TICK: Duration = Duration::from_millis(50);
/// `run-process` の出力の上限（それぞれ）。
const PROCESS_OUTPUT_LIMIT: usize = 4 << 20;

/// UI 側とのつながり。ExtensionStore が1つ持つ。
#[derive(Clone)]
pub struct HostContext {
    ui: async_mpsc::UnboundedSender<UiRequest>,
    root: Arc<RwLock<Option<PathBuf>>>,
    /// 利用者が変えた Extension の設定（Extension の ID → キー → 値）。
    settings: Arc<RwLock<ExtensionSettings>>,
}

pub use crate::api::ExtensionSettings;

pub use crate::wire::Rendered;

impl HostContext {
    pub fn new() -> (HostContext, async_mpsc::UnboundedReceiver<UiRequest>) {
        let (tx, rx) = async_mpsc::unbounded();
        (
            HostContext {
                ui: tx,
                root: Arc::new(RwLock::new(None)),
                settings: Arc::default(),
            },
            rx,
        )
    }

    /// ワークスペースのルート（ファイル関数の基準）を設定する。
    pub fn set_workspace_root(&self, root: Option<PathBuf>) {
        if let Ok(mut r) = self.root.write() {
            *r = root;
        }
    }

    /// 利用者の設定を入れ替える。値が変わったら true。
    pub fn set_extension_settings(&self, settings: ExtensionSettings) -> bool {
        match self.settings.write() {
            Ok(mut s) if *s != settings => {
                *s = settings;
                true
            }
            _ => false,
        }
    }

    fn setting(&self, extension: &str, key: &str) -> Option<serde_json::Value> {
        self.settings.read().ok()?.get(extension)?.get(key).cloned()
    }

    fn root(&self) -> Option<PathBuf> {
        self.root.read().ok().and_then(|r| r.clone())
    }
}

enum Call {
    RunCommand {
        id: String,
        reply: oneshot::Sender<Result<(), String>>,
    },
    Render {
        view: String,
        reply: oneshot::Sender<Result<Rendered, String>>,
    },
    UiEvent {
        view: String,
        key: String,
        event: ui::UiEvent,
        reply: oneshot::Sender<Result<(), String>>,
    },
    Workspace(WorkspaceEvent),
    /// 1.6.0: `$complete`・`$hover`。中で `complete`・`hover` を呼んでもらい、それを返す。
    Query {
        view: String,
        key: String,
        json: String,
        reply: oneshot::Sender<Result<ui::QueryResult, String>>,
    },
}

/// 起動した WASM Extension。落としたらスレッドも終わる。
pub struct WasmExtension {
    pub id: String,
    calls: Sender<Call>,
    timer: TimerSender,
    tasks: Tasks,
}

/// `set-timer` が使う、自分への送り口（1.5.0）。
type TimerSender = Arc<std::sync::Mutex<Option<Sender<Call>>>>;

impl Drop for WasmExtension {
    fn drop(&mut self) {
        if let Ok(mut t) = self.timer.lock() {
            *t = None;
        }
        // 裏で動かしているコマンドも止める。
        if let Ok(mut tasks) = self.tasks.lock() {
            for (_, t) in tasks.drain() {
                t.kill();
            }
        }
    }
}

/// `spawn-task` で動かしているコマンド（1.6.0）。
#[derive(Clone)]
struct TaskHandle {
    child: Arc<std::sync::Mutex<std::process::Child>>,
    pid: u32,
}

impl TaskHandle {
    /// 子の子（cargo が起動したゲームなど）までまとめて止める。
    fn kill(&self) {
        #[cfg(unix)]
        {
            // 起動のときに作ったプロセスグループ（番号は子の pid）へ送る。0 や 1 には決して送らない。
            // 外の `kill` コマンドは使わない（負の番号の読み方が環境で違い、ほかのプロセスまで止めたことがある）。
            if let Ok(pgid) = libc::pid_t::try_from(self.pid)
                && pgid > 1
            {
                // SAFETY: 引数は数だけで、メモリには触れない。
                unsafe {
                    libc::kill(-pgid, libc::SIGTERM);
                }
            }
        }
        #[cfg(windows)]
        {
            let _ = background::command("taskkill")
                .args(["/T", "/F", "/PID", &self.pid.to_string()])
                .status();
        }
        if let Ok(mut c) = self.child.lock() {
            let _ = c.kill();
        }
    }
}

type Tasks = Arc<std::sync::Mutex<HashMap<String, TaskHandle>>>;

impl WasmExtension {
    /// コマンドを実行する。結果は WASM 側の戻り値か、打ち切りなどのエラー。
    pub fn run_command(&self, id: &str) -> oneshot::Receiver<Result<(), String>> {
        let (reply, rx) = oneshot::channel();
        if let Err(mpsc::SendError(Call::RunCommand { reply, .. })) = self.calls.send(Call::RunCommand {
            id: id.to_string(),
            reply,
        }) {
            let _ = reply.send(Err("Extension は止まっている".into()));
        }
        rx
    }

    /// ビューの中身を描く（要素の木を返す）。
    pub fn render(&self, view: &str) -> oneshot::Receiver<Result<Rendered, String>> {
        let (reply, rx) = oneshot::channel();
        if let Err(mpsc::SendError(Call::Render { reply, .. })) = self.calls.send(Call::Render {
            view: view.to_string(),
            reply,
        }) {
            let _ = reply.send(Err("Extension は止まっている".into()));
        }
        rx
    }

    /// ビューの中のイベントを渡す。
    pub fn ui_event(&self, view: &str, key: &str, event: ui::UiEvent) -> oneshot::Receiver<Result<(), String>> {
        let (reply, rx) = oneshot::channel();
        if let Err(mpsc::SendError(Call::UiEvent { reply, .. })) = self.calls.send(Call::UiEvent {
            view: view.to_string(),
            key: key.to_string(),
            event,
            reply,
        }) {
            let _ = reply.send(Err("Extension は止まっている".into()));
        }
        rx
    }

    /// 補完・ホバーを尋ねる（1.6.0）。
    pub fn query(&self, view: &str, key: &str, json: String) -> oneshot::Receiver<Result<ui::QueryResult, String>> {
        let (reply, rx) = oneshot::channel();
        if let Err(mpsc::SendError(Call::Query { reply, .. })) = self.calls.send(Call::Query {
            view: view.to_string(),
            key: key.to_string(),
            json,
            reply,
        }) {
            let _ = reply.send(Err("Extension は止まっている".into()));
        }
        rx
    }

    /// ワークスペースで起きたことを知らせる（返事は待たない）。
    pub fn workspace_event(&self, event: WorkspaceEvent) {
        let _ = self.calls.send(Call::Workspace(event));
    }
}

fn engine() -> Result<&'static Engine, String> {
    static ENGINE: OnceLock<Result<Engine, String>> = OnceLock::new();
    ENGINE
        .get_or_init(|| {
            let mut config = Config::new();
            config.epoch_interruption(true);
            let engine = Engine::new(&config).map_err(|e| e.to_string())?;
            let ticker = engine.clone();
            std::thread::Builder::new()
                .name("wasm-epoch".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(TICK);
                        ticker.increment_epoch();
                    }
                })
                .map_err(|e| e.to_string())?;
            Ok(engine)
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn deadline_ticks() -> u64 {
    (CALL_TIMEOUT.as_millis() / TICK.as_millis()) as u64
}

/// Extension を起動する（コンパイルと activate をそのスレッドで行う）。
/// 結果（activate の成否）は戻り値の Receiver に届く。
pub fn spawn(
    manifest: Manifest,
    wasm: Arc<[u8]>,
    host: HostContext,
) -> (WasmExtension, oneshot::Receiver<Result<Duration, String>>) {
    let (calls_tx, calls_rx) = mpsc::channel();
    let (ready_tx, ready_rx) = oneshot::channel();
    let id = manifest.id.clone();
    let thread_name = format!("ext:{id}");
    // 自分への送り口は、WasmExtension を落としたら外す（残すとスレッドが終わらない）。
    let timer: TimerSender = Arc::new(std::sync::Mutex::new(Some(calls_tx.clone())));
    let own_calls = timer.clone();
    let tasks: Tasks = Arc::default();
    let own_tasks = tasks.clone();
    let spawned = std::thread::Builder::new().name(thread_name).spawn(move || {
        let started = Instant::now();
        match Instance::new(manifest, &wasm, host, own_calls, own_tasks) {
            Ok(mut inst) => {
                let r = inst.activate();
                let ok = r.is_ok();
                let _ = ready_tx.send(r.map(|_| started.elapsed()));
                if ok {
                    inst.serve(calls_rx);
                }
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e));
            }
        }
    });
    if let Err(e) = spawned {
        log::error!("Extension `{id}` のスレッドを作れなかった: {e}");
    }
    (
        WasmExtension {
            id,
            calls: calls_tx,
            timer,
            tasks,
        },
        ready_rx,
    )
}

struct State {
    manifest: Manifest,
    host: HostContext,
    /// `render` の中で `canvas-text` で足された文字。
    canvas_texts: HashMap<String, Vec<ui::TextLine>>,
    /// `render` の中で `canvas-image` で足された画像（1.5.0）。
    canvas_images: HashMap<String, Vec<ui::CanvasImage>>,
    /// `render` の中で `canvas-options` で決めた操作（1.5.0）。
    canvas_options: HashMap<String, ui::CanvasOptions>,
    /// 自分への呼び出し（`set-timer` が後で `$timer` を送る）と、待っているタイマーのビュー（1.5.0）。
    calls: TimerSender,
    timers: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    /// `render` の中で `form-field` で決めた部品（1.6.0）。
    form_fields: HashMap<String, ui::FormField>,
    panes: HashMap<String, f32>,
    /// `$complete`・`$hover` の中で返されたもの（1.6.0）。
    query: ui::QueryResult,
    /// `pick-folder` で選ばれたフォルダ（ワークスペースの外でも使える、1.6.0）。
    granted: Arc<std::sync::Mutex<Vec<PathBuf>>>,
    /// `spawn-task` で動かしているもの（1.6.0）。
    tasks: Tasks,
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

struct Instance {
    store: Store<State>,
    bindings: bindings::Extension,
}

impl Instance {
    fn new(
        manifest: Manifest,
        wasm: &[u8],
        host: HostContext,
        calls: TimerSender,
        tasks: Tasks,
    ) -> Result<Instance, String> {
        let engine = engine()?;
        let component = WasmComponent::new(engine, wasm).map_err(|e| format!("WASM を読めない: {e}"))?;
        let mut linker: Linker<State> = Linker::new(engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).map_err(|e| e.to_string())?;
        bindings::Extension::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s).map_err(|e| e.to_string())?;
        // 標準出力・標準エラーは捨てる（ログには `host.log` を使う）。ファイル・ネットワークは渡さない。
        let wasi = WasiCtxBuilder::new().build();
        let manifest_id = manifest.id.clone();
        let state = State {
            manifest,
            host,
            canvas_texts: HashMap::new(),
            canvas_images: HashMap::new(),
            canvas_options: HashMap::new(),
            calls,
            timers: Arc::default(),
            form_fields: HashMap::new(),
            panes: HashMap::new(),
            query: ui::QueryResult::default(),
            granted: Arc::new(std::sync::Mutex::new(grants::load(&manifest_id))),
            tasks,
            wasi,
            table: ResourceTable::new(),
            limits: StoreLimitsBuilder::new()
                .memory_size(MEMORY_LIMIT)
                .instances(16)
                .tables(64)
                .memories(16)
                .build(),
        };
        let mut store = Store::new(engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_epoch_deadline(deadline_ticks());
        let bindings = bindings::Extension::instantiate(&mut store, &component, &linker)
            .map_err(|e| format!("起動できない: {e}"))?;
        Ok(Instance { store, bindings })
    }

    fn activate(&mut self) -> Result<(), String> {
        self.store.set_epoch_deadline(deadline_ticks());
        match self.bindings.call_activate(&mut self.store) {
            Ok(r) => r,
            Err(e) => Err(trap_message(e)),
        }
    }

    fn serve(&mut self, calls: Receiver<Call>) {
        while let Ok(call) = calls.recv() {
            self.store.set_epoch_deadline(deadline_ticks());
            let (trap, invalidate) = match call {
                Call::RunCommand { id, reply } => {
                    let r = flat(self.bindings.call_run_command(&mut self.store, &id));
                    let trap = trapped(&r);
                    let _ = reply.send(r);
                    (trap, true)
                }
                Call::Render { view, reply } => {
                    let data = self.store.data_mut();
                    data.canvas_texts.clear();
                    data.canvas_images.clear();
                    data.canvas_options.clear();
                    data.form_fields.clear();
                    data.panes.clear();
                    let r = self
                        .bindings
                        .call_render(&mut self.store, &view)
                        .map_err(trap_message)
                        .map(|nodes| nodes.into_iter().map(convert::node).collect::<Vec<_>>())
                        .and_then(|nodes| validate_tree(&nodes).map(|_| nodes))
                        .map(|nodes| {
                            let data = self.store.data_mut();
                            Rendered {
                                nodes,
                                texts: std::mem::take(&mut data.canvas_texts),
                                images: std::mem::take(&mut data.canvas_images),
                                options: std::mem::take(&mut data.canvas_options),
                                fields: std::mem::take(&mut data.form_fields),
                                panes: std::mem::take(&mut data.panes),
                            }
                        });
                    let trap = trapped(&r);
                    let _ = reply.send(r);
                    (trap, false)
                }
                Call::UiEvent {
                    view,
                    key,
                    event,
                    reply,
                } => {
                    let event = convert::ui_event(event);
                    let r = flat(self.bindings.call_handle_ui_event(&mut self.store, &view, &key, &event));
                    let trap = trapped(&r);
                    let _ = reply.send(r);
                    (trap, true)
                }
                Call::Query { view, key, json, reply } => {
                    self.store.data_mut().query = ui::QueryResult::default();
                    let event = wit_ui::UiEvent::Submit(json);
                    let r = flat(self.bindings.call_handle_ui_event(&mut self.store, &view, &key, &event))
                        .map(|()| std::mem::take(&mut self.store.data_mut().query));
                    let trap = trapped(&r);
                    let _ = reply.send(r);
                    (trap, false)
                }
                Call::Workspace(event) => {
                    let event = convert::workspace_event(event);
                    let r = self
                        .bindings
                        .call_on_event(&mut self.store, &event)
                        .map_err(trap_message);
                    if let Err(e) = &r {
                        log::warn!("Extension `{}`: {e}", self.store.data().manifest.id);
                    }
                    (trapped(&r), true)
                }
            };
            if trap {
                // 打ち切られた Instance は中身が壊れているかもしれないので、それ以上使わない。
                log::warn!("Extension `{}` を止めた", self.store.data().manifest.id);
                return;
            }
            if invalidate && !self.store.data().manifest.contributes.views.is_empty() {
                let data = self.store.data();
                let _ = data.host.ui.unbounded_send(UiRequest::Invalidate {
                    extension: data.manifest.id.clone(),
                });
            }
        }
    }
}

fn flat(r: wasmtime::Result<Result<(), String>>) -> Result<(), String> {
    match r {
        Ok(r) => r,
        Err(e) => Err(trap_message(e)),
    }
}

fn trapped<T>(r: &Result<T, String>) -> bool {
    r.as_ref().is_err_and(|e| e.starts_with(TRAP_PREFIX))
}

pub use crate::ui::validate_tree;

/// WIT の型と crate::ui の型の入れ替え。
mod convert {
    use super::{ui, wit_events, wit_ui};

    fn tone(t: wit_ui::Tone) -> ui::Tone {
        match t {
            wit_ui::Tone::Default => ui::Tone::Default,
            wit_ui::Tone::Muted => ui::Tone::Muted,
            wit_ui::Tone::Accent => ui::Tone::Accent,
            wit_ui::Tone::Success => ui::Tone::Success,
            wit_ui::Tone::Warning => ui::Tone::Warning,
            wit_ui::Tone::Danger => ui::Tone::Danger,
            wit_ui::Tone::Info => ui::Tone::Info,
        }
    }

    fn size(s: wit_ui::Size) -> ui::Size {
        match s {
            wit_ui::Size::None => ui::Size::None,
            wit_ui::Size::Xs => ui::Size::Xs,
            wit_ui::Size::Sm => ui::Size::Sm,
            wit_ui::Size::Md => ui::Size::Md,
            wit_ui::Size::Lg => ui::Size::Lg,
        }
    }

    fn button(b: wit_ui::ButtonProps) -> ui::ButtonProps {
        ui::ButtonProps {
            key: b.key,
            label: b.label,
            icon: b.icon,
            style: match b.style {
                wit_ui::ButtonVariant::Primary => ui::ButtonVariant::Primary,
                wit_ui::ButtonVariant::Secondary => ui::ButtonVariant::Secondary,
                wit_ui::ButtonVariant::Ghost => ui::ButtonVariant::Ghost,
                wit_ui::ButtonVariant::Danger => ui::ButtonVariant::Danger,
            },
            disabled: b.disabled,
            tooltip: b.tooltip,
        }
    }

    pub fn node(n: wit_ui::Node) -> ui::Node {
        use wit_ui::Kind as W;
        let kind = match n.kind {
            W::Stack(p) => ui::Kind::Stack(ui::StackProps {
                direction: match p.direction {
                    wit_ui::Direction::Horizontal => ui::Direction::Horizontal,
                    wit_ui::Direction::Vertical => ui::Direction::Vertical,
                },
                gap: size(p.gap),
                padding: size(p.padding),
                grow: p.grow,
                spread: p.spread,
            }),
            W::Scroll => ui::Kind::Scroll,
            W::Text(p) => ui::Kind::Text(ui::TextProps {
                content: p.content,
                tone: tone(p.tone),
                size: size(p.size),
                bold: p.bold,
                mono: p.mono,
            }),
            W::Icon(p) => ui::Kind::Icon(ui::IconProps {
                name: p.name,
                tone: tone(p.tone),
            }),
            W::Button(p) => ui::Kind::Button(button(p)),
            W::Input(p) => ui::Kind::Input(ui::InputProps {
                key: p.key,
                placeholder: p.placeholder,
                value: p.value,
                revision: p.revision,
                multiline: p.multiline,
            }),
            W::ListItem(p) => ui::Kind::ListItem(ui::ListItemProps {
                key: p.key,
                label: p.label,
                detail: p.detail,
                icon: p.icon,
                icon_tone: tone(p.icon_tone),
                badge: p.badge,
                badge_tone: tone(p.badge_tone),
                selected: p.selected,
                actions: p.actions.into_iter().map(button).collect(),
            }),
            W::Section(p) => ui::Kind::Section(ui::SectionProps {
                key: p.key,
                title: p.title,
                count: p.count,
                collapsed: p.collapsed,
                actions: p.actions.into_iter().map(button).collect(),
            }),
            W::Divider => ui::Kind::Divider,
            W::Skeleton => ui::Kind::Skeleton,
            W::Canvas(p) => ui::Kind::Canvas(ui::CanvasProps {
                key: p.key,
                width: p.width,
                rects: p
                    .rects
                    .into_iter()
                    .map(|r| ui::DrawRect {
                        x: r.x,
                        y: r.y,
                        width: r.width,
                        height: r.height,
                        color: r.color,
                        alpha: r.alpha,
                    })
                    .collect(),
            }),
        };
        ui::Node {
            kind,
            children: n.children,
        }
    }

    pub fn text_line(l: wit_ui::TextLine) -> ui::TextLine {
        ui::TextLine {
            x: l.x,
            y: l.y,
            size: l.size,
            alpha: l.alpha,
            spans: l
                .spans
                .into_iter()
                .map(|s| ui::TextSpan {
                    text: s.text,
                    color: s.color,
                })
                .collect(),
        }
    }

    pub fn ui_event(e: ui::UiEvent) -> wit_ui::UiEvent {
        match e {
            ui::UiEvent::Click => wit_ui::UiEvent::Click,
            ui::UiEvent::Submit(s) => wit_ui::UiEvent::Submit(s),
            ui::UiEvent::Change(s) => wit_ui::UiEvent::Change(s),
            ui::UiEvent::Toggle(b) => wit_ui::UiEvent::Toggle(b),
            ui::UiEvent::Pointer(p) => wit_ui::UiEvent::Pointer(wit_ui::PointerEvent {
                kind: match p.kind {
                    ui::PointerKind::Down => wit_ui::PointerKind::Down,
                    ui::PointerKind::Drag => wit_ui::PointerKind::Drag,
                    ui::PointerKind::Up => wit_ui::PointerKind::Up,
                },
                x: p.x,
                y: p.y,
                height: p.height,
            }),
        }
    }

    pub fn choice(c: super::host::Choice) -> ui::Choice {
        ui::Choice {
            key: c.key,
            label: c.label,
            detail: c.detail,
            icon: c.icon,
        }
    }

    pub fn completion(c: wit_ui::CompletionItem) -> ui::CompletionItem {
        use ui::CompletionKind as K;
        use wit_ui::CompletionKind as W;
        ui::CompletionItem {
            label: c.label,
            kind: match c.kind {
                W::Text => K::Text,
                W::Keyword => K::Keyword,
                W::Function => K::Function,
                W::Method => K::Method,
                W::Field => K::Field,
                W::Property => K::Property,
                W::Value => K::Value,
                W::Constant => K::Constant,
                W::Enum => K::Enum,
                W::Module => K::Module,
                W::File => K::File,
                W::Folder => K::Folder,
                W::Snippet => K::Snippet,
                W::Event => K::Event,
                W::Color => K::Color,
                W::Type => K::Type,
            },
            detail: c.detail,
            documentation: c.documentation,
            insert_text: c.insert_text,
            snippet: c.snippet,
            sort_text: c.sort_text,
        }
    }

    pub fn workspace_event(e: ui::WorkspaceEvent) -> wit_events::WorkspaceEvent {
        match e {
            ui::WorkspaceEvent::RootChanged(r) => wit_events::WorkspaceEvent::RootChanged(r),
            ui::WorkspaceEvent::FileSaved(p) => wit_events::WorkspaceEvent::FileSaved(p),
            ui::WorkspaceEvent::WindowFocused => wit_events::WorkspaceEvent::WindowFocused,
        }
    }
}

const TRAP_PREFIX: &str = "停止: ";

fn trap_message(e: wasmtime::Error) -> String {
    if let Some(trap) = e.downcast_ref::<wasmtime::Trap>() {
        match trap {
            wasmtime::Trap::Interrupt => {
                return format!("{TRAP_PREFIX}{} 秒以内に終わらなかった", CALL_TIMEOUT.as_secs());
            }
            other => return format!("{TRAP_PREFIX}{other}"),
        }
    }
    format!("{TRAP_PREFIX}{e:#}")
}

impl State {
    fn require(&self, category: &str, value: &str) -> Result<(), String> {
        if self.manifest.has(category, value) {
            Ok(())
        } else {
            Err(format!("`{category}: [{value}]` の権限がない"))
        }
    }

    fn ask<T>(&self, make: impl FnOnce(oneshot::Sender<T>) -> UiRequest) -> Result<T, String> {
        let (tx, rx) = oneshot::channel();
        self.host
            .ui
            .unbounded_send(make(tx))
            .map_err(|_| "UI が終わっている".to_string())?;
        futures::executor::block_on(rx).map_err(|_| "UI が応えなかった".to_string())
    }

    /// `location: tab` で宣言したビューか。
    fn tab_view(&self, view: &str) -> Result<(), String> {
        let ok = self
            .manifest
            .contributes
            .views
            .iter()
            .any(|v| v.id == view && v.location == crate::manifest::ViewLocation::Tab);
        if ok {
            Ok(())
        } else {
            Err(format!("`{view}` は `location: tab` のビューでない"))
        }
    }

    /// Extension が渡したパスを、ワークスペースの中の絶対パスにする。
    fn resolve(&self, path: &str) -> Result<PathBuf, String> {
        let root = self.host.root().ok_or("フォルダが開かれていない")?;
        confine(&root, path)
    }
}

/// `path` を `root` の中に閉じ込める（`..` や外への絶対パス、シンボリックリンクでの脱出を拒む）。
pub fn confine(root: &Path, path: &str) -> Result<PathBuf, String> {
    let p = Path::new(path);
    let joined = if p.is_absolute() { p.to_path_buf() } else { root.join(p) };
    let mut normal = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                if !normal.pop() {
                    return Err(format!("`{path}` はワークスペースの外"));
                }
            }
            Component::CurDir => {}
            other => normal.push(other),
        }
    }
    let root_real = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    // 存在する一番深い親を実体に直して確かめる（リンクで外に出ていないか）。
    let mut probe = normal.clone();
    let real = loop {
        if let Ok(r) = probe.canonicalize() {
            break r;
        }
        if !probe.pop() {
            break normal.clone();
        }
    };
    if !normal.starts_with(root) && !normal.starts_with(&root_real) || !real.starts_with(&root_real) {
        return Err(format!("`{path}` はワークスペースの外"));
    }
    Ok(normal)
}

/// 1回の `render` で足せる文字の行の上限。
const MAX_TEXT_LINES: usize = 4000;

impl wit_ui::Host for State {
    fn canvas_text(&mut self, canvas_key: String, lines: Vec<wit_ui::TextLine>) {
        let lines: Vec<ui::TextLine> = lines.into_iter().map(convert::text_line).collect();
        let total: usize = self.canvas_texts.values().map(Vec::len).sum();
        let room = MAX_TEXT_LINES.saturating_sub(total);
        self.canvas_texts
            .entry(canvas_key)
            .or_default()
            .extend(lines.into_iter().take(room));
    }

    fn canvas_image(&mut self, canvas_key: String, images: Vec<wit_ui::ImageDraw>) {
        let total: usize = self.canvas_images.values().map(Vec::len).sum();
        let room = MAX_IMAGES.saturating_sub(total);
        let images: Vec<ui::CanvasImage> = images
            .into_iter()
            .take(room)
            .filter_map(|i| {
                // 画面には絶対パスで渡す（ワークスペースの外は描かない）。
                let path = self.resolve(&i.path).ok()?;
                Some(ui::CanvasImage {
                    path: path.to_string_lossy().into_owned(),
                    x: i.x,
                    y: i.y,
                    width: i.width,
                    height: i.height,
                    pixelated: i.pixelated,
                    background: i.background.chars().take(64).collect(),
                    alpha: i.alpha,
                    version: i.version,
                    src: [i.src_x, i.src_y, i.src_width, i.src_height],
                })
            })
            .collect();
        self.canvas_images.entry(canvas_key).or_default().extend(images);
    }

    fn pane(&mut self, key: String, width: f32) {
        if self.panes.len() < 64 && width.is_finite() {
            self.panes.insert(key, width.clamp(80.0, 1200.0));
        }
    }

    fn form_field(&mut self, key: String, field: wit_ui::FieldSpec) {
        if self.form_fields.len() >= 512 {
            return;
        }
        self.form_fields.insert(
            key,
            ui::FormField {
                kind: match field.kind {
                    wit_ui::FieldKind::Select => ui::FieldKind::Select,
                    wit_ui::FieldKind::Checkbox => ui::FieldKind::Checkbox,
                    wit_ui::FieldKind::Cards => ui::FieldKind::Cards,
                    wit_ui::FieldKind::Radio => ui::FieldKind::Radio,
                },
                value: field.value,
                choices: field.choices.into_iter().take(500).map(convert::choice).collect(),
                disabled: field.disabled,
            },
        );
    }

    fn complete(&mut self, items: Vec<wit_ui::CompletionItem>) {
        let room = 2000usize.saturating_sub(self.query.completions.len());
        self.query
            .completions
            .extend(items.into_iter().take(room).map(convert::completion));
    }

    fn hover(&mut self, markdown: String) {
        self.query.hover = Some(markdown.chars().take(64 * 1024).collect());
    }

    fn canvas_options(&mut self, canvas_key: String, options: wit_ui::CanvasInput) {
        self.canvas_options.insert(
            canvas_key,
            ui::CanvasOptions {
                wheel: options.wheel,
                hover: options.hover,
                right_click: options.right_click,
                keys: options.keys,
                cursor: options.cursor,
            },
        );
    }
}

/// 1回の `render` で描ける画像の上限。
const MAX_IMAGES: usize = 256;
/// `read-binary` で読めるファイルの大きさ。
const MAX_BINARY: u64 = 64 << 20;
impl bindings::nucleus::extension::events::Host for State {}

impl host::Host for State {
    fn log(&mut self, level: LogLevel, message: String) {
        let id = &self.manifest.id;
        match level {
            LogLevel::Debug => log::debug!("[{id}] {message}"),
            LogLevel::Info => log::info!("[{id}] {message}"),
            LogLevel::Warn => log::warn!("[{id}] {message}"),
            LogLevel::Error => log::error!("[{id}] {message}"),
        }
    }

    fn notify(&mut self, level: NotificationLevel, message: String) {
        let level = match level {
            NotificationLevel::Info => NoticeLevel::Info,
            NotificationLevel::Warning => NoticeLevel::Warning,
            NotificationLevel::Error => NoticeLevel::Error,
        };
        let _ = self.host.ui.unbounded_send(UiRequest::Notify {
            extension: self.manifest.name.clone(),
            level,
            message,
        });
    }

    fn workspace_root(&mut self) -> Option<String> {
        self.host.root().map(|p| p.display().to_string())
    }

    fn read_file(&mut self, path: String) -> Result<String, String> {
        self.require("workspace", "fs.read")?;
        let p = self.resolve_dir(&path)?;
        std::fs::read_to_string(&p).map_err(|e| format!("`{path}`: {e}"))
    }

    fn write_file(&mut self, path: String, contents: String) -> Result<(), String> {
        self.require("workspace", "fs.write")?;
        let p = self.resolve_dir(&path)?;
        // 親のフォルダが無ければ作る（1.6.0。`p` は確かめ済みなので、その親も中にある）。
        if let Some(parent) = p.parent()
            && !parent.exists()
        {
            std::fs::create_dir_all(parent).map_err(|e| format!("`{path}`: {e}"))?;
        }
        std::fs::write(&p, contents).map_err(|e| format!("`{path}`: {e}"))
    }

    fn active_document(&mut self) -> Option<Document> {
        self.require("editor", "read").ok()?;
        let doc = self.ask(|reply| UiRequest::ActiveDocument { reply }).ok()??;
        Some(Document {
            path: doc.path,
            language: doc.language,
            text: doc.text,
        })
    }

    fn replace_active_text(&mut self, text: String) -> Result<(), String> {
        self.require("editor", "edit")?;
        self.ask(|reply| UiRequest::ReplaceActiveText { text, reply })?
    }

    fn open_file(&mut self, path: String, line: Option<u32>) -> Result<(), String> {
        let path = self.resolve(&path)?;
        if !path.is_file() {
            return Err(format!("`{}` がない", path.display()));
        }
        self.host
            .ui
            .unbounded_send(UiRequest::OpenFile { path, line })
            .map_err(|_| "UI が終わっている".to_string())
    }

    fn run_process_input(
        &mut self,
        command: String,
        args: Vec<String>,
        input: String,
    ) -> Result<ProcessOutput, String> {
        self.process(command, args, Some(input))
    }

    fn show_diff(&mut self, path: String, base: String, base_label: String) -> Result<(), String> {
        self.require("ui", "tab")?;
        let abs = self.resolve(&path)?;
        let root = self.host.root().unwrap_or_default();
        let rel = abs
            .strip_prefix(&root)
            .unwrap_or(&abs)
            .to_string_lossy()
            .replace('\\', "/");
        self.host
            .ui
            .unbounded_send(UiRequest::ShowDiff {
                extension: self.manifest.id.clone(),
                path: abs,
                rel,
                base,
                base_label,
            })
            .map_err(|_| "UI が終わっている".to_string())
    }

    fn editor_view(&mut self, editor: u32) -> Option<host::EditorState> {
        self.require("editor", "read").ok()?;
        let v = self.ask(|reply| UiRequest::EditorView { editor, reply }).ok()??;
        Some(host::EditorState {
            version: v.version,
            first_line: v.first_line,
            last_line: v.last_line,
            line_count: v.line_count,
            cursor_line: v.cursor_line,
            height: v.height,
        })
    }

    fn editor_text(&mut self, editor: u32) -> Option<String> {
        self.require("editor", "read").ok()?;
        self.ask(|reply| UiRequest::EditorText { editor, reply }).ok()?
    }

    fn editor_lines(&mut self, editor: u32, first: u32, last: u32) -> Option<Vec<Vec<host::ColoredText>>> {
        self.require("editor", "read").ok()?;
        // 一度に返す行の上限（描く分だけ頼むこと）。
        let last = last.min(first.saturating_add(2000));
        let lines = self
            .ask(|reply| UiRequest::EditorLines {
                editor,
                first,
                last,
                reply,
            })
            .ok()??;
        Some(
            lines
                .into_iter()
                .map(|l| {
                    l.into_iter()
                        .map(|(text, color)| host::ColoredText { text, color })
                        .collect()
                })
                .collect(),
        )
    }

    fn scroll_editor(&mut self, editor: u32, line: u32) {
        if self.require("editor", "read").is_ok() {
            let _ = self.host.ui.unbounded_send(UiRequest::ScrollEditor { editor, line });
        }
    }

    fn run_process(&mut self, command: String, args: Vec<String>) -> Result<ProcessOutput, String> {
        self.process(command, args, None)
    }

    fn decorate_files(&mut self, marks: Vec<host::FileMark>) {
        if self.require("ui", "tree.decorate").is_err() {
            return;
        }
        let Some(root) = self.host.root() else { return };
        let marks = marks
            .into_iter()
            .take(20_000)
            .filter_map(|m| {
                let path = confine(&root, &m.path).ok()?;
                let state = match m.state {
                    host::FileState::Modified => FileState::Modified,
                    host::FileState::Added => FileState::Added,
                    host::FileState::Untracked => FileState::Untracked,
                    host::FileState::Deleted => FileState::Deleted,
                    host::FileState::Renamed => FileState::Renamed,
                    host::FileState::Conflicted => FileState::Conflicted,
                    host::FileState::Ignored => FileState::Ignored,
                };
                Some((path, state))
            })
            .collect();
        let _ = self.host.ui.unbounded_send(UiRequest::DecorateFiles {
            extension: self.manifest.id.clone(),
            marks,
        });
    }

    fn read_binary(&mut self, path: String) -> Result<Vec<u8>, String> {
        self.require("workspace", "fs.read")?;
        let p = self.resolve_dir(&path)?;
        let len = std::fs::metadata(&p).map_err(|e| format!("`{path}`: {e}"))?.len();
        if len > MAX_BINARY {
            return Err(format!("`{path}` が大きすぎる（{} MiB まで）", MAX_BINARY >> 20));
        }
        std::fs::read(&p).map_err(|e| format!("`{path}`: {e}"))
    }

    fn open_tab(&mut self, view: String, instance: String, title: String) -> Result<(), String> {
        self.require("ui", "tab")?;
        self.tab_view(&view)?;
        self.host
            .ui
            .unbounded_send(UiRequest::OpenTab {
                extension: self.manifest.id.clone(),
                view,
                instance,
                title,
            })
            .map_err(|_| "UI が終わっている".to_string())
    }

    fn set_tab(&mut self, view: String, instance: String, title: String, dirty: bool) {
        if self.require("ui", "tab").is_err() || self.tab_view(&view).is_err() {
            return;
        }
        let _ = self.host.ui.unbounded_send(UiRequest::SetTab {
            extension: self.manifest.id.clone(),
            view,
            instance,
            title,
            dirty,
        });
    }

    fn set_status(&mut self, items: Vec<host::StatusItem>) {
        if self.require("ui", "statusbar").is_err() {
            return;
        }
        let items = items
            .into_iter()
            .take(8)
            .map(|i| ui::StatusItem {
                key: i.key,
                text: i.text.chars().take(80).collect(),
                tooltip: i.tooltip,
                icon: i.icon,
            })
            .collect();
        let _ = self.host.ui.unbounded_send(UiRequest::SetStatus {
            extension: self.manifest.id.clone(),
            items,
        });
    }

    fn copy_text(&mut self, text: String) {
        let _ = self.host.ui.unbounded_send(UiRequest::CopyText { text });
    }

    fn set_timer(&mut self, view: String, ms: u32) {
        let ms = ms.clamp(16, 60_000);
        let Ok(mut pending) = self.timers.lock() else { return };
        if !pending.insert(view.clone()) {
            return;
        }
        drop(pending);
        let (calls, timers) = (self.calls.clone(), self.timers.clone());
        let spawned = std::thread::Builder::new().name("ext-timer".into()).spawn(move || {
            std::thread::sleep(Duration::from_millis(ms as u64));
            if let Ok(mut t) = timers.lock() {
                t.remove(&view);
            }
            send_self(&calls, view, "$timer".into(), ui::UiEvent::Click);
        });
        if spawned.is_err() {
            log::warn!("タイマーのスレッドを作れなかった");
        }
    }

    fn list_dir(&mut self, path: String) -> Result<Vec<host::DirEntry>, String> {
        self.require("workspace", "fs.read")?;
        let p = self.resolve_dir(&path)?;
        let mut out: Vec<host::DirEntry> = std::fs::read_dir(&p)
            .map_err(|e| format!("`{path}`: {e}"))?
            .filter_map(Result::ok)
            .take(10_000)
            .map(|e| host::DirEntry {
                name: e.file_name().to_string_lossy().into_owned(),
                is_dir: e.file_type().map(|t| t.is_dir()).unwrap_or(false),
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn pick_folder(&mut self, view: String, key: String, title: String) {
        if self.require("ui", "dialog").is_err() {
            return;
        }
        let (tx, rx) = oneshot::channel();
        if self
            .host
            .ui
            .unbounded_send(UiRequest::PickFolder {
                extension: self.manifest.id.clone(),
                title,
                reply: tx,
            })
            .is_err()
        {
            return;
        }
        // 答えは別のスレッドで待ち、選ばれたら自分に `submit` を送る（その間も Extension は動く）。
        let (calls, granted) = (self.calls.clone(), self.granted.clone());
        let id = self.manifest.id.clone();
        let _ = std::thread::Builder::new().name("ext-pick".into()).spawn(move || {
            let Ok(Some(path)) = futures::executor::block_on(rx) else {
                return;
            };
            let p = PathBuf::from(&path);
            if !p.is_absolute() {
                return;
            }
            if let Ok(mut g) = granted.lock() {
                let real = p.canonicalize().unwrap_or_else(|_| p.clone());
                if !g.contains(&real) {
                    g.push(real);
                    // 覚えておく（次の起動でも、選び直さずに使える）。古いものから消す。
                    if g.len() > grants::MAX {
                        g.remove(0);
                    }
                    grants::save(&id, &g);
                }
            }
            send_self(&calls, view, key, ui::UiEvent::Submit(path));
        });
    }

    fn fetch(&mut self, key: String, url: String, save_to: Option<String>) {
        let calls = self.calls.clone();
        let answer = move |calls: &TimerSender, key: String, v: serde_json::Value| {
            send_self(calls, "$fetch".into(), key, ui::UiEvent::Submit(v.to_string()));
        };
        let checked = (|| -> Result<Option<PathBuf>, String> {
            let host = fetch_host(&url)?;
            self.require("network", &host)?;
            save_to
                .as_deref()
                .map(|p| {
                    self.require("workspace", "fs.write")?;
                    self.resolve_dir(p)
                })
                .transpose()
        })();
        let dest = match checked {
            Ok(d) => d,
            Err(e) => return answer(&calls, key, serde_json::json!({ "error": e })),
        };
        let _ = std::thread::Builder::new().name("ext-fetch".into()).spawn(move || {
            let v = match crate::registry::fetch(&url, 64 << 20) {
                Err(e) => serde_json::json!({ "error": e }),
                Ok(bytes) => {
                    let mut v = serde_json::json!({
                        "size": bytes.len(),
                        "sha256": crate::registry::sha256_hex(&bytes),
                    });
                    match dest {
                        Some(p) => {
                            let r = p
                                .parent()
                                .map_or(Ok(()), std::fs::create_dir_all)
                                .and_then(|_| std::fs::write(&p, &bytes));
                            if let Err(e) = r {
                                v = serde_json::json!({ "error": format!("{}: {e}", p.display()) });
                            }
                        }
                        None if bytes.len() > 8 << 20 => {
                            v = serde_json::json!({ "error": "8 MiB を超える（save-to に書く）" });
                        }
                        None => v["body"] = String::from_utf8_lossy(&bytes).into_owned().into(),
                    }
                    v
                }
            };
            answer(&calls, key, v);
        });
    }

    fn granted_folders(&mut self) -> Vec<String> {
        self.granted
            .lock()
            .map(|g| g.iter().map(|p| p.to_string_lossy().into_owned()).collect())
            .unwrap_or_default()
    }

    fn quick_pick(&mut self, key: String, placeholder: String, items: Vec<host::Choice>) {
        let items = items.into_iter().take(5000).map(convert::choice).collect();
        self.ask_pick("$quickpick", key, placeholder, items, None);
    }

    fn input_box(&mut self, key: String, placeholder: String, prompt: String) {
        self.ask_pick("$inputbox", key, placeholder, Vec::new(), Some(prompt));
    }

    fn open_folder(&mut self, path: String) -> Result<(), String> {
        self.require("ui", "dialog")?;
        let p = self.resolve_dir(&path)?;
        if !p.is_dir() {
            return Err(format!("`{path}` はフォルダでない"));
        }
        self.host
            .ui
            .unbounded_send(UiRequest::OpenFolder { path: p })
            .map_err(|_| "UI が終わっている".to_string())
    }

    fn run_in_terminal(
        &mut self,
        title: String,
        command: String,
        args: Vec<String>,
        cwd: Option<String>,
    ) -> Result<(), String> {
        self.check_command(&command)?;
        let cwd = self.task_cwd(cwd)?;
        self.host
            .ui
            .unbounded_send(UiRequest::RunInTerminal {
                extension: self.manifest.id.clone(),
                title,
                command,
                args,
                cwd,
            })
            .map_err(|_| "UI が終わっている".to_string())
    }

    fn spawn_task(
        &mut self,
        id: String,
        title: String,
        command: String,
        args: Vec<String>,
        cwd: Option<String>,
    ) -> Result<(), String> {
        self.check_command(&command)?;
        let cwd = self.task_cwd(cwd)?;
        let mut tasks = self.tasks.lock().map_err(|_| "壊れている".to_string())?;
        if tasks.contains_key(&id) {
            return Err(format!("`{id}` はもう動いている"));
        }
        use std::process::Stdio;
        let mut cmd = background::command(&command);
        cmd.args(&args)
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("GIT_TERMINAL_PROMPT", "0")
            // 色のための制御文字は出力パネルでは読めない。
            .env("CARGO_TERM_COLOR", "never")
            .env("NO_COLOR", "1");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            cmd.process_group(0);
        }
        let mut child = cmd.spawn().map_err(|e| format!("`{command}`: {e}"))?;
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let handle = TaskHandle {
            pid: child.id(),
            child: Arc::new(std::sync::Mutex::new(child)),
        };
        tasks.insert(id.clone(), handle.clone());
        drop(tasks);
        let ext = self.manifest.id.clone();
        let ui_tx = self.host.ui.clone();
        let _ = ui_tx.unbounded_send(UiRequest::TaskOutput {
            extension: ext.clone(),
            id: id.clone(),
            title: title.clone(),
            text: format!("> {command} {}\n", args.join(" ")),
            start: true,
        });
        let tail = Arc::new(std::sync::Mutex::new(String::new()));
        let reader = |pipe: Option<Box<dyn std::io::Read + Send>>| {
            let (ui_tx, ext, id, title, tail) = (ui_tx.clone(), ext.clone(), id.clone(), title.clone(), tail.clone());
            std::thread::spawn(move || {
                use std::io::BufRead as _;
                let Some(pipe) = pipe else { return };
                let mut r = std::io::BufReader::new(pipe);
                let mut buf = Vec::new();
                loop {
                    buf.clear();
                    match r.read_until(b'\n', &mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                    let text = String::from_utf8_lossy(&buf).into_owned();
                    if let Ok(mut t) = tail.lock() {
                        t.push_str(&text);
                        if t.len() > TASK_TAIL {
                            let mut cut = t.len() - TASK_TAIL;
                            while !t.is_char_boundary(cut) {
                                cut += 1;
                            }
                            t.drain(..cut);
                        }
                    }
                    let _ = ui_tx.unbounded_send(UiRequest::TaskOutput {
                        extension: ext.clone(),
                        id: id.clone(),
                        title: title.clone(),
                        text,
                        start: false,
                    });
                }
            })
        };
        let out = reader(stdout.map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
        let err = reader(stderr.map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
        let (calls, tasks) = (self.calls.clone(), self.tasks.clone());
        let _ = std::thread::Builder::new().name("ext-task".into()).spawn(move || {
            let _ = out.join();
            let _ = err.join();
            let code = handle
                .child
                .lock()
                .ok()
                .and_then(|mut c| c.wait().ok())
                .and_then(|s| s.code())
                .unwrap_or(-1);
            if let Ok(mut t) = tasks.lock() {
                t.remove(&id);
            }
            let _ = ui_tx.unbounded_send(UiRequest::TaskDone {
                extension: ext,
                id: id.clone(),
                code,
            });
            let output = tail.lock().map(|t| t.clone()).unwrap_or_default();
            let json = serde_json::json!({ "code": code, "output": output }).to_string();
            send_self(&calls, "$task".into(), id, ui::UiEvent::Submit(json));
        });
        Ok(())
    }

    fn stop_task(&mut self, id: String) {
        let handle = self.tasks.lock().ok().and_then(|t| t.get(&id).cloned());
        if let Some(h) = handle {
            h.kill();
        }
    }

    fn set_diagnostics(&mut self, path: String, items: Vec<host::Diagnostic>) {
        if self.require("editor", "diagnostics").is_err() {
            return;
        }
        let Ok(p) = self.resolve(&path) else { return };
        let items = items
            .into_iter()
            .take(2000)
            .map(|d| ui::Diagnostic {
                line: d.line,
                column: d.column,
                end_line: d.end_line.max(d.line),
                end_column: d.end_column,
                severity: match d.severity {
                    host::DiagnosticSeverity::Error => ui::Severity::Error,
                    host::DiagnosticSeverity::Warning => ui::Severity::Warning,
                    host::DiagnosticSeverity::Info => ui::Severity::Info,
                    host::DiagnosticSeverity::Hint => ui::Severity::Hint,
                },
                message: d.message.chars().take(4000).collect(),
                source: d.source,
            })
            .collect();
        let _ = self.host.ui.unbounded_send(UiRequest::SetDiagnostics {
            extension: self.manifest.id.clone(),
            path: p,
            items,
        });
    }

    fn set_annotations(&mut self, path: String, items: Vec<host::LineAnnotation>, cursor_only: bool) {
        if self.require("editor", "decorate").is_err() {
            return;
        }
        let Ok(p) = self.resolve(&path) else { return };
        let items = items
            .into_iter()
            .take(100_000)
            .map(|a| (a.line, a.text.chars().take(300).collect()))
            .collect();
        let _ = self.host.ui.unbounded_send(UiRequest::SetAnnotations {
            extension: self.manifest.id.clone(),
            path: p,
            items,
            cursor_only,
        });
    }

    fn insert_text(&mut self, text: String) -> Result<(), String> {
        self.require("editor", "edit")?;
        let (tx, rx) = oneshot::channel();
        self.host
            .ui
            .unbounded_send(UiRequest::InsertText { text, reply: tx })
            .map_err(|_| "UI が終わっている".to_string())?;
        // 答えは待たない（待つと、そのあいだ UI から Extension を呼べない）。失敗はログに出す。
        let id = self.manifest.id.clone();
        let _ = std::thread::Builder::new().name("ext-insert".into()).spawn(move || {
            if let Ok(Err(e)) = futures::executor::block_on(rx) {
                log::info!("Extension `{id}` の insert-text: {e}");
            }
        });
        Ok(())
    }

    fn set_run_configs(&mut self, items: Vec<host::Choice>, selected: String) {
        if self.require("ui", "titlebar").is_err() {
            return;
        }
        let _ = self.host.ui.unbounded_send(UiRequest::SetRunConfigs {
            extension: self.manifest.id.clone(),
            items: items.into_iter().take(100).map(convert::choice).collect(),
            selected,
        });
    }

    fn get_setting(&mut self, key: String) -> Option<String> {
        let decl = self.manifest.contributes.settings.iter().find(|s| s.key == key)?;
        let value = self
            .host
            .setting(&self.manifest.id, &key)
            .filter(|v| decl.accepts(v))
            .unwrap_or_else(|| decl.default.clone());
        serde_json::to_string(&value).ok()
    }
}

/// `spawn-task` が `$task` に渡す出力の長さ。
const TASK_TAIL: usize = 64 * 1024;

/// 自分（Extension のスレッド）に UI のイベントを送る。
/// `fetch` の URL のホスト名（`https://` だけ、ユーザー名やポートは付けない）。
fn fetch_host(url: &str) -> Result<String, String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("`{url}`: https:// の URL だけ取れる"))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.is_empty() || host.contains(['@', ':']) {
        return Err(format!("`{url}`: ホスト名だけを書く（ユーザー名・ポートは不可）"));
    }
    Ok(host.to_ascii_lowercase())
}

fn send_self(calls: &TimerSender, view: String, key: String, event: ui::UiEvent) {
    let sender = calls.lock().ok().and_then(|c| c.clone());
    if let Some(sender) = sender {
        let (reply, _) = oneshot::channel();
        let _ = sender.send(Call::UiEvent {
            view,
            key,
            event,
            reply,
        });
    }
}

impl State {
    /// 候補から選ぶ・文字を打ってもらう画面を出し、答えを `view` の `key` で返す（`ui: [dialog]`）。
    fn ask_pick(
        &mut self,
        view: &str,
        key: String,
        placeholder: String,
        items: Vec<ui::Choice>,
        input: Option<String>,
    ) {
        if self.require("ui", "dialog").is_err() {
            return;
        }
        let (tx, rx) = oneshot::channel();
        if self
            .host
            .ui
            .unbounded_send(UiRequest::QuickPick {
                extension: self.manifest.id.clone(),
                placeholder,
                items,
                input,
                reply: tx,
            })
            .is_err()
        {
            return;
        }
        let calls = self.calls.clone();
        let view = view.to_string();
        let _ = std::thread::Builder::new().name("ext-pick".into()).spawn(move || {
            if let Ok(Some(choice)) = futures::executor::block_on(rx) {
                send_self(&calls, view, key, ui::UiEvent::Submit(choice));
            }
        });
    }

    fn check_command(&self, command: &str) -> Result<(), String> {
        if command.contains('/') || command.contains('\\') {
            return Err("コマンドは名前で指定する（パス不可）".into());
        }
        self.require("process", command)
    }

    /// フォルダのパス: ワークスペースの中か、`pick-folder` で選ばれたフォルダの中。
    fn resolve_dir(&self, path: &str) -> Result<PathBuf, String> {
        if let Ok(p) = self.resolve(path) {
            return Ok(p);
        }
        let p = Path::new(path);
        if p.is_absolute() {
            let granted = self.granted.lock().map(|g| g.clone()).unwrap_or_default();
            for g in granted {
                if let Ok(inside) = confine(&g, path) {
                    return Ok(inside);
                }
            }
        }
        Err(format!(
            "`{path}` はワークスペースの外（`pick-folder` で選ばれたフォルダでもない）"
        ))
    }

    /// コマンドを動かすフォルダ（省くとワークスペース）。
    fn task_cwd(&self, cwd: Option<String>) -> Result<PathBuf, String> {
        let p = match cwd {
            Some(c) => self.resolve_dir(&c)?,
            None => self.host.root().ok_or("フォルダが開かれていない")?,
        };
        if !p.is_dir() {
            return Err(format!("`{}` はフォルダでない", p.display()));
        }
        Ok(p)
    }

    fn process(&mut self, command: String, args: Vec<String>, input: Option<String>) -> Result<ProcessOutput, String> {
        if command.contains('/') || command.contains('\\') {
            return Err("コマンドは名前で指定する（パス不可）".into());
        }
        self.require("process", &command)?;
        if crate::is_restricted() {
            return Err("制限モードのため、コマンドは動かせない（ワークスペースを信頼すると動く）".into());
        }
        use std::process::Stdio;
        let mut cmd = background::command(&command);
        cmd.args(&args)
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(root) = self.host.root() {
            cmd.current_dir(root);
        }
        cmd.env("GIT_TERMINAL_PROMPT", "0");
        let mut child = cmd.spawn().map_err(|e| format!("`{command}`: {e}"))?;
        // 出力の読み取りと詰まらないように、書き込みは別のスレッドで行う。
        let writer = match (input, child.stdin.take()) {
            (Some(input), Some(mut stdin)) => Some(std::thread::spawn(move || {
                use std::io::Write as _;
                let _ = stdin.write_all(input.as_bytes());
            })),
            _ => None,
        };
        let out = child.wait_with_output().map_err(|e| format!("`{command}`: {e}"))?;
        if let Some(w) = writer {
            let _ = w.join();
        }
        let text = |b: &[u8]| String::from_utf8_lossy(&b[..b.len().min(PROCESS_OUTPUT_LIMIT)]).into_owned();
        Ok(ProcessOutput {
            status: out.status.code().unwrap_or(-1),
            stdout: text(&out.stdout),
            stderr: text(&out.stderr),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(children: Vec<u32>) -> ui::Node {
        ui::Node {
            kind: ui::Kind::Divider,
            children,
        }
    }

    #[test]
    fn fetch_takes_https_hosts_only() {
        assert_eq!(fetch_host("https://API.github.com/repos/x").unwrap(), "api.github.com");
        assert_eq!(fetch_host("https://github.com").unwrap(), "github.com");
        assert!(fetch_host("http://github.com/x").is_err());
        assert!(fetch_host("https://user@github.com/x").is_err());
        assert!(fetch_host("https://github.com:8443/x").is_err());
        assert!(fetch_host("https:///x").is_err());
    }

    #[test]
    fn trees_must_be_well_formed() {
        assert!(validate_tree(&[node(vec![1, 2]), node(vec![]), node(vec![])]).is_ok());
        assert!(validate_tree(&[]).is_err());
        // 範囲外・自分より前・2つの親
        assert!(validate_tree(&[node(vec![3])]).is_err());
        assert!(validate_tree(&[node(vec![1]), node(vec![0])]).is_err());
        assert!(validate_tree(&[node(vec![1, 2]), node(vec![2]), node(vec![])]).is_err());
    }

    #[test]
    fn paths_are_confined_to_the_workspace() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        assert_eq!(confine(root, "src/a.rs").unwrap(), root.join("src/a.rs"));
        assert_eq!(confine(root, "./src/../b.txt").unwrap(), root.join("b.txt"));
        assert!(confine(root, "../outside").is_err());
        assert!(confine(root, "/etc/passwd").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", root.join("link")).unwrap();
            assert!(confine(root, "link/passwd").is_err());
        }
    }
}

/// `pick-folder` で利用者が選んだフォルダを、Extension ごとに覚えておく（`<データ>/nucleus/extension-grants/<id>.json`）。
/// Extension を消すと一緒に消す（[`grants::forget`]）。
pub mod grants {
    use std::path::{Path, PathBuf};

    /// 1 つの Extension が覚えておけるフォルダの数。
    pub const MAX: usize = 32;

    fn file(id: &str) -> Option<PathBuf> {
        if id.is_empty() || id.contains(['/', '\\']) || id.starts_with('.') {
            return None;
        }
        Some(
            dirs::data_dir()?
                .join("nucleus")
                .join("extension-grants")
                .join(format!("{id}.json")),
        )
    }

    /// 覚えているフォルダ（まだあるものだけ）。
    pub fn load(id: &str) -> Vec<PathBuf> {
        file(id).map(|f| read(&f)).unwrap_or_default()
    }

    pub(crate) fn read(f: &Path) -> Vec<PathBuf> {
        let Ok(text) = std::fs::read_to_string(f) else {
            return Vec::new();
        };
        let list: Vec<PathBuf> = serde_json::from_str(&text).unwrap_or_default();
        list.into_iter()
            .filter(|p| p.is_absolute() && p.is_dir())
            .take(MAX)
            .collect()
    }

    pub fn save(id: &str, list: &[PathBuf]) {
        let Some(f) = file(id) else { return };
        write(&f, list);
    }

    pub(crate) fn write(f: &Path, list: &[PathBuf]) {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(list) {
            let _ = std::fs::write(f, text);
        }
    }

    /// Extension を消したとき、覚えていたフォルダも忘れる。
    pub fn forget(id: &str) {
        if let Some(f) = file(id) {
            let _ = std::fs::remove_file(f);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn remembers_existing_folders_only() {
            let d = tempfile::tempdir().unwrap();
            let f = d.path().join("x.json");
            let gone = d.path().join("gone");
            write(&f, &[d.path().to_path_buf(), gone]);
            assert_eq!(read(&f), vec![d.path().to_path_buf()]);
            assert!(file("../x").is_none());
        }
    }
}
