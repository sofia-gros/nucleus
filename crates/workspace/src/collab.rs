//! 共同開発（デスクトップ版）。自分の名前と UUID、「外部に公開」（このアプリの中でサーバーを動かす）、
//! つないできた人の承認（名前と UUID を見て、権限を選ぶ）、つながっている人の一覧。
//!
//! サーバーを動かすのは本体（`nucleus` クレート）で、起動時に [`CollabHook`] を入れる。
//! ブラウザ版にはフックがないので、この画面は出さない。

use std::{cell::RefCell, collections::BTreeMap, rc::Rc, sync::Arc};

use futures::{
    StreamExt as _,
    channel::{mpsc, oneshot},
};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled,
    Subscription, Window,
    assets::IconName,
    component::{
        Icon, Sizable as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        dock::{BasePanel, Panel, PanelEvent},
        h_flex,
        input::{InputEvent, InputState},
        notification::Notification,
        switch::Switch,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use i18n::Translate as _;
use remote::{Peer, RemoteExt as _, Role};
use serde::{Deserialize, Serialize};
use theme::{Token, TokenColors as _};

use crate::Workspace;

/// 公開のしかた。
#[derive(Clone, Debug)]
pub struct PublishOptions {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    /// あれば、パスワードで入るサーバー（ほかの機器のブラウザから自分で使う。入った人は持ち主と同じにすべてできる）。
    /// なければ、名前と UUID を見て許すサーバー（共同開発）。
    pub password: Option<String>,
}

/// 公開中のサーバー。
pub struct Published {
    pub url: String,
    /// ほかの機器から開く場所（この PC の LAN の IP アドレスで）。
    pub lan_url: Option<String>,
    pub fingerprint: Option<String>,
    /// パスワードで入るサーバーの、実際のパスワード（空で頼んだときは作ったもの）。
    pub password: Option<String>,
    /// パスワードで入っている画面（名前と UUID）。
    pub visitors: Box<dyn Fn() -> Vec<(String, String)> + Send + Sync>,
    pub stop: Box<dyn Fn() + Send + Sync>,
}

/// 入りたい人。`reply` で許す権限（None なら断る）を返す。
pub struct JoinAsk {
    pub name: String,
    pub uuid: String,
    pub reply: oneshot::Sender<Option<Role>>,
}

type PublishFn = dyn Fn(PublishOptions, mpsc::UnboundedSender<JoinAsk>) -> Result<Published, String> + Send + Sync;

/// 本体が入れる、共同開発の入口。
#[derive(Clone)]
pub struct CollabHook {
    /// 自分の名前と UUID。
    pub me: (String, String),
    /// 名前を変えて保存する。
    pub rename: Arc<dyn Fn(String) + Send + Sync>,
    pub publish: Arc<PublishFn>,
    /// つながっている人を切る。
    pub kick: Arc<dyn Fn(u64) + Send + Sync>,
    /// いまつながっている人（最初の一覧。あとは知らせで最新にする）。
    pub peers: Arc<dyn Fn() -> Vec<Peer> + Send + Sync>,
    /// ほかの人が公開しているところへ入る（別のウィンドウで）。入れなかったら、理由を渡して呼ぶ。
    pub join: Arc<JoinFn>,
}

type JoinFn = dyn Fn(String, Option<String>, Box<dyn FnOnce(String) + Send>) + Send + Sync;

/// 共同開発のようす（gpui の Global）。
#[derive(Default)]
pub struct Collab {
    hook: Option<CollabHook>,
    pub name: String,
    pub uuid: String,
    published: Option<Arc<Published>>,
    /// Web サーバー（パスワードつき）と、そのパスワード。
    personal: Option<(Arc<Published>, String)>,
    pub peers: Vec<Peer>,
}

impl gpui_kit::Global for Collab {}

impl Collab {
    pub fn available(cx: &App) -> bool {
        cx.try_global::<Collab>().is_some_and(|c| c.hook.is_some())
    }

    pub fn published(cx: &App) -> Option<Arc<Published>> {
        cx.try_global::<Collab>().and_then(|c| c.published.clone())
    }

    /// Web サーバー（起動していれば）と、そのパスワード。
    pub fn personal(cx: &App) -> Option<(Arc<Published>, String)> {
        cx.try_global::<Collab>().and_then(|c| c.personal.clone())
    }

    /// 同時編集にするか（公開しているか、Web サーバーが動いているか）。
    pub fn sharing(cx: &App) -> bool {
        Collab::published(cx).is_some() || Collab::personal(cx).is_some()
    }

    /// 自分以外につながっている人の数。
    pub fn guests(cx: &App) -> usize {
        cx.try_global::<Collab>()
            .map(|c| c.peers.iter().filter(|p| !p.owner).count())
            .unwrap_or(0)
    }
}

/// 本体が起動時に呼ぶ。
pub fn set_hook(hook: CollabHook, cx: &mut App) {
    let (name, uuid) = hook.me.clone();
    let peers = (hook.peers)();
    cx.set_global(Collab {
        hook: Some(hook),
        name,
        uuid,
        published: None,
        personal: None,
        peers,
    });
}

/// 「次からも許す」人（`collab.json`）。
#[derive(Default, Serialize, Deserialize)]
struct Allowed {
    #[serde(default)]
    allowed: BTreeMap<String, AllowedPeer>,
}

#[derive(Clone, Serialize, Deserialize)]
struct AllowedPeer {
    name: String,
    role: Role,
}

const ALLOWED_FILE: &str = "collab.json";
/// Web サーバーの設定（ポート・パスワード・次も自動で公開するか）。
const WEB_SERVER_FILE: &str = "web_server.json";

async fn load_allowed(client: &remote::Client, path: &std::path::Path) -> Allowed {
    match client.read_file(path, 1 << 20).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => Allowed::default(),
    }
}

