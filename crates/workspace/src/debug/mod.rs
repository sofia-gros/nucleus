//! デバッグ（DAP）。どのアダプターをどう起動するかは拡張機能の `contributes.debuggers` が宣言し、
//! 起動・ブレークポイント・止まった場所の表示・ステップ実行は Core が受け持つ。
//! アダプターはホストで動かす（言語サーバーと同じ通り道）。

pub(crate) mod launch;
pub(crate) mod panel;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use extension_host::manifest::DebuggerContribution;
use futures::StreamExt as _;
use gpui_kit::{
    Context, Entity, Task, WeakEntity, Window, actions,
    component::{WindowExt as _, notification::Notification},
};
use i18n::Translate as _;
use remote::RemoteExt as _;
use serde_json::{Value, json};

use crate::Workspace;
use launch::LaunchConfig;
use panel::{BreakpointRow, Command, DebugPanelEvent, FrameRow, Status, VarRow};

actions!(
    debug,
    [
        /// 始める。止まっていれば続ける（F5）。
        StartOrContinue,
        StopDebugging,
        RestartDebugging,
        PauseDebugging,
        StepOver,
        StepInto,
        StepOut,
        ToggleBreakpoint,
    ]
);

/// 出力パネルのチャンネル（デバッグコンソール）。
const CHANNEL: &str = "debug";

/// デバッグの状態（ブレークポイントは動かしていないあいだも持つ）。
#[derive(Default)]
pub(crate) struct Debug {
    /// ファイル → 行（0 から数える） → アダプターが確かめたか。
    breakpoints: BTreeMap<PathBuf, BTreeMap<usize, bool>>,
    running: Option<Running>,
    /// 最後に始めた構成（やり直しに使う）。
    last: Option<Launch>,
    /// 止まっている行（ファイルと 0 から数えた行）。
    exec: Option<(PathBuf, usize)>,
    /// 始めるたびに増やす。前のセッションの遅れた知らせを捨てるため。
    generation: u64,
    /// 止まるたび・フレームを選ぶたびに増やす。前の問い合わせの答えを捨てるため。
    view_seq: u64,
}

struct Running {
    session: Arc<dap::Session>,
    /// 止まっているスレッド（無ければ最初のもの）。
    thread: Option<i64>,
    frames: Vec<dap::StackFrame>,
    _events: Task<()>,
}

#[derive(Clone)]
struct Launch {
    config: LaunchConfig,
    debugger: DebuggerContribution,
    root: PathBuf,
}

pub(crate) fn key_bindings(context: &str) -> Vec<gpui_kit::KeyBinding> {
    use gpui_kit::KeyBinding;
    let c = Some(context);
    vec![
        KeyBinding::new("f5", StartOrContinue, c),
        KeyBinding::new("shift-f5", StopDebugging, c),
        KeyBinding::new("ctrl-shift-f5", RestartDebugging, c),
        KeyBinding::new("f6", PauseDebugging, c),
        KeyBinding::new("f9", ToggleBreakpoint, c),
        KeyBinding::new("f10", StepOver, c),
        KeyBinding::new("f11", StepInto, c),
        KeyBinding::new("shift-f11", StepOut, c),
    ]
}

/// デバッガーの拡張機能が入っているか。
pub(crate) fn has_debuggers(cx: &gpui_kit::App) -> bool {
    extension_host::ExtensionStore::get(cx).is_some_and(|s| s.debuggers().next().is_some())
}

