//! HTTP(S) と WebSocket。ログインのページ、画面のファイル、`/ws`（ホストへのつながり）を出す。
//!
//! `/ws` につながると、まず合図（[`remote::Event::JoinChallenge`]）を送る。画面は自分の鍵で署名して
//! [`remote::Request::Join`] を返す。パスワードのサーバーではそのまま持ち主として、承認のサーバーでは
//! 持ち主が許したときに、許された権限でホストにつなぐ。

use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    Form, Router,
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use futures_util::{SinkExt as _, StreamExt as _};
use remote::proto::{self, Frame};
use tower_http::services::ServeDir;

use crate::{Gate, JoinRequest, Options, Tls, auth::Auth};

#[derive(Clone)]
struct App {
    gate: Gate,
    auth: Option<Auth>,
    host: host::Host,
    index: Arc<String>,
    secure: bool,
    /// パスワードで入っている画面（番号・名前・UUID）。
    visitors: Visitors,
}

type Visitors = Arc<std::sync::Mutex<Vec<(u64, String, String)>>>;

#[derive(serde::Deserialize)]
struct LoginForm {
    password: String,
}

/// 動いているサーバー。
pub struct Running {
    /// 開く場所（`https://127.0.0.1:8443/` など。0.0.0.0 で待つときも、このマシンの場所で）。
    pub url: String,
    /// 自分で作った証明書なら、その指紋。
    pub fingerprint: Option<String>,
    task: tokio::task::JoinHandle<anyhow::Result<()>>,
    handle: axum_server::Handle,
    visitors: Visitors,
}

impl Running {
    /// 止まるまで待つ。
    pub async fn wait(self) -> anyhow::Result<()> {
        self.task.await?
    }

    /// パスワードで入っている画面（名前と UUID）。
    pub fn visitors(&self) -> Vec<(String, String)> {
        self.visitors
            .lock()
            .unwrap()
            .iter()
            .map(|(_, n, u)| (n.clone(), u.clone()))
            .collect()
    }

    /// 止める（つながっている人も切れる）。
    pub fn stop(&self) {
        self.handle.shutdown();
    }
}

/// ブラウザ用の画面がないときに見せるページ。
const MISSING_WEB: &str = "<!doctype html><html lang=\"ja\"><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width\"><title>Nucleus</title>\
<body style=\"font-family:sans-serif;max-width:40em;margin:3em auto;padding:0 1em\">\
<h1>ブラウザ用の画面が入っていません</h1>\
<p>このビルドには、ブラウザで使うための画面（web）が入っていません。配布物の Nucleus を使うか、\
開発中なら <code>dist/web</code> を作ってから公開し直してください。</p>\
<p>アプリからアプリへ入ること（共同開発）は、このままできます。</p></body></html>";