pub(crate) fn role_key(role: Role) -> &'static str {
    match role {
        Role::View => "core.collab.role-view",
        Role::Edit => "core.collab.role-edit",
        Role::All => "core.collab.role-all",
    }
}

impl Workspace {
    /// つながっている人の一覧を、ホストからの知らせで最新にしておく。
    pub(crate) fn watch_peers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !Collab::available(cx) {
            return;
        }
        let mut rx = cx.remote().subscribe_where(|e| matches!(e, remote::Event::Peers(_)));
        cx.spawn_in(window, async move |this, cx| {
            while let Some(remote::Event::Peers(list)) = rx.next().await {
                let ok = cx.update(|_, cx| {
                    if let Some(c) = cx.try_global::<Collab>() {
                        let before = c.peers.clone();
                        // 新しく入った人を知らせる。
                        let joined: Vec<String> = list
                            .iter()
                            .filter(|p| !p.owner && !before.iter().any(|b| b.id == p.id))
                            .map(|p| p.name.clone())
                            .collect();
                        cx.global_mut::<Collab>().peers = list;
                        cx.refresh_windows();
                        joined
                    } else {
                        Vec::new()
                    }
                });
                match ok {
                    Ok(joined) => {
                        cx.update(|window, cx| {
                            for name in joined {
                                let msg = cx.t_args("core.collab.joined", &[("name", name.into())]);
                                window.push_notification(Notification::info(msg), cx);
                            }
                        })
                        .ok();
                    }
                    Err(_) => break,
                }
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// 誰がどのファイルにいるか（同時編集）を、ファイルの木に出す。入った人も、持ち主も。
    pub(crate) fn watch_presence(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.remote().subscribe_where(|e| matches!(e, remote::Event::Presence(_)));
        // 自分は出さない（持ち主は 0）。
        let me = cx.host_info().me.as_ref().map(|p| p.id).unwrap_or(0);
        // つないだときにいた人から。
        let initial = cx.host_info().presence.clone();
        cx.spawn_in(window, async move |this, cx| {
            let first = futures::stream::iter([remote::Event::Presence(initial)]);
            let mut rx = first.chain(rx);
            while let Some(remote::Event::Presence(list)) = rx.next().await {
                let ok = this.update(cx, |this, cx| {
                    let mut by_path: std::collections::HashMap<std::path::PathBuf, Vec<(u64, String)>> =
                        Default::default();
                    for p in list.into_iter().filter(|p| p.peer != me) {
                        by_path
                            .entry(remote::unwire(&p.path))
                            .or_default()
                            .push((p.peer, p.name));
                    }
                    for people in by_path.values_mut() {
                        people.sort_by_key(|(id, _)| *id);
                    }
                    this.project.update(cx, |p, cx| p.set_presence(by_path, cx));
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// 公開を始める。入りたい人が来たら、許した人ならそのまま、そうでなければ確かめる。
    pub(crate) fn start_publishing(&mut self, options: PublishOptions, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hook) = cx.try_global::<Collab>().and_then(|c| c.hook.clone()) else {
            return;
        };
        if Collab::published(cx).is_some() {
            return;
        }
        let (tx, mut rx) = mpsc::unbounded::<JoinAsk>();
        let task = cx.background_spawn({
            let options = options.clone();
            async move { (hook.publish)(options, tx) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let ok = cx
                .update(|window, cx| match result {
                    Ok(published) => {
                        let msg = cx.t_args("core.collab.published", &[("url", published.url.clone().into())]);
                        cx.global_mut::<Collab>().published = Some(Arc::new(published));
                        window.push_notification(Notification::success(msg), cx);
                        // 開いているファイルを、同時編集にする（いまの中身で）。
                        this.update(cx, |this, cx| this.set_coedit(true, &mut Some(window), cx))
                            .ok();
                        cx.refresh_windows();
                        true
                    }
                    Err(e) => {
                        log::error!("公開できなかった: {e}");
                        let msg = cx.t_args("core.collab.publish-failed", &[("error", e.into())]);
                        window.push_notification(Notification::error(msg), cx);
                        false
                    }
                })
                .unwrap_or(false);
            if !ok {
                return;
            }
            let allowed_path = cx.update(|_, cx| cx.data_file(ALLOWED_FILE)).ok();
            while let Some(ask) = rx.next().await {
                let Some(path) = allowed_path.clone() else { break };
                let client = match cx.update(|_, cx| cx.remote().clone()) {
                    Ok(c) => c,
                    Err(_) => break,
                };
                let allowed = load_allowed(&client, &path).await;
                if let Some(a) = allowed.allowed.get(&ask.uuid) {
                    log::info!("{}（{}）は前に許した人", ask.name, ask.uuid);
                    let _ = ask.reply.send(Some(a.role));
                    continue;
                }
                let shown = this.update_in(cx, |this, window, cx| this.ask_join(ask, window, cx));
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn stop_publishing(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = cx.try_global::<Collab>().and_then(|c| c.published.clone()) {
            (c.stop)();
        }
        if cx.has_global::<Collab>() {
            cx.global_mut::<Collab>().published = None;
        }
        if !Collab::sharing(cx) {
            self.set_coedit(false, &mut None, cx);
        }
        cx.notify();
    }

    /// Web サーバーを公開する（パスワードで入り、ほかの機器のブラウザから使う）。
    pub(crate) fn start_personal(&mut self, options: PublishOptions, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hook) = cx.try_global::<Collab>().and_then(|c| c.hook.clone()) else {
            return;
        };
        if Collab::personal(cx).is_some() {
            return;
        }
        let port = options.port;
        let (tx, _rx) = mpsc::unbounded::<JoinAsk>();
        let task = cx.background_spawn(async move { (hook.publish)(options, tx) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            cx.update(|window, cx| match result {
                Ok(p) => {
                    let password = p.password.clone().unwrap_or_default();
                    Workspace::save_web_server(port, &password, true, cx);
                    cx.global_mut::<Collab>().personal = Some((Arc::new(p), password));
                    cx.refresh_windows();
                    this.update(cx, |this, cx| this.set_coedit(true, &mut Some(window), cx))
                        .ok();
                }
                Err(e) => {
                    let msg = cx.t_args("core.collab.publish-failed", &[("error", e.into())]);
                    window.push_notification(Notification::error(msg), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Web サーバーの設定（`web_server.json`）を書く。`autostart` なら、次に起動したときも自動で公開する。
    fn save_web_server(port: u16, password: &str, autostart: bool, cx: &App) {
        let client = cx.remote().clone();
        let path = cx.data_file(WEB_SERVER_FILE);
        let text = serde_json::json!({ "port": port, "password": password, "autostart": autostart }).to_string();
        cx.background_spawn(async move {
            if let Err(e) = client.write_file(&path, text.into_bytes()).await {
                log::error!("Web サーバーの設定を保存できなかった: {e}");
            }
        })
        .detach();
    }

    /// 前に公開したまま終えていれば、同じポートとパスワードで、また公開する。
    pub(crate) fn autostart_web_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !Collab::available(cx) {
            return;
        }
        let read = cx.remote().read_file(&cx.data_file(WEB_SERVER_FILE), 1 << 16);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(bytes) = read.await else { return };
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
                return;
            };
            if v["autostart"].as_bool() != Some(true) {
                return;
            }
            let options = PublishOptions {
                host: "0.0.0.0".into(),
                port: v["port"].as_u64().unwrap_or(8444) as u16,
                tls: true,
                password: Some(v["password"].as_str().unwrap_or_default().to_string()),
            };
            this.update_in(cx, |this, window, cx| this.start_personal(options, window, cx))
                .ok();
        })
        .detach();
    }

    pub(crate) fn stop_personal(&mut self, cx: &mut Context<Self>) {
        if let Some((p, password)) = Collab::personal(cx) {
            let port = p
                .url
                .rsplit(':')
                .next()
                .and_then(|s| s.trim_end_matches('/').parse().ok())
                .unwrap_or(8444);
            Self::save_web_server(port, &password, false, cx);
        }
        if let Some((p, _)) = Collab::personal(cx) {
            (p.stop)();
        }
        if cx.has_global::<Collab>() {
            cx.global_mut::<Collab>().personal = None;
        }
        if !Collab::sharing(cx) {
            self.set_coedit(false, &mut None, cx);
        }
        cx.notify();
    }

    /// 開いているエディタの同時編集を、始める・やめる。
    fn set_coedit(&mut self, on: bool, window: &mut Option<&mut Window>, cx: &mut Context<Self>) {
        let editors: Vec<_> = self.editors.values().filter_map(|e| e.upgrade()).collect();
        for e in editors {
            match window.as_deref_mut() {
                Some(window) if on => e.update(cx, |e, cx| e.start_coedit(true, window, cx)),
                _ => e.update(cx, |e, cx| e.stop_coedit(cx)),
            }
        }
    }

    /// ほかの人が公開しているところへ、新しいウィンドウで入る。
    fn join_other(&mut self, address: String, fingerprint: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hook) = cx.try_global::<Collab>().and_then(|c| c.hook.clone()) else {
            return;
        };
        if address.trim().is_empty() {
            return;
        }
        let (tx, rx) = oneshot::channel::<String>();
        let fingerprint = Some(fingerprint.trim().to_string()).filter(|f| !f.is_empty());
        (hook.join)(
            address.trim().to_string(),
            fingerprint,
            Box::new(move |reason| {
                let _ = tx.send(reason);
            }),
        );
        let msg = cx.t("core.collab.joining");
        window.push_notification(Notification::info(msg), cx);
        cx.spawn_in(window, async move |_, cx| {
            if let Ok(reason) = rx.await {
                cx.update(|window, cx| {
                    let msg = cx.t_args("core.collab.join-failed", &[("error", reason.into())]);
                    window.push_notification(Notification::error(msg), cx);
                })
                .ok();
            }
        })
        .detach();
    }

    pub(crate) fn kick_peer(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(hook) = cx.try_global::<Collab>().and_then(|c| c.hook.clone()) {
            (hook.kick)(id);
        }
    }

    /// 入りたい人を確かめる画面（名前、UUID、権限、「次からも許す」）。
    fn ask_join(&mut self, ask: JoinAsk, window: &mut Window, cx: &mut Context<Self>) {
        let JoinAsk { name, uuid, reply } = ask;
        let reply = Rc::new(RefCell::new(Some(reply)));
        let remember = Rc::new(RefCell::new(false));
        let title = cx.t("core.collab.ask-title");
        let body = cx.t_args("core.collab.ask-body", &[("name", name.clone().into())]);
        let allowed_path = cx.data_file(ALLOWED_FILE);
        let client = cx.remote().clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let answer = {
                let reply = reply.clone();
                let remember = remember.clone();
                let name = name.clone();
                let uuid = uuid.clone();
                let path = allowed_path.clone();
                let client = client.clone();
                move |role: Option<Role>, window: &mut Window, cx: &mut App| {
                    if let Some(r) = reply.borrow_mut().take() {
                        let _ = r.send(role);
                    }
                    if let Some(role) = role
                        && *remember.borrow()
                    {
                        let (name, uuid, path, client) = (name.clone(), uuid.clone(), path.clone(), client.clone());
                        cx.background_spawn(async move {
                            let mut allowed = load_allowed(&client, &path).await;
                            allowed.allowed.insert(uuid, AllowedPeer { name, role });
                            if let Ok(text) = serde_json::to_string_pretty(&allowed)
                                && let Err(e) = client.write_file(&path, text.into_bytes()).await
                            {
                                log::error!("許した人を保存できなかった: {e}");
                            }
                        })
                        .detach();
                    }
                    window.close_dialog(cx);
                }
            };
            let answer = Rc::new(answer);
            let role_button = |id: &'static str, role: Role, cx: &App| {
                let answer = answer.clone();
                Button::new(id)
                    .small()
                    .map(|b| if role == Role::Edit { b.primary() } else { b.outline() })
                    .label(cx.t(role_key(role)))
                    .on_click(move |_, window, cx| answer(Some(role), window, cx))
            };
            let deny = answer.clone();
            let on_close = reply.clone();
            let checked = *remember.borrow();
            let toggle = remember.clone();
            dialog
                .title(title.clone())
                .w(px(480.))
                .keyboard(false)
                .overlay_closable(false)
                .on_close(move |_, _, _| {
                    // 閉じるボタンなどで閉じた: 断る。
                    if let Some(r) = on_close.borrow_mut().take() {
                        let _ = r.send(None);
                    }
                })
                .child(
                    v_flex()
                        .gap_3()
                        .text_sm()
                        .child(div().text_color(cx.token(Token::Foreground)).child(body.clone()))
                        .child(
                            v_flex()
                                .gap_1()
                                .p_3()
                                .rounded_md()
                                .bg(cx.token(Token::MutedBackground))
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(Icon::new(IconName::UserCheck).small())
                                        .child(div().text_color(cx.token(Token::Foreground)).child(name.clone())),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family("JetBrains Mono")
                                        .text_color(cx.token(Token::MutedForeground))
                                        .child(format!("UUID: {uuid}")),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.token(Token::MutedForeground))
                                .child(cx.t("core.collab.ask-hint")),
                        )
                        .child(
                            Checkbox::new("collab-remember")
                                .checked(checked)
                                .label(cx.t("core.collab.remember"))
                                .on_click(move |v, window, _| {
                                    *toggle.borrow_mut() = *v;
                                    window.refresh();
                                }),
                        ),
                )
                .footer(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .child(
                            Button::new("collab-deny")
                                .small()
                                .ghost()
                                .label(cx.t("core.collab.deny"))
                                .on_click(move |_, window, cx| deny(None, window, cx)),
                        )
                        .child(role_button("collab-view", Role::View, cx))
                        .child(role_button("collab-all", Role::All, cx))
                        .child(role_button("collab-edit", Role::Edit, cx)),
                )
        });
    }

    /// 共同開発の画面を開く（開いていればそのタブを選ぶ）。
    pub(crate) fn open_collab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !Collab::available(cx) {
            return;
        }
        if let Some(page) = self.collab_page.as_ref().and_then(gpui_kit::WeakEntity::upgrade) {
            let id = gpui_kit::component::dock::PanelId::from(page.entity_id());
            if self.dock_area.read(cx).panel(id).is_some() {
                self.dock_area.update(cx, |a, cx| a.select_panel(id, window, cx));
                return;
            }
        }
        let page = cx.new(|cx| CollabPage::new(window, cx));
        self._subscriptions
            .push(cx.subscribe_in(&page, window, |this, _, e, window, cx| match e {
                CollabPageEvent::Publish(o) => this.start_publishing(o.clone(), window, cx),
                CollabPageEvent::Stop => this.stop_publishing(cx),
                CollabPageEvent::Kick(id) => this.kick_peer(*id, cx),
                CollabPageEvent::StartPersonal(o) => this.start_personal(o.clone(), window, cx),
                CollabPageEvent::StopPersonal => this.stop_personal(cx),
                CollabPageEvent::Join { address, fingerprint } => {
                    this.join_other(address.clone(), fingerprint.clone(), window, cx)
                }
            }));
        self.collab_page = Some(page.downgrade());
        self.dock_area.update(cx, |a, cx| {
            a.add_panel_view(
                gpui_kit::component::dock::panel_handle(page),
                gpui_kit::component::dock::DockPlacement::Center,
                None,
                window,
                cx,
            )
        });
    }
}

pub enum CollabPageEvent {
    Publish(PublishOptions),
    Stop,
    Kick(u64),
    Join { address: String, fingerprint: String },
    StartPersonal(PublishOptions),
    StopPersonal,
}

pub struct CollabPage {
    focus: FocusHandle,
    name: Entity<InputState>,
    address: Entity<InputState>,
    port: Entity<InputState>,
    tls: bool,
    join_address: Entity<InputState>,
    join_fingerprint: Entity<InputState>,
    personal_port: Entity<InputState>,
    personal_password: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PanelEvent> for CollabPage {}
impl EventEmitter<CollabPageEvent> for CollabPage {}

impl CollabPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let current = cx.try_global::<Collab>().map(|c| c.name.clone()).unwrap_or_default();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(current));
        let address = cx.new(|cx| InputState::new(window, cx).default_value("0.0.0.0"));
        let port = cx.new(|cx| InputState::new(window, cx).default_value("8443"));
        let personal_port = cx.new(|cx| InputState::new(window, cx).default_value("8444"));
        let personal_password =
            cx.new(|cx| InputState::new(window, cx).placeholder(cx.t("core.collab.personal-password-auto")));
        let join_address = cx.new(|cx| InputState::new(window, cx).placeholder("https://192.168.1.10:8443/"));
        let join_fingerprint = cx.new(|cx| InputState::new(window, cx).placeholder("AB:CD:…"));
        let subs = vec![
            cx.subscribe(&name, |_, input, e: &InputEvent, cx| {
                // 入力を終えたら保存する。
                if matches!(e, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    let new: String = input.read(cx).value().trim().chars().take(64).collect();
                    if new.is_empty() {
                        return;
                    }
                    let Some(hook) = cx.try_global::<Collab>().and_then(|c| c.hook.clone()) else {
                        return;
                    };
                    if cx.global::<Collab>().name == new {
                        return;
                    }
                    (hook.rename)(new.clone());
                    cx.global_mut::<Collab>().name = new;
                    cx.refresh_windows();
                }
            }),
            cx.observe_global::<Collab>(|_, cx| cx.notify()),
        ];
        // Web サーバーに入っている画面の一覧を、ときどき描き直す。
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                let alive = this.update(cx, |_, cx| {
                    if Collab::personal(cx).is_some() {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        CollabPage {
            focus: cx.focus_handle(),
            name,
            address,
            port,
            tls: true,
            join_address,
            join_fingerprint,
            personal_port,
            personal_password,
            _subscriptions: subs,
        }
    }

    fn section(title: SharedString, cx: &App) -> gpui_kit::Div {
        v_flex()
            .gap_3()
            .pb_6()
            .child(div().text_base().text_color(cx.token(Token::Foreground)).child(title))
    }

    fn label(text: SharedString, cx: &App) -> impl IntoElement {
        div()
            .w(px(140.))
            .flex_shrink_0()
            .text_sm()
            .text_color(cx.token(Token::MutedForeground))
            .child(text)
    }
}

impl CollabPage {
    /// 「Web サーバーを公開」: アプリの中にパスワードで入るサーバーを建て、ほかの機器のブラウザから使う。
    fn render_personal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::Div {
        let section = Self::section(cx.t("core.collab.personal"), cx).child(
            div()
                .text_sm()
                .text_color(cx.token(Token::MutedForeground))
                .child(cx.t("core.collab.personal-hint")),
        );
        let copyable = |id: &'static str, text: String, cx: &mut Context<Self>| {
            h_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_family("JetBrains Mono")
                        .text_color(cx.token(Token::Foreground))
                        .child(text.clone()),
                )
                .child(
                    Button::new(id)
                        .xsmall()
                        .ghost()
                        .icon(IconName::Copy)
                        .tooltip(cx.t("core.collab.copy"))
                        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))),
                )
        };
        match Collab::personal(cx) {
            Some((p, password)) => {
                let open = p.lan_url.clone().unwrap_or_else(|| p.url.clone());
                section
                    .child(
                        h_flex()
                            .gap_3()
                            .child(Self::label(cx.t("core.collab.personal-open"), cx))
                            .child(copyable("copy-personal-url", open, cx)),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .child(Self::label(cx.t("core.collab.personal-password"), cx))
                            .child(copyable("copy-personal-password", password, cx)),
                    )
                    .children(p.fingerprint.clone().map(|f| {
                        h_flex()
                            .gap_3()
                            .items_start()
                            .child(Self::label(cx.t("core.collab.fingerprint"), cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .font_family("JetBrains Mono")
                                    .child(f),
                            )
                    }))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.token(Token::MutedForeground))
                            .child(cx.t("core.collab.personal-running-hint")),
                    )
                    .child({
                        let visitors = (p.visitors)();
                        v_flex()
                            .gap_1()
                            .child(
                                div().text_sm().text_color(cx.token(Token::Foreground)).child(
                                    cx.t_args("core.collab.personal-visitors", &[("count", visitors.len().into())]),
                                ),
                            )
                            .children(visitors.into_iter().map(|(name, uuid)| {
                                h_flex()
                                    .gap_2()
                                    .text_xs()
                                    .child(div().text_color(cx.token(Token::Foreground)).child(name))
                                    .child(
                                        div()
                                            .font_family("JetBrains Mono")
                                            .text_color(cx.token(Token::MutedForeground))
                                            .child(uuid),
                                    )
                            }))
                    })
                    .child(
                        h_flex().child(
                            Button::new("personal-stop")
                                .small()
                                .danger()
                                .label(cx.t("core.collab.personal-stop"))
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(CollabPageEvent::StopPersonal))),
                        ),
                    )
            }
            None => section
                .child(
                    h_flex()
                        .gap_3()
                        .child(Self::label(cx.t("core.collab.personal-port"), cx))
                        .child(
                            div()
                                .w(px(90.))
                                .child(editor::fields::input(&self.personal_port, window, cx).small()),
                        ),
                )
                .child(
                    h_flex()
                        .gap_3()
                        .child(Self::label(cx.t("core.collab.personal-password"), cx))
                        .child(
                            div()
                                .w(px(320.))
                                .child(editor::fields::input(&self.personal_password, window, cx).small()),
                        ),
                )
                .child(
                    h_flex().child(
                        Button::new("personal-start")
                            .small()
                            .primary()
                            .icon(IconName::RadioTower)
                            .label(cx.t("core.collab.personal-start"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let port = this.personal_port.read(cx).value().trim().parse().unwrap_or(8444);
                                let password = this.personal_password.read(cx).value().trim().to_string();
                                cx.emit(CollabPageEvent::StartPersonal(PublishOptions {
                                    host: "0.0.0.0".into(),
                                    port,
                                    tls: true,
                                    password: Some(password),
                                }));
                            })),
                    ),
                ),
        }
    }
}

impl Focusable for CollabPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for CollabPage {
    fn panel_name(&self) -> &'static str {
        "nucleus.collab"
    }
}

