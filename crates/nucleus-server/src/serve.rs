//! HTTP(S) と WebSocket。ログインのページ、画面のファイル、`/ws`（ホストへのつながり）を出す。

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
use tower_http::services::ServeDir;

use crate::{Options, Tls, auth::Auth};

#[derive(Clone)]
struct App {
    auth: Auth,
    host: host::Host,
    index: Arc<String>,
    secure: bool,
}

#[derive(serde::Deserialize)]
struct LoginForm {
    password: String,
}

pub async fn run(addr: SocketAddr, options: Options) -> anyhow::Result<()> {
    let index = std::fs::read_to_string(options.web_dir.join("index.html"))?;
    let app = App {
        auth: Auth::new(&options.password),
        // 1 つのホストを、つないだ画面すべてで共有する。
        host: host::Host::new(),
        index: Arc::new(index),
        secure: !matches!(options.tls, Tls::Off),
    };
    let router = Router::new()
        .route("/", get(root))
        .route("/login", post(login))
        .route("/ws", get(ws))
        .fallback_service(ServeDir::new(&options.web_dir))
        .with_state(app.clone());

    let scheme = if app.secure { "https" } else { "http" };
    println!();
    println!("  Nucleus のサーバーを始めました: {scheme}://{addr}/");
    if options.generated_password {
        println!("  パスワード: {}", options.password);
        println!("  （決めたパスワードを使うなら、環境変数 NUCLEUS_PASSWORD で渡してください）");
    }
    match &options.tls {
        Tls::Off => {
            println!(
                "  HTTPS を使っていません。インターネットに出すときは、HTTPS のリバースプロキシの後ろに置いてください。"
            );
            println!();
            let listener = tokio::net::TcpListener::bind(addr).await?;
            axum::serve(listener, router).await?;
        }
        tls => {
            let (cert, key) = match tls {
                Tls::Files { cert, key } => (cert.clone(), key.clone()),
                _ => crate::cert::self_signed(&options.host)?,
            };
            if matches!(tls, Tls::SelfSigned) {
                println!("  自分で作った証明書を使っています。ブラウザが最初の 1 回だけ警告を出します。");
                println!("  証明書の指紋（SHA-256）: {}", crate::cert::fingerprint(&cert)?);
            }
            println!();
            let config = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key).await?;
            axum_server::bind_rustls(addr, config)
                .serve(router.into_make_service())
                .await?;
        }
    }
    Ok(())
}

fn cookie(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::COOKIE).and_then(|v| v.to_str().ok())
}

/// ログインしていれば画面、まだならログインのページ。
async fn root(State(app): State<App>, headers: HeaderMap) -> Response {
    if app.auth.check(cookie(&headers)) {
        let mut r = Html(app.index.as_str().to_string()).into_response();
        r.headers_mut()
            .insert(header::CACHE_CONTROL, "no-store".parse().expect("valid header"));
        return r;
    }
    Html(login_page(false)).into_response()
}

async fn login(State(app): State<App>, Form(form): Form<LoginForm>) -> Response {
    match app.auth.login(&form.password) {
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
            // 当て推量を遅くする。
            tokio::time::sleep(Duration::from_secs(1)).await;
            (StatusCode::UNAUTHORIZED, Html(login_page(true))).into_response()
        }
    }
}

async fn ws(State(app): State<App>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    if !app.auth.check(cookie(&headers)) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    upgrade
        .max_message_size(512 << 20)
        .on_upgrade(move |socket| connection(socket, app.host))
}

/// 1 つの画面とホストのつながり。フレームはそのまま中継する。
async fn connection(socket: WebSocket, host: host::Host) {
    use futures_util::{SinkExt as _, StreamExt as _};
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let conn = host.connect(Box::new(move |bytes| {
        let _ = tx.send(bytes);
    }));
    log::info!("画面がつながった");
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
    log::info!("画面が去った");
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
