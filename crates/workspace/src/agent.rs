//! AI パネル（副サイドバー）: AI のエージェントと会話する（Zed と同じ ACP の仕組み）。
//!
//! どの AI を使えるかは拡張機能の `contributes.agent_servers` が決める（Core に AI の一覧は書かない）。
//! ここは画面と、つなぐ・送る・止める・許可する、だけ。ファイルの読み書きの頼みは Workspace へ渡す
//! （開いているファイルは、保存していない中身を読む・書いたら開き直す）。

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use acp::{Agent, AgentCall, Content, Incoming, ToolCall, ToolContent, ToolStatus, Update};
use extension_host::manifest::AgentServerContribution;
use futures::StreamExt as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled, Task, WeakEntity, Window,
    assets::IconName,
    component::{
        Disableable as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        dock::{BasePanel, Panel, PanelEvent},
        h_flex,
        input::{InputEvent, TextareaState},
        menu::{DropdownMenu as _, PopupMenu, PopupMenuItem},
        text::TextView,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use i18n::Translate as _;
use remote::RemoteExt as _;
use serde_json::Value;
use theme::{Token, TokenColors as _};

/// 拡張機能が宣言した AI（どの拡張機能のものか）。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AgentChoice {
    pub extension: String,
    pub server: AgentServerContribution,
}

impl AgentChoice {
    fn key(&self) -> String {
        format!("{}/{}", self.extension, self.server.id)
    }
}

/// 会話の 1 つ。
#[derive(Clone, Debug)]
enum Entry {
    User(String),
    Agent(String),
    Thought(String),
    Tool(ToolCall),
    Plan(Vec<acp::PlanEntry>),
    /// お知らせ（`true` ならエラー）。
    Notice(String, bool),
}

/// 許可を待っている頼み。
struct Permission {
    id: Value,
    tool: ToolCall,
    options: Vec<acp::PermissionOption>,
}

#[derive(Clone, Debug, PartialEq)]
enum Status {
    /// つないでいない。
    Idle,
    Connecting,
    Ready,
    /// 返事を待っている。
    Busy,
    /// ログインが要る（AI が示したやり方）。
    NeedsLogin(Vec<acp::AuthMethod>),
}

pub(crate) enum AgentPanelEvent {
    /// ファイルの読み書きの頼み（Workspace が答える）。
    Fs {
        agent: Arc<Agent>,
        id: Value,
        call: Box<AgentCall>,
    },
    /// ファイルを開く（行は 1 から）。
    Open(PathBuf, Option<u32>),
}

pub(crate) struct AgentPanel {
    focus: FocusHandle,
    choices: Vec<AgentChoice>,
    /// 選んでいる AI（`<拡張機能>/<id>`）。
    selected: Option<String>,
    root: Option<PathBuf>,
    agent: Option<Arc<Agent>>,
    session: Option<String>,
    modes: Option<acp::SessionModeState>,
    status: Status,
    entries: Vec<Entry>,
    /// 開いているツールの実行（中身を見せる）。
    expanded: HashSet<String>,
    permissions: Vec<Permission>,
    /// つないでいる間に送られた文（つながったら送る）。
    queued: Option<String>,
    input: Entity<TextareaState>,
    scroll: ScrollHandle,
    /// つなぎ直すたびに増やす（古いつながりからの知らせを捨てる）。
    generation: u64,
    _tasks: Vec<Task<()>>,
    _subscription: gpui_kit::Subscription,
}

impl EventEmitter<PanelEvent> for AgentPanel {}
impl EventEmitter<AgentPanelEvent> for AgentPanel {}