/// 待ち受けを始める。`host` はつながる画面すべてで共有する。
pub async fn bind(addr: SocketAddr, options: Options, host: host::Host) -> anyhow::Result<Running> {
    // ブラウザ用の画面がない（開発中のビルドで `dist/web` を作っていない）ときも、サーバーは動かす。
    // アプリからアプリへ入るのには画面はいらない。ブラウザで開いた人には、その理由を見せる。
    let index = std::fs::read_to_string(options.web_dir.join("index.html")).unwrap_or_else(|_| {
        log::warn!("ブラウザ用の画面がない: {}", options.web_dir.display());
        MISSING_WEB.to_string()
    });
    let auth = match &options.gate {
        Gate::Password(p) => Some(Auth::new(p)),
        Gate::Approval(_) => None,
    };
    let app = App {
        gate: options.gate.clone(),
        auth,
        host,
        index: Arc::new(index),
        secure: !matches!(options.tls, Tls::Off),
        visitors: Arc::default(),
    };
    let visitors = app.visitors.clone();
    let router = Router::new()
        .route("/", get(root))
        .route("/login", post(login))
        .route("/ws", get(ws))
        .fallback_service(ServeDir::new(&options.web_dir))
        .with_state(app.clone());
    let handle = axum_server::Handle::new();
    let (scheme, fingerprint, task) = match &options.tls {
        Tls::Off => {
            let server = axum_server::bind(addr).handle(handle.clone());
            let task = tokio::spawn(async move {
                server.serve(router.into_make_service()).await?;
                Ok(())
            });
            ("http", None, task)
        }
        tls => {
            let (cert, key) = match tls {
                Tls::Files { cert, key } => (cert.clone(), key.clone()),
                _ => crate::cert::self_signed(&options.host)?,
            };
            let fingerprint = matches!(tls, Tls::SelfSigned)
                .then(|| crate::cert::fingerprint(&cert))
                .transpose()?;
            let config = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key).await?;
            // 「https://」を付けずに開かれても（http で来ても）、https へ案内する。
            let acceptor = axum_server::tls_rustls::RustlsAcceptor::new(config).acceptor(RedirectPlainHttp);
            let server = axum_server::bind(addr).acceptor(acceptor).handle(handle.clone());
            let task = tokio::spawn(async move {
                server.serve(router.into_make_service()).await?;
                Ok(())
            });
            ("https", fingerprint, task)
        }
    };
    // 待ち受けが始まるまで待つ（ポートが使われているなどの失敗を、ここで返す）。
    let bound = match tokio::time::timeout(Duration::from_secs(5), handle.listening()).await {
        Ok(Some(a)) => a,
        _ => {
            return match task.await {
                Ok(Err(e)) => Err(e),
                _ => Err(anyhow::anyhow!("{addr} で待ち受けられない")),
            };
        }
    };
    // 0.0.0.0 で待つときも、このマシンの場所で見せる（ポート 0 なら、決まったポートで）。
    let shown = if bound.ip().is_unspecified() {
        SocketAddr::new([127, 0, 0, 1].into(), bound.port())
    } else {
        bound
    };
    let url = format!("{scheme}://{shown}/");
    Ok(Running {
        url,
        fingerprint,
        task,
        handle,
        visitors,
    })
}

/// 専用のスレッドでサーバーを動かす（デスクトップ版の「外部に公開」）。止めるには [`Running::stop`]。
pub fn start(options: Options, host: host::Host) -> anyhow::Result<Arc<Running>> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let addr: SocketAddr = format!("{}:{}", options.host, options.port).parse()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("nucleus-server".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Runtime::new() {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(Err(e.into()));
                    return;
                }
            };
            runtime.block_on(async move {
                match bind(addr, options, host).await {
                    Ok(running) => {
                        let running = Arc::new(running);
                        let _ = tx.send(Ok(running.clone()));
                        // 止められるまで待つ。
                        running.handle.clone().listening().await;
                        loop {
                            if running.task.is_finished() {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                    }
                }
            });
        })?;
    rx.recv()?
}

fn cookie(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::COOKIE).and_then(|v| v.to_str().ok())
}

fn logged_in(app: &App, headers: &HeaderMap) -> bool {
    match &app.auth {
        Some(auth) => auth.check(cookie(headers)),
        // 承認のサーバー: ページは誰でも開ける（入るときに持ち主が確かめる）。
        None => true,
    }
}

/// ログインしていれば画面、まだならログインのページ。
async fn root(State(app): State<App>, headers: HeaderMap) -> Response {
    if logged_in(&app, &headers) {
        let mut r = Html(app.index.as_str().to_string()).into_response();
        r.headers_mut()
            .insert(header::CACHE_CONTROL, "no-store".parse().expect("valid header"));
        return r;
    }
    Html(login_page(false)).into_response()
}