impl Panel for CollabPage {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .child(
                Icon::new(IconName::UserGroup)
                    .small()
                    .text_color(cx.token(Token::ListHighlightForeground)),
            )
            .child(cx.t("core.collab.title"))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for CollabPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let uuid = cx.try_global::<Collab>().map(|c| c.uuid.clone()).unwrap_or_default();
        let peers = cx.try_global::<Collab>().map(|c| c.peers.clone()).unwrap_or_default();
        let published = Collab::published(cx);
        let mono = |s: String, cx: &App| {
            div()
                .text_sm()
                .font_family("JetBrains Mono")
                .text_color(cx.token(Token::Foreground))
                .child(s)
        };

        let me = Self::section(cx.t("core.collab.me"), cx)
            .child(
                h_flex().gap_3().child(Self::label(cx.t("core.collab.name"), cx)).child(
                    div()
                        .w(px(320.))
                        .child(editor::fields::input(&self.name, window, cx).small()),
                ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(Self::label("UUID".into(), cx))
                    .child(mono(uuid.clone(), cx))
                    .child(
                        Button::new("copy-uuid")
                            .xsmall()
                            .ghost()
                            .icon(IconName::Copy)
                            .tooltip(cx.t("core.collab.copy"))
                            .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(uuid.clone()))),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.token(Token::MutedForeground))
                    .child(cx.t("core.collab.me-hint")),
            );

        let publish = match &published {
            Some(p) => {
                let url = p.url.clone();
                Self::section(cx.t("core.collab.publish"), cx)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Icon::new(IconName::RadioTower)
                                    .small()
                                    .text_color(cx.token(Token::HighlightCreated)),
                            )
                            .child(div().text_sm().child(cx.t("core.collab.publishing"))),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .child(Self::label(cx.t("core.collab.url"), cx))
                            .child(mono(url.clone(), cx))
                            .child(
                                Button::new("copy-url")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Copy)
                                    .tooltip(cx.t("core.collab.copy"))
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))
                                    }),
                            ),
                    )
                    .children(p.fingerprint.clone().map(|f| {
                        h_flex()
                            .gap_3()
                            .items_start()
                            .child(Self::label(cx.t("core.collab.fingerprint"), cx))
                            .child(div().flex_1().min_w_0().child(mono(f, cx).text_xs()))
                    }))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.token(Token::MutedForeground))
                            .child(cx.t("core.collab.url-hint")),
                    )
                    .child(
                        h_flex().child(
                            Button::new("collab-stop")
                                .small()
                                .danger()
                                .label(cx.t("core.collab.stop"))
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(CollabPageEvent::Stop))),
                        ),
                    )
            }
            None => Self::section(cx.t("core.collab.publish"), cx)
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.token(Token::MutedForeground))
                        .child(cx.t("core.collab.publish-hint")),
                )
                .child(
                    h_flex()
                        .gap_3()
                        .child(Self::label(cx.t("core.collab.address"), cx))
                        .child(
                            div()
                                .w(px(200.))
                                .child(editor::fields::input(&self.address, window, cx).small()),
                        )
                        .child(div().text_sm().child(":"))
                        .child(
                            div()
                                .w(px(90.))
                                .child(editor::fields::input(&self.port, window, cx).small()),
                        ),
                )
                .child(
                    h_flex().gap_3().child(Self::label("HTTPS".into(), cx)).child(
                        Switch::new("collab-tls")
                            .checked(self.tls)
                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.tls = *v;
                                cx.notify();
                            })),
                    ),
                )
                .child(
                    h_flex().child(
                        Button::new("collab-publish")
                            .small()
                            .primary()
                            .icon(IconName::Share2)
                            .label(cx.t("core.collab.start"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let host = this.address.read(cx).value().trim().to_string();
                                let port = this.port.read(cx).value().trim().parse().unwrap_or(8443);
                                let host = if host.is_empty() { "0.0.0.0".to_string() } else { host };
                                cx.emit(CollabPageEvent::Publish(PublishOptions {
                                    host,
                                    port,
                                    tls: this.tls,
                                    password: None,
                                }));
                            })),
                    ),
                ),
        };

        let rows: Vec<_> = peers
            .iter()
            .map(|p| {
                let id = p.id;
                h_flex()
                    .gap_3()
                    .py_2()
                    .px_3()
                    .rounded_md()
                    .bg(cx.token(Token::MutedBackground))
                    // カーソルやファイルの木の印と同じ色。
                    .child(
                        div()
                            .size(px(10.))
                            .flex_none()
                            .rounded_full()
                            .bg(editor::peer_color(p.id, cx)),
                    )
                    .child(
                        Icon::new(if p.owner {
                            IconName::UserCheck
                        } else {
                            IconName::UserGroup
                        })
                        .small(),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.token(Token::Foreground))
                                    .child(p.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("JetBrains Mono")
                                    .text_color(cx.token(Token::MutedForeground))
                                    .child(p.uuid.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.token(Token::MutedForeground))
                            .child(if p.owner {
                                cx.t("core.collab.owner")
                            } else {
                                cx.t(role_key(p.role))
                            }),
                    )
                    .when(!p.owner, |d| {
                        d.child(
                            Button::new(SharedString::from(format!("kick-{id}")))
                                .xsmall()
                                .ghost()
                                .label(cx.t("core.collab.kick"))
                                .on_click(cx.listener(move |_, _, _, cx| cx.emit(CollabPageEvent::Kick(id)))),
                        )
                    })
            })
            .collect();
        let people = Self::section(cx.t("core.collab.people"), cx)
            .when(rows.is_empty(), |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(cx.token(Token::MutedForeground))
                        .child(cx.t("core.collab.nobody")),
                )
            })
            .children(rows);

        let personal = self.render_personal(window, cx);
        let join = Self::section(cx.t("core.collab.join"), cx)
            .child(
                div()
                    .text_sm()
                    .text_color(cx.token(Token::MutedForeground))
                    .child(cx.t("core.collab.join-hint")),
            )
            .child(
                h_flex().gap_3().child(Self::label(cx.t("core.collab.url"), cx)).child(
                    div()
                        .w(px(420.))
                        .child(editor::fields::input(&self.join_address, window, cx).small()),
                ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(Self::label(cx.t("core.collab.fingerprint"), cx))
                    .child(
                        div()
                            .w(px(420.))
                            .child(editor::fields::input(&self.join_fingerprint, window, cx).small()),
                    ),
            )
            .child(
                h_flex().child(
                    Button::new("collab-join")
                        .small()
                        .outline()
                        .icon(IconName::UserGroup)
                        .label(cx.t("core.collab.join-button"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let address = this.join_address.read(cx).value().to_string();
                            let fingerprint = this.join_fingerprint.read(cx).value().to_string();
                            cx.emit(CollabPageEvent::Join { address, fingerprint });
                        })),
                ),
            );

        div()
            .id("collab-page")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .bg(cx.token(Token::Background))
            .child(
                v_flex()
                    .max_w(px(760.))
                    .px_8()
                    .py_6()
                    .child(me)
                    .child(publish)
                    .child(people)
                    .child(personal)
                    .child(join),
            )
    }
}