impl AgentPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 10)
                .submit_on_enter(true)
                .placeholder(cx.t("core.agent.placeholder").to_string())
        });
        let sub = cx.subscribe_in(&input, window, |this, _, e: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = e {
                this.send(window, cx);
            }
        });
        AgentPanel {
            focus: cx.focus_handle(),
            choices: Vec::new(),
            selected: None,
            root: None,
            agent: None,
            session: None,
            modes: None,
            status: Status::Idle,
            entries: Vec::new(),
            expanded: HashSet::new(),
            permissions: Vec::new(),
            queued: None,
            input,
            scroll: ScrollHandle::new(),
            generation: 0,
            _tasks: Vec::new(),
            _subscription: sub,
        }
    }

    /// 拡張機能が宣言した AI の一覧を入れ直す。選んでいたものが無くなれば、最初のものにする。
    pub fn set_choices(&mut self, choices: Vec<AgentChoice>, cx: &mut Context<Self>) {
        if self.choices == choices {
            return;
        }
        self.choices = choices;
        let still = self
            .selected
            .as_ref()
            .is_some_and(|k| self.choices.iter().any(|c| &c.key() == k));
        if !still {
            self.selected = self.choices.first().map(AgentChoice::key);
            self.disconnect(cx);
        }
        cx.notify();
    }

    /// プロジェクトのフォルダ（AI はここで動く）。変われば新しい会話にする。
    pub fn set_root(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.root != root {
            self.root = root;
            self.disconnect(cx);
            cx.notify();
        }
    }

    /// 入力欄のフォーカス（パネルを出したら、ここへ）。
    pub fn input_focus(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    fn choice(&self) -> Option<&AgentChoice> {
        let key = self.selected.as_ref()?;
        self.choices.iter().find(|c| &c.key() == key)
    }

    fn select(&mut self, key: String, cx: &mut Context<Self>) {
        if self.selected.as_ref() != Some(&key) {
            self.selected = Some(key);
            self.new_thread(cx);
        }
    }

    /// 新しい会話（AI とのつながりも作り直す）。
    pub fn new_thread(&mut self, cx: &mut Context<Self>) {
        self.disconnect(cx);
        self.entries.clear();
        self.expanded.clear();
        cx.notify();
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        // 待っている許可は取り消しにする（決まり）。
        if let Some(agent) = &self.agent {
            for p in self.permissions.drain(..) {
                agent.respond(p.id, Ok(acp::permission_outcome(None)));
            }
        }
        self.permissions.clear();
        self.agent = None;
        self.session = None;
        self.modes = None;
        self.queued = None;
        self.status = Status::Idle;
        self._tasks.clear();
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() || matches!(self.status, Status::Busy | Status::Connecting) {
            return;
        }
        if self.choice().is_none() {
            return;
        }
        self.input.update(cx, |s, cx| s.set_value("", window, cx));
        self.entries.push(Entry::User(text.clone()));
        self.scroll_to_bottom();
        match (&self.agent, &self.session) {
            (Some(agent), Some(session)) => {
                let (agent, session) = (agent.clone(), session.clone());
                self.prompt(agent, session, text, cx);
            }
            _ => {
                self.queued = Some(text);
                if !matches!(self.status, Status::NeedsLogin(_)) {
                    self.connect(cx);
                }
            }
        }
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        if let (Some(agent), Some(session)) = (&self.agent, &self.session) {
            agent.cancel(session);
            for p in self.permissions.drain(..) {
                agent.respond(p.id, Ok(acp::permission_outcome(None)));
            }
        }
        cx.notify();
    }

    /// AI を起動して、会話を始める。
    fn connect(&mut self, cx: &mut Context<Self>) {
        let Some(choice) = self.choice().cloned() else { return };
        // 制限モード（ワークスペースを信頼していない）では、AI をフォルダで動かさない。
        if extension_host::is_restricted() {
            self.notice(cx.t("core.trust.blocked").to_string(), true);
            self.queued = None;
            cx.notify();
            return;
        }
        let Some(root) = self.root.clone() else {
            self.notice(cx.t("core.agent.no-folder").to_string(), true);
            self.queued = None;
            cx.notify();
            return;
        };
        self.generation += 1;
        let generation = self.generation;
        self.status = Status::Connecting;
        let client = cx.remote();
        let executor = cx.background_executor().clone();
        let s = choice.server.clone();
        let task = cx.spawn(async move |this, cx| {
            let (tx, mut rx) = futures::channel::mpsc::unbounded::<Incoming>();
            let env: Vec<(String, String)> = s.env.clone().into_iter().collect();
            let started = client.agent_start(s.command.clone(), s.args.clone(), env, &root).await;
            let id = match started {
                Ok(id) => id,
                Err(e) => {
                    let missing = e.kind == remote::ErrorKind::NotFound;
                    this.update(cx, |this, cx| this.start_failed(generation, &s, missing, e.message, cx))
                        .ok();
                    return;
                }
            };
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
            let link = acp::Link {
                send: Box::new(move |body| send_client.send(remote::Request::LspSend { id, body })),
                incoming,
                stop: Box::new(move || stop_client.send(remote::Request::LspStop { id })),
            };
            let spawn: acp::Spawn = Box::new(move |fut| executor.spawn(fut).detach());
            let agent = match Agent::connect(link, tx, spawn).await {
                Ok(a) => a,
                Err(e) => {
                    this.update(cx, |this, cx| this.start_failed(generation, &s, false, e.to_string(), cx))
                        .ok();
                    return;
                }
            };
            let ok = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return false;
                }
                this.agent = Some(agent.clone());
                cx.notify();
                true
            });
            if !matches!(ok, Ok(true)) {
                return;
            }
            // 届いたものを受け取り続ける。
            let listen = cx.spawn({
                let this = this.clone();
                async move |cx| {
                    while let Some(msg) = rx.next().await {
                        let alive = this.update(cx, |this, cx| {
                            if this.generation == generation {
                                this.on_incoming(msg, cx);
                            }
                        });
                        if alive.is_err() {
                            break;
                        }
                    }
                }
            });
            this.update(cx, |this, _| this._tasks.push(listen)).ok();
            Self::open_session(this, agent, root, generation, cx).await;
        });
        self._tasks.push(task);
        cx.notify();
    }

    /// 会話を作る。ログインが要れば、やり方を出す。
    async fn open_session(
        this: WeakEntity<Self>,
        agent: Arc<Agent>,
        root: PathBuf,
        generation: u64,
        cx: &mut gpui_kit::AsyncApp,
    ) {
        let result = agent.new_session(&root).await;
        this.update(cx, |this, cx| {
            if this.generation != generation {
                return;
            }
            match result {
                Ok(session) => {
                    this.session = Some(session.session_id.clone());
                    this.modes = session.modes;
                    this.status = Status::Ready;
                    if let Some(text) = this.queued.take() {
                        this.prompt(agent.clone(), session.session_id, text, cx);
                    }
                }
                Err(e) => {
                    let auth = e
                        .downcast_ref::<acp::RpcError>()
                        .is_some_and(acp::RpcError::is_auth_required);
                    if auth {
                        this.status = Status::NeedsLogin(agent.info.auth_methods.clone());
                        let hint = this.choice().and_then(|c| c.server.login.clone());
                        let mut text = cx.t("core.agent.needs-login").to_string();
                        if let Some(hint) = hint {
                            let how = cx.t("core.agent.login-command");
                            text = format!("{text}\n\n{how}\n\n`{hint}`");
                        }
                        this.notice(text, false);
                    } else {
                        this.status = Status::Idle;
                        this.agent = None;
                        this.queued = None;
                        this.notice(e.to_string(), true);
                    }
                }
            }
            cx.notify();
        })
        .ok();
    }

    fn start_failed(
        &mut self,
        generation: u64,
        s: &AgentServerContribution,
        missing: bool,
        message: String,
        cx: &mut Context<Self>,
    ) {
        if self.generation != generation {
            return;
        }
        self.status = Status::Idle;
        self.agent = None;
        self.queued = None;
        let text = if missing {
            let mut t = cx
                .t_args("core.agent.missing", &[("name", s.label.clone().into())])
                .to_string();
            if let Some(install) = &s.install {
                t = format!("{t}\n\n`{install}`");
            }
            t
        } else {
            message
        };
        self.notice(text, true);
        cx.notify();
    }

    /// ログインして、会話を作り直す。
    fn login(&mut self, method: String, cx: &mut Context<Self>) {
        let (Some(agent), Some(root)) = (self.agent.clone(), self.root.clone()) else {
            return;
        };
        let generation = self.generation;
        self.status = Status::Connecting;
        let task = cx.spawn(async move |this, cx| {
            if let Err(e) = agent.authenticate(&method).await {
                this.update(cx, |this, cx| {
                    this.status = Status::NeedsLogin(agent.info.auth_methods.clone());
                    this.notice(e.to_string(), true);
                    cx.notify();
                })
                .ok();
                return;
            }
            Self::open_session(this, agent, root, generation, cx).await;
        });
        self._tasks.push(task);
        cx.notify();
    }

    fn prompt(&mut self, agent: Arc<Agent>, session: String, text: String, cx: &mut Context<Self>) {
        self.status = Status::Busy;
        let generation = self.generation;
        let task = cx.spawn(async move |this, cx| {
            let result = agent.prompt(&session, vec![acp::ContentBlock::Text { text }]).await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.status = Status::Ready;
                match result {
                    Ok(acp::StopReason::EndTurn) => {}
                    Ok(acp::StopReason::Cancelled) => this.notice(cx.t("core.agent.cancelled").to_string(), false),
                    Ok(acp::StopReason::Refusal) => this.notice(cx.t("core.agent.refused").to_string(), true),
                    Ok(acp::StopReason::MaxTokens | acp::StopReason::MaxTurnRequests) => {
                        this.notice(cx.t("core.agent.limit").to_string(), true)
                    }
                    Ok(acp::StopReason::Other(_)) => {}
                    Err(e) => this.notice(e.to_string(), true),
                }
                cx.notify();
            })
            .ok();
        });
        self._tasks.push(task);
    }

    fn notice(&mut self, text: String, error: bool) {
        self.entries.push(Entry::Notice(text, error));
        self.scroll_to_bottom();
    }

    fn scroll_to_bottom(&self) {
        self.scroll.scroll_to_bottom();
    }

    fn on_incoming(&mut self, msg: Incoming, cx: &mut Context<Self>) {
        match msg {
            Incoming::Update { update, .. } => self.on_update(update),
            Incoming::Call { id, call } => match call {
                AgentCall::RequestPermission { tool_call, options, .. } => {
                    self.permissions.push(Permission {
                        id,
                        tool: tool_call,
                        options,
                    });
                }
                call => {
                    if let Some(agent) = self.agent.clone() {
                        cx.emit(AgentPanelEvent::Fs {
                            agent,
                            id,
                            call: Box::new(call),
                        });
                    }
                }
            },
            Incoming::Exited => {
                let was_busy = matches!(self.status, Status::Busy);
                self.agent = None;
                self.session = None;
                self.status = Status::Idle;
                self.permissions.clear();
                if was_busy {
                    self.notice(cx.t("core.agent.exited").to_string(), true);
                }
            }
        }
        self.scroll_to_bottom();
        cx.notify();
    }

    fn on_update(&mut self, update: Update) {
        match update {
            Update::AgentMessage(c) => self.append(c, false),
            Update::AgentThought(c) => self.append(c, true),
            // 自分の文はこちらで出している（読み込んだ会話のときだけ届く）。
            Update::UserMessage(_) => {}
            Update::ToolCall(call) => {
                if let Some(Entry::Tool(t)) = self.find_tool(&call.id) {
                    t.merge(call);
                } else {
                    self.entries.push(Entry::Tool(call));
                }
            }
            Update::ToolCallUpdate(update) => {
                if let Some(Entry::Tool(t)) = self.find_tool(&update.id) {
                    t.merge(update);
                } else {
                    self.entries.push(Entry::Tool(update));
                }
            }
            Update::Plan(entries) => {
                // 計画は 1 つ（いまのやり取りのもの）を書き換える。
                let last_user = self.entries.iter().rposition(|e| matches!(e, Entry::User(_)));
                let at = self
                    .entries
                    .iter()
                    .rposition(|e| matches!(e, Entry::Plan(_)))
                    .filter(|i| last_user.is_none_or(|u| *i > u));
                match at {
                    Some(i) => self.entries[i] = Entry::Plan(entries),
                    None => self.entries.push(Entry::Plan(entries)),
                }
            }
            Update::CurrentMode(id) => {
                if let Some(m) = &mut self.modes {
                    m.current_mode_id = id;
                }
            }
            Update::AvailableCommands(_) | Update::Other(_) => {}
        }
    }

    fn find_tool(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .rev()
            .find(|e| matches!(e, Entry::Tool(t) if t.id == id))
    }

    /// 文の切れ端を、直前の同じ種類の文に足す。
    fn append(&mut self, c: Content, thought: bool) {
        let text = match c {
            Content::Text(t) => t,
            Content::Link { name, .. } => format!("`{name}`"),
            Content::Image | Content::Other => return,
        };
        match self.entries.last_mut() {
            Some(Entry::Agent(s)) if !thought => s.push_str(&text),
            Some(Entry::Thought(s)) if thought => s.push_str(&text),
            _ => self.entries.push(if thought {
                Entry::Thought(text)
            } else {
                Entry::Agent(text)
            }),
        }
    }

    fn answer_permission(&mut self, index: usize, option: Option<String>, cx: &mut Context<Self>) {
        if index >= self.permissions.len() {
            return;
        }
        let p = self.permissions.remove(index);
        if let Some(agent) = &self.agent {
            agent.respond(p.id, Ok(acp::permission_outcome(option.as_deref())));
        }
        cx.notify();
    }

    fn set_mode(&mut self, mode: String, cx: &mut Context<Self>) {
        let (Some(agent), Some(session)) = (self.agent.clone(), self.session.clone()) else {
            return;
        };
        if let Some(m) = &mut self.modes {
            m.current_mode_id = mode.clone();
        }
        let task = cx.spawn(async move |this, cx| {
            if let Err(e) = agent.set_mode(&session, &mode).await {
                this.update(cx, |this, cx| {
                    this.notice(e.to_string(), true);
                    cx.notify();
                })
                .ok();
            }
        });
        self._tasks.push(task);
        cx.notify();
    }
}