async fn login(State(app): State<App>, Form(form): Form<LoginForm>) -> Response {
    let Some(auth) = &app.auth else {
        return Redirect::to("/").into_response();
    };
    match auth.login(&form.password) {
        Some(token) => {
            let secure = if app.secure { "; Secure" } else { "" };
            let cookie = format!(
                "{}={token}; Path=/; HttpOnly; SameSite=Strict{secure}",
                crate::auth::COOKIE
            );
            let mut r = Redirect::to("/").into_response();
            r.headers_mut()
                .insert(header::SET_COOKIE, cookie.parse().expect("valid cookie"));
            r
        }
        None => {
            // 当て推量を遅くする（続けて間違えるほど長く待たせる）。
            tokio::time::sleep(auth.penalty()).await;
            (StatusCode::UNAUTHORIZED, Html(login_page(true))).into_response()
        }
    }
}

async fn ws(State(app): State<App>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    if !logged_in(&app, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    upgrade
        .max_message_size(512 << 20)
        .on_upgrade(move |socket| connection(socket, app))
}

/// 1 つの画面とホストのつながり。入る手続きのあとは、フレームをそのまま中継する。
async fn connection(socket: WebSocket, app: App) {
    let (mut sink, mut stream) = socket.split();
    // 入る手続き: 合図を送り、署名を確かめる。
    let mut challenge = [0u8; 32];
    rand::Rng::fill(&mut rand::rngs::OsRng, &mut challenge);
    let hello = proto::encode(&Frame::Event(remote::Event::JoinChallenge(challenge.to_vec())));
    if sink.send(Message::Binary(hello.into())).await.is_err() {
        return;
    }
    let (join_id, name, public, signature) = loop {
        match stream.next().await {
            Some(Ok(Message::Binary(b))) => match proto::decode(&b) {
                Ok(Frame::Request {
                    id,
                    request:
                        remote::Request::Join {
                            name,
                            public,
                            signature,
                        },
                }) => break (id, name, public, signature),
                // 入る前の頼みごとには答えない。
                _ => continue,
            },
            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
            _ => continue,
        }
    };
    let reply = |id: u64, result: Result<remote::Response, remote::RemoteError>| {
        Message::Binary(proto::encode(&Frame::Response { id, result }).into())
    };
    let Some(uuid) = identity::verify(&public, &challenge, &signature) else {
        let err = remote::RemoteError::new(remote::ErrorKind::NotAllowed, "署名が正しくない");
        let _ = sink.send(reply(join_id, Err(err))).await;
        return;
    };
    let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
    let peer = match &app.gate {
        // パスワードで入った人は、持ち主と同じにすべてできる。
        Gate::Password(_) => None,
        Gate::Approval(approve) => {
            log::info!("{name}（{uuid}）が入りたがっている");
            let role = approve(JoinRequest {
                name: name.clone(),
                uuid: uuid.clone(),
            })
            .await;
            match role {
                Some(role) => Some(remote::Peer {
                    id: 0,
                    name: name.clone(),
                    uuid: uuid.clone(),
                    role,
                    owner: false,
                }),
                None => {
                    let err = remote::RemoteError::new(remote::ErrorKind::NotAllowed, "持ち主が断りました");
                    let _ = sink.send(reply(join_id, Err(err))).await;
                    return;
                }
            }
        }
    };
    if sink.send(reply(join_id, Ok(remote::Response::Done))).await.is_err() {
        return;
    }

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let conn = app.host.connect_as(
        Box::new(move |bytes| {
            let _ = tx.send(bytes);
        }),
        peer,
    );
    log::info!("{name}（{uuid}）がつながった");
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let visit = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if matches!(app.gate, Gate::Password(_)) {
        app.visitors.lock().unwrap().push((visit, name.clone(), uuid.clone()));
    }
    let writer = tokio::spawn(async move {
        while let Some(bytes) = rx.recv().await {
            if sink.send(Message::Binary(bytes.into())).await.is_err() {
                break;
            }
        }
    });
    while let Some(Ok(msg)) = stream.next().await {
        match msg {
            Message::Binary(b) => conn.receive(&b),
            Message::Close(_) => break,
            _ => {}
        }
    }
    conn.close();
    writer.abort();
    app.visitors.lock().unwrap().retain(|(v, _, _)| *v != visit);
    log::info!("{name} が去った");
}

fn login_page(failed: bool) -> String {
    let error = if failed {
        r#"<p class="err">パスワードが違います / Wrong password</p>"#
    } else {
        ""
    };
    format!(
        r#"<!doctype html><html lang="ja"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Nucleus</title><style>
body{{margin:0;height:100vh;display:flex;align-items:center;justify-content:center;background:#282c34;color:#abb2bf;font-family:system-ui,sans-serif}}
form{{background:#21252b;padding:32px;border-radius:10px;width:300px;box-shadow:0 8px 24px #0006}}
h1{{margin:0 0 20px;font-size:20px;color:#e6e6e6}} input{{width:100%;box-sizing:border-box;padding:10px;border-radius:6px;border:1px solid #3e4451;background:#1e2227;color:#e6e6e6;font-size:15px}}
input:focus{{outline:none;border-color:#61afef}} button{{margin-top:14px;width:100%;padding:10px;border:0;border-radius:6px;background:#61afef;color:#1e2227;font-weight:600;font-size:15px;cursor:pointer}}
.err{{color:#e06c75;font-size:13px;margin:0 0 12px}}
</style></head><body><form method="post" action="/login"><h1>Nucleus</h1>{error}
<input type="password" name="password" placeholder="パスワード / Password" autofocus autocomplete="current-password">
<button type="submit">ログイン / Log in</button></form></body></html>"#
    )
}

/// TLS の前に置く受け付け。最初のバイトが TLS の始まり（0x16）でなければ、http で来たとみなして
/// 同じ場所の https へ案内して閉じる（ブラウザで「https://」を付けずに開いたとき、TLS のエラーの
/// バイト列が文字化けして見えるのを防ぐ）。
#[derive(Clone, Copy)]
struct RedirectPlainHttp;

impl<S: Send + 'static> axum_server::accept::Accept<tokio::net::TcpStream, S> for RedirectPlainHttp {
    type Stream = tokio::net::TcpStream;
    type Service = S;
    type Future =
        std::pin::Pin<Box<dyn std::future::Future<Output = std::io::Result<(tokio::net::TcpStream, S)>> + Send>>;

    fn accept(&self, stream: tokio::net::TcpStream, service: S) -> Self::Future {
        Box::pin(async move {
            let mut first = [0u8; 1];
            let n = tokio::time::timeout(Duration::from_secs(10), stream.peek(&mut first))
                .await
                .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "何も届かない"))??;
            if n == 1 && first[0] != 0x16 {
                redirect_to_https(stream).await;
                return Err(std::io::Error::other("http で来たので https へ案内した"));
            }
            Ok((stream, service))
        })
    }
}

async fn redirect_to_https(mut stream: tokio::net::TcpStream) {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut buf = vec![0u8; 8192];
    let mut len = 0;
    // 頼みごとの見出し（空行まで）を読む。
    while len < buf.len() {
        match tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buf[len..])).await {
            Ok(Ok(0)) | Err(_) | Ok(Err(_)) => break,
            Ok(Ok(n)) => len += n,
        }
        if buf[..len].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf[..len]);
    let path = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .filter(|p| p.starts_with('/'))
        .unwrap_or("/");
    let host = head
        .lines()
        .find_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| k.eq_ignore_ascii_case("host"))
                .map(|(_, v)| v.trim())
        })
        .filter(|h| !h.is_empty() && !h.contains(['\r', '\n', ' ']));
    let response = match host {
        Some(host) => format!(
            "HTTP/1.1 301 Moved Permanently\r\nLocation: https://{host}{path}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ),
        None => "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: 34\r\nConnection: close\r\n\r\nPlease open this address with https://"
            .to_string(),
    };
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}