impl Workspace {
    pub(crate) fn on_debug_panel_event(&mut self, e: &DebugPanelEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            DebugPanelEvent::Command(c) => self.debug_command(*c, window, cx),
            DebugPanelEvent::SelectFrame(i) => self.select_frame(*i, window, cx),
            DebugPanelEvent::ToggleVariable(i) => self.toggle_variable(*i, cx),
            DebugPanelEvent::OpenBreakpoint(path, line) => {
                let pos = lsp_types::Position::new(*line as u32, 0);
                self.open_file_at(path.clone(), Some(pos), window, cx);
            }
            DebugPanelEvent::RemoveBreakpoint(path, line) => self.toggle_breakpoint_at(path.clone(), *line, cx),
            DebugPanelEvent::Evaluate(text) => self.evaluate(text.clone(), window, cx),
        }
    }

    pub(crate) fn debug_command(&mut self, c: Command, window: &mut Window, cx: &mut Context<Self>) {
        let status = self.debug_panel.read(cx).status.clone();
        match c {
            Command::Start => {
                if status == Status::Idle {
                    self.start_debugging(window, cx);
                }
            }
            Command::Continue => {
                if status == Status::Idle {
                    self.start_debugging(window, cx);
                } else if matches!(status, Status::Stopped(_)) {
                    self.resume("continue", cx);
                }
            }
            Command::StepOver if matches!(status, Status::Stopped(_)) => self.resume("next", cx),
            Command::StepIn if matches!(status, Status::Stopped(_)) => self.resume("stepIn", cx),
            Command::StepOut if matches!(status, Status::Stopped(_)) => self.resume("stepOut", cx),
            Command::Pause if status == Status::Running => self.pause(cx),
            Command::Stop if status != Status::Idle => self.stop_debugging(false, window, cx),
            Command::Restart if status != Status::Idle => self.stop_debugging(true, window, cx),
            _ => {}
        }
    }

    /// デバッグのパネルを前に出す。
    fn show_debug_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (_, secondary) = crate::side_bars(cx);
        if !self.dock_area.read(cx).is_dock_open(secondary) {
            self.toggle(secondary, window, cx);
        }
        let id = gpui_kit::component::dock::PanelId::from(self.debug_panel.entity_id());
        self.dock_area.update(cx, |a, cx| a.select_panel(id, window, cx));
    }

    fn debug_root(&self, cx: &Context<Self>) -> Option<PathBuf> {
        self.project.read(cx).root().or_else(|| {
            let e = self.active_editor(cx)?;
            e.read(cx).path().parent().map(Path::to_path_buf)
        })
    }

    /// 起動構成を集めて（launch.json か、開いているファイルの言語のデバッガーの構成）、1 つ選んで始める。
    pub(crate) fn start_debugging(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.require_trust(window, cx) {
            return;
        }
        if !has_debuggers(cx) {
            window.push_notification(Notification::info(cx.t("core.debug.no-debugger")), cx);
            return;
        }
        let Some(root) = self.debug_root(cx) else {
            window.push_notification(Notification::info(cx.t("core.debug.no-config")), cx);
            return;
        };
        let client = cx.remote();
        let files: Vec<PathBuf> = launch::LAUNCH_FILES.iter().map(|f| root.join(f)).collect();
        cx.spawn_in(window, async move |this, cx| {
            let mut found = None;
            for f in files {
                if let Ok(bytes) = client.read_file(&f, 1 << 20).await {
                    found = Some((f, String::from_utf8_lossy(&bytes).into_owned()));
                    break;
                }
            }
            this.update_in(cx, |this, window, cx| this.choose_config(root, found, window, cx))
                .ok();
        })
        .detach();
    }

    fn choose_config(
        &mut self,
        root: PathBuf,
        launch_json: Option<(PathBuf, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = extension_host::ExtensionStore::get(cx) else {
            return;
        };
        let raw = match launch_json {
            Some((path, text)) => match launch::parse_launch_json(&text) {
                Ok(raw) => raw,
                Err(e) => {
                    let msg = cx.t_args(
                        "core.debug.launch-json-error",
                        &[("file", path.display().to_string().into()), ("error", e.into())],
                    );
                    window.push_notification(Notification::error(msg), cx);
                    return;
                }
            },
            None => {
                let language = self.active_editor(cx).map(|e| e.read(cx).language().to_string());
                launch::defaults_for(store.debuggers(), language.as_deref())
            }
        };
        let known = |k: &str| store.debuggers().any(|d| d.kind == k);
        let configs: Vec<LaunchConfig> = raw.iter().filter_map(|r| launch::to_config(r, &known)).collect();
        match configs.len() {
            0 => window.push_notification(Notification::info(cx.t("core.debug.no-config")), cx),
            1 => {
                let c = configs.into_iter().next().expect("1 つある");
                self.launch(root, c, window, cx);
            }
            _ => {
                let (tx, rx) = futures::channel::oneshot::channel();
                let items = configs
                    .iter()
                    .enumerate()
                    .map(|(i, c)| extension_host::ui::Choice {
                        key: i.to_string(),
                        label: c.name.clone(),
                        detail: Some(c.kind.clone()),
                        icon: None,
                    })
                    .collect();
                let pick = crate::palette::Pick {
                    items,
                    placeholder: cx.t("core.debug.choose-config").to_string(),
                    input: None,
                    reply: Some(tx),
                };
                self.open_pick(pick, window, cx);
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Some(key)) = rx.await else {
                        return;
                    };
                    let Some(c) = key.parse::<usize>().ok().and_then(|i| configs.get(i).cloned()) else {
                        return;
                    };
                    this.update_in(cx, |this, window, cx| this.launch(root, c, window, cx))
                        .ok();
                })
                .detach();
            }
        }
    }

    fn launch(&mut self, root: PathBuf, config: LaunchConfig, window: &mut Window, cx: &mut Context<Self>) {
        let Some(debugger) = extension_host::ExtensionStore::get(cx)
            .and_then(|s| s.debuggers().find(|d| d.kind == config.kind).cloned())
        else {
            return;
        };
        self.run_launch(Launch { config, debugger, root }, window, cx);
    }

    fn run_launch(&mut self, l: Launch, window: &mut Window, cx: &mut Context<Self>) {
        let file = self.active_editor(cx).map(|e| e.read(cx).path().to_path_buf());
        let vars = launch::variables(&l.root, file.as_deref());
        let body = launch::substitute(&l.config.body, &vars, &|k| std::env::var(k).ok());
        self.debug.last = Some(l.clone());
        self.debug.generation += 1;
        let generation = self.debug.generation;
        let name = l.config.name.clone();
        self.debug_panel.update(cx, |p, cx| {
            p.status = Status::Starting;
            p.name = Some(name.clone());
            p.clear_stopped(cx);
        });
        let title = cx.t_args("core.debug.console-title", &[("name", name.clone().into())]);
        self.output.update(cx, |o, cx| o.append(CHANNEL, &title, "", true, cx));
        self.show_debug_panel(window, cx);

        let client = cx.remote();
        let executor = cx.background_executor().clone();
        let adapter = dap::AdapterConfig {
            kind: l.debugger.kind.clone(),
            command: l.debugger.command.clone(),
            args: l.debugger.args.clone(),
        };
        let breakpoints = self.breakpoint_lines();
        let request = l.config.request.clone();
        let root = l.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (tx, mut rx) = futures::channel::mpsc::unbounded::<dap::Event>();
            let connect = async {
                let id = client
                    .lsp_start(adapter.command.clone(), adapter.args.clone(), &root)
                    .await
                    .map_err(|e| anyhow::anyhow!(e.message))?;
                let incoming = client
                    .subscribe_where(move |e| {
                        matches!(e, remote::Event::LspMessage { id: i, .. } | remote::Event::LspExited { id: i } if *i == id)
                    })
                    .take_while(|e| futures::future::ready(!matches!(e, remote::Event::LspExited { .. })))
                    .filter_map(|e| {
                        futures::future::ready(match e {
                            remote::Event::LspMessage { body, .. } => Some(body),
                            _ => None,
                        })
                    })
                    .boxed();
                let (send_client, stop_client) = (client.clone(), client.clone());
                let link = dap::Link {
                    send: Box::new(move |body| send_client.send(remote::Request::LspSend { id, body })),
                    incoming,
                    stop: Box::new(move || stop_client.send(remote::Request::LspStop { id })),
                };
                let spawn: dap::Spawn = Box::new(move |fut| executor.spawn(fut).detach());
                dap::Session::connect(adapter, link, tx, spawn).await
            };
            let session = match connect.await {
                Ok(s) => Arc::new(s),
                Err(e) => {
                    this.update_in(cx, |this, window, cx| this.debug_failed(generation, e.to_string(), window, cx))
                        .ok();
                    return;
                }
            };
            // アダプターからの知らせを受け取り続ける。
            let events = cx.spawn({
                let this = this.clone();
                async move |cx| {
                    while let Some(e) = rx.next().await {
                        let done = matches!(e.event.as_str(), "terminated" | "adapterExited");
                        let ok = this.update_in(cx, |this, window, cx| this.debug_event(generation, e, window, cx));
                        if ok.is_err() || done {
                            break;
                        }
                    }
                }
            });
            let ok = this.update(cx, |this, _| {
                if this.debug.generation != generation {
                    session.kill();
                    return false;
                }
                this.debug.running = Some(Running {
                    session: session.clone(),
                    thread: None,
                    frames: Vec::new(),
                    _events: events,
                });
                true
            });
            if !matches!(ok, Ok(true)) {
                return;
            }
            match session.start(&request, body, breakpoints).await {
                Ok(verified) => {
                    this.update(cx, |this, cx| {
                        this.apply_verified(verified);
                        this.refresh_breakpoint_marks(cx);
                        this.debug_panel.update(cx, |p, cx| {
                            if p.status == Status::Starting {
                                p.status = Status::Running;
                                cx.notify();
                            }
                        });
                    })
                    .ok();
                }
                Err(e) => {
                    this.update_in(cx, |this, window, cx| this.debug_failed(generation, e.to_string(), window, cx))
                        .ok();
                }
            }
        })
        .detach();
    }

    fn debug_failed(&mut self, generation: u64, error: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.debug.generation != generation {
            return;
        }
        let msg = cx.t_args("core.debug.failed", &[("error", error.clone().into())]);
        window.push_notification(Notification::error(msg), cx);
        self.output
            .update(cx, |o, cx| o.append(CHANNEL, "", &format!("{error}\n"), false, cx));
        self.end_session(cx);
    }

    /// ブレークポイント（アダプターへ渡す形: ファイルと 1 から数えた行）。
    fn breakpoint_lines(&self) -> Vec<(String, Vec<i64>)> {
        self.debug
            .breakpoints
            .iter()
            .filter(|(_, lines)| !lines.is_empty())
            .map(|(p, lines)| {
                (
                    p.to_string_lossy().into_owned(),
                    lines.keys().map(|l| *l as i64 + 1).collect(),
                )
            })
            .collect()
    }

    fn apply_verified(&mut self, verified: Vec<(String, Vec<dap::Breakpoint>)>) {
        for (path, bps) in verified {
            let Some(lines) = self.debug.breakpoints.get_mut(Path::new(&path)) else {
                continue;
            };
            // 答えは送った順に並ぶ。
            for ((_, v), bp) in lines.iter_mut().zip(bps) {
                *v = bp.verified;
            }
        }
    }

    fn debug_event(&mut self, generation: u64, e: dap::Event, window: &mut Window, cx: &mut Context<Self>) {
        if self.debug.generation != generation {
            return;
        }
        match e.event.as_str() {
            "output" => {
                let category = e.body.get("category").and_then(Value::as_str).unwrap_or("console");
                if category == "telemetry" {
                    return;
                }
                let text = e.body.get("output").and_then(Value::as_str).unwrap_or_default();
                self.output.update(cx, |o, cx| o.append(CHANNEL, "", text, false, cx));
            }
            "stopped" => {
                let reason = e
                    .body
                    .get("description")
                    .or_else(|| e.body.get("reason"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let thread = e.body.get("threadId").and_then(Value::as_i64);
                self.debug_panel.update(cx, |p, cx| {
                    p.status = Status::Stopped(reason);
                    cx.notify();
                });
                self.load_stack(thread, window, cx);
            }
            "continued" => self.mark_running(cx),
            "terminated" | "exited" | "adapterExited" => {
                if let Some(code) = e.body.get("exitCode").and_then(Value::as_i64) {
                    let line = cx.t_args("core.debug.exited", &[("code", code.into())]);
                    self.output
                        .update(cx, |o, cx| o.append(CHANNEL, "", &format!("{line}\n"), false, cx));
                }
                if e.event != "exited" {
                    self.end_session(cx);
                }
            }
            _ => {}
        }
    }

    fn mark_running(&mut self, cx: &mut Context<Self>) {
        self.debug.view_seq += 1;
        if let Some(r) = self.debug.running.as_mut() {
            r.frames.clear();
        }
        self.debug_panel.update(cx, |p, cx| {
            if p.status != Status::Idle {
                p.status = Status::Running;
            }
            p.clear_stopped(cx);
        });
        self.set_exec_line(None, cx);
    }

    /// 止まったスレッドのコールスタックを読み、いちばん上のフレームを選ぶ。
    fn load_stack(&mut self, thread: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.debug.running.as_ref() else {
            return;
        };
        self.debug.view_seq += 1;
        let seq = self.debug.view_seq;
        let session = r.session.clone();
        let root = self.project.read(cx).root();
        cx.spawn_in(window, async move |this, cx| {
            let thread = match thread {
                Some(t) => t,
                None => {
                    let body = session.request("threads", Value::Null).await.unwrap_or_default();
                    match dap::items::<dap::Thread>(&body, "threads").first() {
                        Some(t) => t.id,
                        None => return,
                    }
                }
            };
            let body = session
                .request(
                    "stackTrace",
                    json!({ "threadId": thread, "startFrame": 0, "levels": 100 }),
                )
                .await
                .unwrap_or_default();
            let frames: Vec<dap::StackFrame> = dap::items(&body, "stackFrames");
            this.update_in(cx, |this, window, cx| {
                if this.debug.view_seq != seq {
                    return;
                }
                let rows = frames.iter().map(|f| frame_row(f, root.as_deref())).collect();
                if let Some(r) = this.debug.running.as_mut() {
                    r.thread = Some(thread);
                    r.frames = frames;
                }
                this.debug_panel.update(cx, |p, cx| {
                    p.frames = rows;
                    cx.notify();
                });
                // ソースのある最初のフレームを選ぶ（ライブラリの中で止まったときなど）。
                let first = this
                    .debug
                    .running
                    .as_ref()
                    .and_then(|r| r.frames.iter().position(|f| frame_path(f).is_some()))
                    .unwrap_or(0);
                this.select_frame(first, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn select_frame(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.debug.running.as_ref() else {
            return;
        };
        let Some(frame) = r.frames.get(index).cloned() else {
            return;
        };
        let session = r.session.clone();
        self.debug.view_seq += 1;
        let seq = self.debug.view_seq;
        self.debug_panel.update(cx, |p, cx| {
            p.selected_frame = index;
            p.variables.clear();
            cx.notify();
        });
        if let Some(path) = frame_path(&frame) {
            let line = (frame.line.max(1) - 1) as usize;
            let pos = lsp_types::Position::new(line as u32, (frame.column.max(1) - 1) as u32);
            self.set_exec_line(Some((path.clone(), line)), cx);
            self.open_file_at(path, Some(pos), window, cx);
        } else {
            self.set_exec_line(None, cx);
        }
        cx.spawn(async move |this, cx| {
            let body = session
                .request("scopes", json!({ "frameId": frame.id }))
                .await
                .unwrap_or_default();
            let scopes: Vec<dap::Scope> = dap::items(&body, "scopes");
            // 最初の重くないスコープ（ふつうは Locals）は開いておく。
            let open = scopes.iter().position(|s| !s.expensive);
            let mut children = Vec::new();
            if let Some(i) = open {
                children = variables(&session, scopes[i].variables_reference, 1).await;
            }
            this.update(cx, |this, cx| {
                if this.debug.view_seq != seq {
                    return;
                }
                let mut rows = Vec::new();
                for (i, s) in scopes.into_iter().enumerate() {
                    rows.push(VarRow {
                        depth: 0,
                        name: s.name,
                        value: String::new(),
                        reference: s.variables_reference,
                        expanded: Some(i) == open,
                        scope: true,
                    });
                    if Some(i) == open {
                        rows.append(&mut children);
                    }
                }
                this.debug_panel.update(cx, |p, cx| {
                    p.variables = rows;
                    cx.notify();
                });
            })
            .ok();
        })
        .detach();
    }

    fn toggle_variable(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.debug_panel.read(cx).variables.get(index).cloned() else {
            return;
        };
        if row.reference <= 0 {
            return;
        }
        if row.expanded {
            self.debug_panel.update(cx, |p, cx| {
                let end = p.variables[index + 1..]
                    .iter()
                    .position(|v| v.depth <= row.depth)
                    .map_or(p.variables.len(), |n| index + 1 + n);
                p.variables.drain(index + 1..end);
                p.variables[index].expanded = false;
                cx.notify();
            });
            return;
        }
        let Some(session) = self.debug.running.as_ref().map(|r| r.session.clone()) else {
            return;
        };
        let seq = self.debug.view_seq;
        cx.spawn(async move |this, cx| {
            let children = variables(&session, row.reference, row.depth + 1).await;
            this.update(cx, |this, cx| {
                if this.debug.view_seq != seq {
                    return;
                }
                this.debug_panel.update(cx, |p, cx| {
                    // 待つあいだに並びが変わっていたら入れない。
                    if p.variables.get(index) != Some(&row) {
                        return;
                    }
                    p.variables[index].expanded = true;
                    p.variables.splice(index + 1..index + 1, children);
                    cx.notify();
                });
            })
            .ok();
        })
        .detach();
    }

    /// 続ける・ステップ実行（`continue`・`next`・`stepIn`・`stepOut`）。
    fn resume(&mut self, command: &'static str, cx: &mut Context<Self>) {
        let Some(r) = self.debug.running.as_ref() else {
            return;
        };
        let Some(thread) = r.thread else {
            return;
        };
        let request = r.session.request(command, json!({ "threadId": thread }));
        self.mark_running(cx);
        cx.spawn(async move |_, _| {
            if let Err(e) = request.await {
                log::warn!("デバッグ: {command} に失敗: {e}");
            }
        })
        .detach();
    }

    fn pause(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.debug.running.as_ref() else {
            return;
        };
        let session = r.session.clone();
        let thread = r.thread;
        cx.spawn(async move |_, _| {
            let thread = match thread {
                Some(t) => t,
                None => {
                    let body = session.request("threads", Value::Null).await.unwrap_or_default();
                    match dap::items::<dap::Thread>(&body, "threads").first() {
                        Some(t) => t.id,
                        None => return,
                    }
                }
            };
            if let Err(e) = session.request("pause", json!({ "threadId": thread })).await {
                log::warn!("デバッグ: pause に失敗: {e}");
            }
        })
        .detach();
    }

    /// 止める（`restart` なら、同じ構成でもう一度始める）。
    fn stop_debugging(&mut self, restart: bool, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.debug.last.clone();
        let session = self.debug.running.as_ref().map(|r| r.session.clone());
        self.end_session(cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(session) = session {
                let disconnect = session.request("disconnect", json!({ "terminateDebuggee": true }));
                let timeout = cx.background_executor().timer(Duration::from_secs(2));
                futures::future::select(Box::pin(disconnect), Box::pin(timeout)).await;
                session.kill();
            }
            if restart && let Some(l) = last {
                this.update_in(cx, |this, window, cx| this.run_launch(l, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn end_session(&mut self, cx: &mut Context<Self>) {
        self.debug.generation += 1;
        self.debug.view_seq += 1;
        if self.debug.running.take().is_some() {
            self.output.update(cx, |o, cx| o.finish(CHANNEL, 0, cx));
        }
        // 確かめたかどうかは、次に始めるまで分からない。
        for lines in self.debug.breakpoints.values_mut() {
            for v in lines.values_mut() {
                *v = true;
            }
        }
        self.debug_panel.update(cx, |p, cx| {
            p.status = Status::Idle;
            p.clear_stopped(cx);
        });
        self.set_exec_line(None, cx);
        self.refresh_breakpoint_marks(cx);
    }

    fn evaluate(&mut self, expression: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.debug.running.as_ref() else {
            return;
        };
        let selected = self.debug_panel.read(cx).selected_frame;
        let frame = r.frames.get(selected).map(|f| f.id);
        let request = r.session.request(
            "evaluate",
            json!({ "expression": expression, "frameId": frame, "context": "repl" }),
        );
        self.output.update(cx, |o, cx| {
            o.append(CHANNEL, "", &format!("> {expression}\n"), false, cx)
        });
        self.show_output(window, cx);
        cx.spawn(async move |this, cx| {
            let line = match request.await {
                Ok(body) => body
                    .get("result")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                Err(e) => e.to_string(),
            };
            this.update(cx, |this, cx| {
                this.output
                    .update(cx, |o, cx| o.append(CHANNEL, "", &format!("{line}\n"), false, cx));
            })
            .ok();
        })
        .detach();
    }

    /// 止まっている行の色を付け直す（前のファイルからは消す）。
    fn set_exec_line(&mut self, exec: Option<(PathBuf, usize)>, cx: &mut Context<Self>) {
        if let Some((old, _)) = self.debug.exec.take()
            && let Some(e) = self.editors.get(&old).and_then(WeakEntity::upgrade)
        {
            e.update(cx, |e, cx| e.set_execution_line(None, cx));
        }
        if let Some((path, line)) = &exec
            && let Some(e) = self.editors.get(path).and_then(WeakEntity::upgrade)
        {
            e.update(cx, |e, cx| e.set_execution_line(Some(*line), cx));
        }
        self.debug.exec = exec;
    }

    /// エディタを開いたとき: ブレークポイントの列と印、止まっている行を付ける。
    pub(crate) fn attach_debug_marks(&mut self, editor: &Entity<editor::EditorPanel>, cx: &mut Context<Self>) {
        let on = has_debuggers(cx);
        let path = editor.read(cx).path().to_path_buf();
        let marks = self.marks_for(&path);
        let exec = self.debug.exec.as_ref().filter(|(p, _)| *p == path).map(|(_, l)| *l);
        editor.update(cx, |e, cx| {
            e.set_breakpoint_gutter(on, cx);
            e.set_breakpoint_marks(marks, cx);
            if exec.is_some() {
                e.set_execution_line(exec, cx);
            }
        });
    }

    fn marks_for(&self, path: &Path) -> Vec<(usize, bool)> {
        self.debug
            .breakpoints
            .get(path)
            .map(|l| l.iter().map(|(l, v)| (*l, *v)).collect())
            .unwrap_or_default()
    }

    /// 開いているすべてのエディタとパネルのブレークポイントを描き直す。
    pub(crate) fn refresh_breakpoint_marks(&mut self, cx: &mut Context<Self>) {
        let on = has_debuggers(cx);
        let editors: Vec<_> = self.editors.values().filter_map(WeakEntity::upgrade).collect();
        for e in editors {
            let marks = self.marks_for(e.read(cx).path());
            e.update(cx, |e, cx| {
                e.set_breakpoint_gutter(on, cx);
                e.set_breakpoint_marks(marks, cx);
            });
        }
        let rows = self
            .debug
            .breakpoints
            .iter()
            .flat_map(|(p, lines)| {
                lines.iter().map(|(l, v)| BreakpointRow {
                    path: p.clone(),
                    line: *l,
                    verified: *v,
                })
            })
            .collect();
        self.debug_panel.update(cx, |p, cx| {
            p.breakpoints = rows;
            p.available = on;
            cx.notify();
        });
    }

    /// F9: カーソルのある行のブレークポイントを置く・外す。
    pub(crate) fn toggle_breakpoint_at_cursor(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.active_editor(cx) else {
            return;
        };
        let (path, line) = {
            let e = e.read(cx);
            (e.path().to_path_buf(), e.cursor(cx).line as usize)
        };
        self.toggle_breakpoint_at(path, line, cx);
    }

    pub(crate) fn toggle_breakpoint_at(&mut self, path: PathBuf, line: usize, cx: &mut Context<Self>) {
        let lines = self.debug.breakpoints.entry(path.clone()).or_default();
        if lines.remove(&line).is_none() {
            // 動かしているあいだは、アダプターが確かめるまで薄く描く。
            lines.insert(line, self.debug.running.is_none());
        }
        if lines.is_empty() {
            self.debug.breakpoints.remove(&path);
        }
        self.refresh_breakpoint_marks(cx);
        // 動かしているなら、そのファイルのブレークポイントを送り直す。
        let Some(session) = self.debug.running.as_ref().map(|r| r.session.clone()) else {
            return;
        };
        let generation = self.debug.generation;
        let lines: Vec<i64> = self
            .debug
            .breakpoints
            .get(&path)
            .map(|l| l.keys().map(|l| *l as i64 + 1).collect())
            .unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let key = path.to_string_lossy().into_owned();
            match session.set_breakpoints(&key, &lines).await {
                Ok(bps) => {
                    this.update(cx, |this, cx| {
                        if this.debug.generation == generation {
                            this.apply_verified(vec![(key, bps)]);
                            this.refresh_breakpoint_marks(cx);
                        }
                    })
                    .ok();
                }
                Err(e) => log::warn!("デバッグ: setBreakpoints に失敗: {e}"),
            }
        })
        .detach();
    }
}

/// フレームのファイル（中身をアダプターに聞くものは、まだ開けない）。
fn frame_path(f: &dap::StackFrame) -> Option<PathBuf> {
    f.source.as_ref()?.path.as_ref().map(PathBuf::from)
}

fn frame_row(f: &dap::StackFrame, root: Option<&Path>) -> FrameRow {
    let file = match f.source.as_ref() {
        Some(s) => match (&s.path, &s.name) {
            (Some(p), _) => {
                let p = Path::new(p);
                root.and_then(|r| p.strip_prefix(r).ok())
                    .unwrap_or(p)
                    .display()
                    .to_string()
            }
            (None, Some(n)) => n.clone(),
            _ => String::new(),
        },
        None => String::new(),
    };
    FrameRow {
        name: f.name.clone(),
        place: if file.is_empty() {
            String::new()
        } else {
            format!("{file}:{}", f.line)
        },
    }
}

/// 子の変数を読む（読めなければ空）。
async fn variables(session: &dap::Session, reference: i64, depth: usize) -> Vec<VarRow> {
    let body = session
        .request("variables", json!({ "variablesReference": reference }))
        .await
        .unwrap_or_default();
    dap::items::<dap::Variable>(&body, "variables")
        .into_iter()
        .map(|v| VarRow {
            depth,
            name: v.name,
            value: v.value,
            reference: v.variables_reference,
            expanded: false,
            scope: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_rows_show_paths_relative_to_the_root() {
        let f: dap::StackFrame = serde_json::from_value(json!({
            "id": 1, "name": "main", "line": 3, "column": 1,
            "source": { "path": "/p/src/a.py", "name": "a.py" }
        }))
        .unwrap();
        assert_eq!(frame_row(&f, Some(Path::new("/p"))).place, "src/a.py:3");
        assert_eq!(frame_path(&f), Some(PathBuf::from("/p/src/a.py")));
        let g: dap::StackFrame =
            serde_json::from_value(json!({ "id": 2, "name": "<module>", "line": 1, "column": 0 })).unwrap();
        assert_eq!(frame_row(&g, None).place, "");
        assert_eq!(frame_path(&g), None);
    }
}