impl Focusable for AgentPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for AgentPanel {
    fn panel_name(&self) -> &'static str {
        "nucleus.agent"
    }
}

impl Panel for AgentPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .child(Icon::new(IconName::Sparkles).small())
            .child(cx.t("core.panel.agent"))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

/// ツールの種類のアイコン。
fn tool_icon(kind: Option<&str>) -> IconName {
    match kind {
        Some("read") => IconName::FileText,
        Some("edit") => IconName::Pencil,
        Some("delete") => IconName::Trash,
        Some("move") => IconName::Replace,
        Some("search") => IconName::Search,
        Some("execute") => IconName::SquareTerminal,
        Some("think") => IconName::Brain,
        Some("fetch") => IconName::Globe,
        _ => IconName::Wrench,
    }
}

/// 変更の行の数（足した・消した）。
fn diff_counts(old: Option<&str>, new: &str) -> (usize, usize) {
    let old: Vec<&str> = old.map(|o| o.lines().collect()).unwrap_or_default();
    let new: Vec<&str> = new.lines().collect();
    // 前後の同じ行を除いた残りを、足した・消した行とみなす（細かい差分は見せない）。
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    (new.len() - prefix - suffix, old.len() - prefix - suffix)
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

impl AgentPanel {
    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        let label: SharedString = self
            .choice()
            .map(|c| c.server.label.clone())
            .unwrap_or_else(|| cx.t("core.agent.none").to_string())
            .into();
        let choices: Vec<(String, String, bool)> = self
            .choices
            .iter()
            .map(|c| (c.key(), c.server.label.clone(), Some(c.key()) == self.selected))
            .collect();
        let agent_menu =
            Button::new("agent-select")
                .ghost()
                .xsmall()
                .label(label)
                .icon(IconName::ChevronDown)
                .disabled(self.choices.is_empty())
                .dropdown_menu({
                    let weak = weak.clone();
                    move |mut m: PopupMenu, _, _| {
                        for (key, label, checked) in &choices {
                            let (weak, key) = (weak.clone(), key.clone());
                            m = m.item(PopupMenuItem::new(label.clone()).checked(*checked).on_click(
                                move |_, _, cx| {
                                    weak.update(cx, |p, cx| p.select(key.clone(), cx)).ok();
                                },
                            ));
                        }
                        m
                    }
                });
        let mode_menu = self
            .modes
            .as_ref()
            .filter(|m| m.available_modes.len() > 1)
            .map(|modes| {
                let current = modes
                    .available_modes
                    .iter()
                    .find(|m| m.id == modes.current_mode_id)
                    .map(|m| m.name.clone())
                    .unwrap_or_else(|| modes.current_mode_id.clone());
                let items: Vec<(String, String, Option<String>, bool)> = modes
                    .available_modes
                    .iter()
                    .map(|m| {
                        (
                            m.id.clone(),
                            m.name.clone(),
                            m.description.clone(),
                            m.id == modes.current_mode_id,
                        )
                    })
                    .collect();
                let weak = weak.clone();
                Button::new("agent-mode")
                    .ghost()
                    .xsmall()
                    .label(current)
                    .icon(IconName::ChevronDown)
                    .tooltip(cx.t("core.agent.mode"))
                    .dropdown_menu(move |mut m: PopupMenu, _, _| {
                        for (id, name, description, checked) in &items {
                            let (weak, id) = (weak.clone(), id.clone());
                            let label = match description {
                                Some(d) => format!("{name} — {d}"),
                                None => name.clone(),
                            };
                            m = m.item(PopupMenuItem::new(label).checked(*checked).on_click(move |_, _, cx| {
                                weak.update(cx, |p, cx| p.set_mode(id.clone(), cx)).ok();
                            }));
                        }
                        m
                    })
            });
        h_flex()
            .h(px(30.))
            .px_1()
            .gap_1()
            .border_b_1()
            .border_color(cx.token(Token::Border))
            .child(agent_menu)
            .children(mode_menu)
            .child(div().flex_1())
            .child(
                Button::new("agent-new")
                    .icon(IconName::MessageSquarePlus)
                    .ghost()
                    .xsmall()
                    .tooltip(cx.t("core.agent.new-thread"))
                    .on_click(cx.listener(|this, _, _, cx| this.new_thread(cx))),
            )
    }

    fn empty_state(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.token(Token::MutedForeground);
        let text = if self.choices.is_empty() {
            cx.t("core.agent.no-agents")
        } else {
            cx.t_args(
                "core.agent.empty",
                &[(
                    "name",
                    self.choice().map(|c| c.server.label.clone()).unwrap_or_default().into(),
                )],
            )
        };
        v_flex()
            .p_4()
            .gap_3()
            .items_center()
            .child(Icon::new(IconName::Sparkles).size(px(28.)).text_color(muted))
            .child(div().text_sm().text_color(muted).text_center().child(text.to_string()))
            .when(self.choices.is_empty(), |d| {
                d.child(
                    Button::new("agent-open-extensions")
                        .small()
                        .label(cx.t("core.agent.find-extensions"))
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(crate::OpenExtensions), cx);
                        }),
                )
            })
            .into_any_element()
    }

    fn entry_view(&self, ix: usize, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.token(Token::MutedForeground);
        match entry {
            Entry::User(text) => div()
                .mx_2()
                .my_1()
                .px_3()
                .py_2()
                .rounded(px(6.))
                .bg(cx.token(Token::MutedBackground))
                .text_sm()
                .child(text.clone())
                .into_any_element(),
            Entry::Agent(text) => div()
                .px_3()
                .py_1()
                .text_sm()
                .child(TextView::markdown(("agent-md", ix), text.clone()).selectable(true))
                .into_any_element(),
            Entry::Thought(text) => {
                let key = format!("thought-{ix}");
                let open = self.expanded.contains(&key);
                let first = text
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or_default()
                    .to_string();
                v_flex()
                    .px_3()
                    .py_0p5()
                    .child(
                        h_flex()
                            .id(("agent-thought", ix))
                            .gap_1p5()
                            .cursor_pointer()
                            .text_xs()
                            .text_color(muted)
                            .child(Icon::new(IconName::Brain).xsmall())
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(if open {
                                        cx.t("core.agent.thinking").to_string()
                                    } else {
                                        first
                                    }),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.expanded.remove(&key) {
                                    this.expanded.insert(key.clone());
                                }
                                cx.notify();
                            })),
                    )
                    .when(open, |d| {
                        d.child(div().pl_5().text_xs().text_color(muted).child(text.clone()))
                    })
                    .into_any_element()
            }
            Entry::Tool(t) => self.tool_view(ix, t, cx),
            Entry::Plan(items) => v_flex()
                .mx_2()
                .my_1()
                .p_2()
                .gap_0p5()
                .rounded(px(6.))
                .border_1()
                .border_color(cx.token(Token::Border))
                .child(
                    h_flex()
                        .gap_1p5()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(muted)
                        .child(Icon::new(IconName::ListTodo).xsmall())
                        .child(cx.t("core.agent.plan")),
                )
                .children(items.iter().map(|p| {
                    let (icon, color) = match p.status.as_str() {
                        "completed" => (IconName::CircleCheck, cx.token(Token::HighlightCreated)),
                        "in_progress" => (IconName::CircleDot, cx.token(Token::Ring)),
                        _ => (IconName::Circle, muted),
                    };
                    h_flex()
                        .gap_1p5()
                        .items_start()
                        .text_xs()
                        .child(Icon::new(icon).xsmall().text_color(color).mt_0p5())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .when(p.status == "completed", |d| d.line_through().text_color(muted))
                                .child(p.content.clone()),
                        )
                }))
                .into_any_element(),
            Entry::Notice(text, error) => div()
                .mx_2()
                .my_1()
                .px_2()
                .py_1()
                .rounded(px(4.))
                .text_xs()
                .when(*error, |d| {
                    d.bg(cx.token(Token::DangerBackground).opacity(0.15))
                        .text_color(cx.token(Token::DangerForeground))
                })
                .when(!*error, |d| d.text_color(muted))
                .child(TextView::markdown(("agent-notice", ix), text.clone()))
                .into_any_element(),
        }
    }

    fn tool_view(&self, ix: usize, t: &ToolCall, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.token(Token::MutedForeground);
        let key = format!("tool-{}", t.id);
        let open = self.expanded.contains(&key);
        let status = t.status.unwrap_or_default();
        let status_icon = match status {
            ToolStatus::Pending | ToolStatus::InProgress => {
                Icon::new(IconName::LoaderCircle).xsmall().text_color(muted)
            }
            ToolStatus::Completed => Icon::new(IconName::Check)
                .xsmall()
                .text_color(cx.token(Token::HighlightCreated)),
            ToolStatus::Failed => Icon::new(IconName::CircleX)
                .xsmall()
                .text_color(cx.token(Token::DangerForeground)),
        };
        let title = t.title.clone().unwrap_or_else(|| cx.t("core.agent.tool").to_string());
        let content = t.content.clone().unwrap_or_default();
        let has_body = !content.is_empty();
        let locations = t.locations.clone().unwrap_or_default();
        let mono: SharedString = settings::ActiveSettings::get(cx).editor.font_family.clone().into();
        v_flex()
            .mx_2()
            .my_0p5()
            .rounded(px(4.))
            .border_1()
            .border_color(cx.token(Token::Border))
            .child(
                h_flex()
                    .id(("agent-tool", ix))
                    .px_2()
                    .py_1()
                    .gap_1p5()
                    .text_xs()
                    .when(has_body, |d| d.cursor_pointer())
                    .child(Icon::new(tool_icon(t.kind.as_deref())).xsmall().text_color(muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    )
                    .child(status_icon)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded.remove(&key) {
                            this.expanded.insert(key.clone());
                        }
                        cx.notify();
                    })),
            )
            // 触るファイル（押すと開く）。
            .when(!locations.is_empty(), |d| {
                d.child(
                    h_flex()
                        .flex_wrap()
                        .px_2()
                        .pb_1()
                        .gap_1()
                        .children(locations.into_iter().enumerate().map(|(i, l)| {
                            let name = match l.line {
                                Some(n) => format!("{}:{}", file_name(&l.path), n),
                                None => file_name(&l.path),
                            };
                            div()
                                .id(("agent-loc", ix * 1000 + i))
                                .px_1()
                                .rounded(px(3.))
                                .text_xs()
                                .text_color(cx.token(Token::Ring))
                                .cursor_pointer()
                                .hover(|d| d.bg(cx.token(Token::ListHoverBackground)))
                                .child(name)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(AgentPanelEvent::Open(PathBuf::from(&l.path), l.line))
                                }))
                        })),
                )
            })
            // ファイルの変更は、いつも数だけ見せる。
            .children(content.iter().enumerate().filter_map(|(i, c)| match c {
                ToolContent::Diff {
                    path,
                    old_text,
                    new_text,
                } => {
                    let (added, removed) = diff_counts(old_text.as_deref(), new_text);
                    let open_path = PathBuf::from(path);
                    Some(
                        h_flex()
                            .id(("agent-diff", ix * 1000 + i))
                            .px_2()
                            .pb_1()
                            .gap_2()
                            .text_xs()
                            .cursor_pointer()
                            .child(div().text_color(cx.token(Token::Ring)).child(file_name(path)))
                            .child(
                                div()
                                    .text_color(cx.token(Token::HighlightCreated))
                                    .child(format!("+{added}")),
                            )
                            .child(
                                div()
                                    .text_color(cx.token(Token::DangerForeground))
                                    .child(format!("-{removed}")),
                            )
                            .on_click(
                                cx.listener(move |_, _, _, cx| cx.emit(AgentPanelEvent::Open(open_path.clone(), None))),
                            )
                            .into_any_element(),
                    )
                }
                _ => None,
            }))
            .when(open && has_body, |d| {
                d.child(
                    v_flex()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .border_t_1()
                        .border_color(cx.token(Token::Border))
                        .children(content.iter().filter_map(|c| {
                            match c {
                                ToolContent::Content(Content::Text(t)) => Some(
                                    div()
                                        .font_family(mono.clone())
                                        .text_xs()
                                        .text_color(muted)
                                        .child(t.lines().take(40).collect::<Vec<_>>().join("\n")),
                                ),
                                ToolContent::Diff { new_text, .. } => Some(
                                    div()
                                        .font_family(mono.clone())
                                        .text_xs()
                                        .child(new_text.lines().take(40).collect::<Vec<_>>().join("\n")),
                                ),
                                _ => None,
                            }
                        })),
                )
            })
            .into_any_element()
    }

    fn permission_view(&self, ix: usize, p: &Permission, cx: &mut Context<Self>) -> AnyElement {
        let title = p
            .tool
            .title
            .clone()
            .unwrap_or_else(|| cx.t("core.agent.tool").to_string());
        v_flex()
            .mx_2()
            .my_1()
            .p_2()
            .gap_2()
            .rounded(px(6.))
            .border_1()
            .border_color(cx.token(Token::Ring))
            .child(
                h_flex()
                    .gap_1p5()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Icon::new(tool_icon(p.tool.kind.as_deref())).xsmall())
                    .child(cx.t("core.agent.permission")),
            )
            .child(div().text_sm().child(title))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .children(p.options.iter().enumerate().map(|(i, o)| {
                        let id = o.id.clone();
                        let b = Button::new(("agent-perm", ix * 100 + i)).xsmall().label(o.name.clone());
                        let b = if o.allows() && i == 0 { b.primary() } else { b.outline() };
                        b.on_click(cx.listener(move |this, _, _, cx| this.answer_permission(ix, Some(id.clone()), cx)))
                    })),
            )
            .into_any_element()
    }

    fn login_view(&self, methods: &[acp::AuthMethod], cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .mx_2()
            .my_1()
            .flex_wrap()
            .gap_1()
            .children(methods.iter().enumerate().map(|(i, m)| {
                let id = m.id.clone();
                Button::new(("agent-login", i))
                    .xsmall()
                    .outline()
                    .icon(IconName::LogIn)
                    .label(m.name.clone())
                    .when_some(m.description.clone(), |b, d| b.tooltip(d))
                    .on_click(cx.listener(move |this, _, _, cx| this.login(id.clone(), cx)))
            }))
            .child(
                Button::new("agent-retry")
                    .xsmall()
                    .ghost()
                    .icon(IconName::RefreshCw)
                    .label(cx.t("core.agent.retry"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.status = Status::Idle;
                        this.agent = None;
                        this.connect(cx);
                    })),
            )
            .into_any_element()
    }

    fn composer(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = matches!(self.status, Status::Busy | Status::Connecting);
        let status = match &self.status {
            Status::Connecting => Some(cx.t("core.agent.connecting")),
            Status::Busy => Some(cx.t("core.agent.working")),
            _ => None,
        };
        v_flex()
            .p_2()
            .gap_1()
            .border_t_1()
            .border_color(cx.token(Token::Border))
            .children(status.map(|s| {
                h_flex()
                    .gap_1p5()
                    .text_xs()
                    .text_color(cx.token(Token::MutedForeground))
                    .child(Icon::new(IconName::LoaderCircle).xsmall())
                    .child(s.to_string())
            }))
            .child(editor::fields::textarea(&self.input, window, cx))
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(cx.token(Token::MutedForeground))
                            .child(cx.t("core.agent.hint").to_string()),
                    )
                    .child(if busy {
                        Button::new("agent-stop")
                            .xsmall()
                            .icon(IconName::Square)
                            .tooltip(cx.t("core.agent.stop"))
                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
                    } else {
                        Button::new("agent-send")
                            .xsmall()
                            .primary()
                            .icon(IconName::ArrowUp)
                            .tooltip(cx.t("core.agent.send"))
                            .disabled(self.choices.is_empty())
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
                    }),
            )
    }
}

impl Render for AgentPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body: Vec<AnyElement> = Vec::new();
        if self.entries.is_empty() && self.permissions.is_empty() {
            body.push(self.empty_state(cx));
        }
        let entries = self.entries.clone();
        for (ix, e) in entries.iter().enumerate() {
            body.push(self.entry_view(ix, e, cx));
        }
        if let Status::NeedsLogin(methods) = &self.status {
            let methods = methods.clone();
            body.push(self.login_view(&methods, cx));
        }
        for (ix, p) in self.permissions.iter().enumerate() {
            body.push(self.permission_view(ix, p, cx));
        }
        v_flex()
            .id("agent")
            .track_focus(&self.focus)
            .size_full()
            .bg(cx.token(Token::SidebarBackground))
            .child(self.toolbar(cx))
            .child(
                div()
                    .id("agent-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .py_1()
                    .child(v_flex().children(body)),
            )
            .child(self.composer(window, cx))
    }
}

/// 有効な拡張機能が宣言した AI。
pub(crate) fn agent_choices(cx: &App) -> Vec<AgentChoice> {
    extension_host::ExtensionStore::get(cx)
        .map(|s| {
            s.agent_servers()
                .map(|(ext, server)| AgentChoice {
                    extension: ext.to_string(),
                    server: server.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

impl crate::Workspace {
    pub(crate) fn on_agent_event(&mut self, e: &AgentPanelEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            AgentPanelEvent::Open(path, line) => {
                let pos = line.map(|l| lsp_types::Position::new(l.saturating_sub(1), 0));
                self.open_file_at(path.clone(), pos, window, cx);
            }
            AgentPanelEvent::Fs { agent, id, call } => {
                self.agent_fs(agent.clone(), id.clone(), (**call).clone(), window, cx)
            }
        }
    }

    /// AI のファイルの読み書き。開いているファイルは、保存していない中身を読む。書いたら開き直す。
    fn agent_fs(&mut self, agent: Arc<Agent>, id: Value, call: AgentCall, window: &mut Window, cx: &mut Context<Self>) {
        let inside = |p: &Path, root: &Option<PathBuf>| root.as_ref().is_some_and(|r| p.starts_with(r));
        let root = self.project.read(cx).root();
        match call {
            AgentCall::ReadTextFile { path, line, limit, .. } => {
                let path = PathBuf::from(path);
                if let Some(editor) = self.editors.get(&path).and_then(WeakEntity::upgrade) {
                    let text = editor.read(cx).text(cx);
                    agent.respond(
                        id,
                        Ok(serde_json::json!({ "content": acp::slice_lines(&text, line, limit) })),
                    );
                    return;
                }
                let read = cx.remote().read_file(&path, 64 * 1024 * 1024);
                cx.background_spawn(async move {
                    let result = match read.await {
                        Ok(bytes) => Ok(serde_json::json!({
                            "content": acp::slice_lines(&String::from_utf8_lossy(&bytes), line, limit)
                        })),
                        Err(e) => Err(acp::RpcError {
                            code: -32002,
                            message: e.message,
                        }),
                    };
                    agent.respond(id, result);
                })
                .detach();
            }
            AgentCall::WriteTextFile { path, content, .. } => {
                let path = PathBuf::from(path);
                // プロジェクトの外には書かせない。
                if !inside(&path, &root) {
                    agent.respond(
                        id,
                        Err(acp::RpcError {
                            code: -32003,
                            message: format!("outside the project: {}", path.display()),
                        }),
                    );
                    return;
                }
                let write = cx.remote().write_file(&path, content.into_bytes());
                cx.spawn_in(window, async move |this, cx| {
                    let result = write.await;
                    match result {
                        Ok(()) => {
                            agent.respond(id, Ok(Value::Null));
                            this.update_in(cx, |this, window, cx| {
                                if let Some(editor) = this.editors.get(&path).and_then(WeakEntity::upgrade) {
                                    editor.update(cx, |e, cx| e.check_disk(window, cx));
                                }
                            })
                            .ok();
                        }
                        Err(e) => agent.respond(
                            id,
                            Err(acp::RpcError {
                                code: -32002,
                                message: e.message,
                            }),
                        ),
                    }
                })
                .detach();
            }
            AgentCall::RequestPermission { .. } => {}
        }
    }

    /// 拡張機能やフォルダが変わったら、AI の一覧と場所を入れ直す。
    pub(crate) fn sync_agent_panel(&mut self, cx: &mut Context<Self>) {
        let choices = agent_choices(cx);
        let root = self.project.read(cx).root();
        self.agent_panel.update(cx, |p, cx| {
            p.set_choices(choices, cx);
            p.set_root(root, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_counts_ignore_unchanged_lines() {
        assert_eq!(diff_counts(None, "a\nb\n"), (2, 0));
        assert_eq!(diff_counts(Some("a\nb\nc"), "a\nB\nc"), (1, 1));
        assert_eq!(diff_counts(Some("a\nb"), "a\nb\nc"), (1, 0));
        assert_eq!(diff_counts(Some("a\nb\nc"), "a\nc"), (0, 1));
    }
}
