//! Nucleus の起動（docs/ARCHITECTURE.md §5）。
//!
//! 最初のフレームは拡張を待たずに描く: テーマはキャッシュ（なければ同梱テーマ）、
//! 文言は同梱の Core 文言で即座に有効にしてからウィンドウを開く。

// Windows のリリース版では、黒いコンソール画面を一緒に出さない（開発版はログを見るために出す）。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui_kit::{App, AppContext as _};

/// `--join <場所> [--fingerprint <指紋>]`: ほかの人が公開しているところへ入る。
struct JoinArgs {
    address: String,
    fingerprint: Option<String>,
}

fn join_args() -> Option<JoinArgs> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let i = args.iter().position(|a| a == "--join")?;
    let address = args.get(i + 1)?.clone();
    let fingerprint = args
        .iter()
        .position(|a| a == "--fingerprint")
        .and_then(|j| args.get(j + 1).cloned())
        .filter(|f| !f.trim().is_empty());
    Some(JoinArgs { address, fingerprint })
}

fn main() {
    // 起動の速さを測る（設計書 §8 の目標: 最初のフレームまで 300ms 未満）。
    let started = std::time::Instant::now();
    init_log();

    // 入る: 持ち主が許すまで待ってから、ウィンドウを開く。だめなら理由を出して終える（呼んだ側が知らせる）。
    let joined = join_args().map(|j| {
        let data_dir = remote::unwire(&host::fs::host_info().data_dir);
        let me = load_identity(&data_dir);
        match nucleus_server::client::join(&j.address, j.fingerprint.as_deref(), &me) {
            Ok(client) => client,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        }
    });

    gpui_kit::application()
        .with_assets(workspace::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            let paths = if let Some(client) = joined.clone() {
                // ほかの人のところ: そのホストにつなぐ（開くのは、持ち主が開いているフォルダ）。
                let info = futures::executor::block_on(client.bootstrap()).unwrap_or_default();
                remote::set_global(client, info, cx);
                Vec::new()
            } else {
                // デスクトップ版は、ホストを同じプロセスの中で動かしてつなぐ。
                let host = host::Host::new();
                let client = host::local(&host);
                // 同じプロセスのホストなので、すぐに答えが返る。
                let info = match futures::executor::block_on(client.bootstrap()) {
                    Ok(i) => i,
                    Err(e) => {
                        log::error!("ホストにつなげなかった: {e}");
                        Default::default()
                    }
                };
                let data_dir = remote::unwire(&info.data_dir);
                remote::set_global(client, info, cx);
                workspace::collab::set_hook(collab_hook(&host, &data_dir), cx);
                std::env::args_os().skip(1).map(std::path::PathBuf::from).collect()
            };
            if let Err(e) = cx.text_system().add_fonts(workspace::fonts()) {
                log::error!("同梱フォントを読み込めなかった: {e}");
            }
            theme::init(theme::Mode::Dark, cx);
            i18n::init(i18n::detect_language(), cx);
            workspace::init(cx);
            for e in workspace::init_settings(cx) {
                log::error!("設定を反映できなかった: {e}");
            }
            // Extension は起動後にバックグラウンドで読み込み、終わったものから反映する（最初のフレームは待たない）。
            workspace::start_extensions(cx);

            if let Err(e) = workspace::open_main_window(paths, cx) {
                log::error!("ウィンドウを開けなかった: {e}");
                cx.quit();
            }
            cx.activate(true);
            // 最初のフレームが描かれたところで、かかった時間を記録に残す。
            if let Some(w) = cx.windows().first().copied() {
                let _ = cx.update_window(w, |_, window, _| {
                    window.on_next_frame(move |_, _| {
                        log::info!("起動してから最初の画面まで: {} ms", started.elapsed().as_millis());
                    })
                });
            }
        });
}

/// 自分の ID（`identity.json`）。なければ作る。
fn load_identity(data_dir: &std::path::Path) -> identity::Identity {
    let path = data_dir.join("identity.json");
    if let Some(id) = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| identity::Identity::from_json(&t))
    {
        restrict(&path);
        return id;
    }
    let mut seed = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut seed);
    let name = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "Nucleus".into());
    let id = identity::Identity::new(name, seed);
    save_identity(&path, &id);
    id
}

fn save_identity(path: &std::path::Path, id: &identity::Identity) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(path, id.to_json()) {
        log::error!("ID を保存できなかった: {e}");
    }
    restrict(path);
}

/// 秘密の鍵なので、自分だけが読めるようにする。
fn restrict(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    // Windows: 引き継いだ権限を外して、いまの利用者だけに読み書きを許す。
    #[cfg(windows)]
    if let Ok(user) = std::env::var("USERNAME") {
        let result = background::command("icacls")
            .arg(path)
            .args(["/inheritance:r", "/grant:r"])
            .arg(format!("{user}:F"))
            .output();
        if !result.is_ok_and(|o| o.status.success()) {
            log::warn!("鍵のファイルを自分だけのものにできなかった: {}", path.display());
        }
    }
    #[cfg(not(any(unix, windows)))]
    let _ = path;
}

/// 画面を置いた場所: 実行ファイルの隣の `web`（Windows・Linux の配布物）、`.app` の `Resources/web`（macOS）、
/// なければ開発中の `dist/web`。
fn web_dir() -> std::path::PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(std::path::Path::to_path_buf));
    let candidates = exe_dir
        .iter()
        .flat_map(|d| [d.join("web"), d.join("../Resources/web")])
        .collect::<Vec<_>>();
    candidates
        .into_iter()
        .find(|d| d.join("index.html").is_file())
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/web"))
}

/// 共同開発の入口（「外部に公開」で、このプロセスの中でサーバーを動かす）。
fn collab_hook(host: &host::Host, data_dir: &std::path::Path) -> workspace::collab::CollabHook {
    use std::sync::{Arc, Mutex};
    use workspace::collab::{CollabHook, JoinAsk, Published};

    let id = Arc::new(Mutex::new(load_identity(data_dir)));
    let (name, uuid) = {
        let id = id.lock().unwrap();
        (id.name.clone(), id.uuid())
    };
    host.set_owner(name.clone(), uuid.clone());
    let path = data_dir.join("identity.json");
    let rename = {
        let (id, host) = (id.clone(), host.clone());
        Arc::new(move |name: String| {
            let mut id = id.lock().unwrap();
            id.name = name.clone();
            save_identity(&path, &id);
            host.set_owner(name, id.uuid());
        })
    };
    let publish = {
        let host = host.clone();
        Arc::new(
            move |o: workspace::collab::PublishOptions,
                  asks: futures::channel::mpsc::UnboundedSender<JoinAsk>|
                  -> Result<Published, String> {
                let approve: nucleus_server::Approve = Arc::new(move |req: nucleus_server::JoinRequest| {
                    let (reply, rx) = futures::channel::oneshot::channel();
                    let _ = asks.unbounded_send(JoinAsk {
                        name: req.name,
                        uuid: req.uuid,
                        reply,
                    });
                    Box::pin(async move { rx.await.ok().flatten() })
                });
                let any_address = o.host == "0.0.0.0";
                // パスワードが空なら作る。
                let password = o.password.map(|p| {
                    if p.trim().is_empty() {
                        nucleus_server::auth::generate_password()
                    } else {
                        p
                    }
                });
                let gate = match &password {
                    Some(p) => nucleus_server::Gate::Password(p.clone()),
                    None => nucleus_server::Gate::Approval(approve),
                };
                let options = nucleus_server::Options {
                    host: o.host,
                    port: o.port,
                    gate,
                    tls: if o.tls {
                        nucleus_server::Tls::SelfSigned
                    } else {
                        nucleus_server::Tls::Off
                    },
                    web_dir: web_dir(),
                };
                let running = nucleus_server::start(options, host.clone()).map_err(|e| format!("{e:#}"))?;
                // ほかの機器から開く場所: この PC の LAN の IP アドレスで。
                let lan_url = any_address
                    .then(lan_ip)
                    .flatten()
                    .map(|ip| running.url.replace("127.0.0.1", &ip));
                Ok(Published {
                    url: running.url.clone(),
                    lan_url,
                    password,
                    fingerprint: running.fingerprint.clone(),
                    visitors: {
                        let running = running.clone();
                        Box::new(move || running.visitors())
                    },
                    stop: Box::new(move || running.stop()),
                })
            },
        )
    };
    let kick = {
        let host = host.clone();
        Arc::new(move |peer: u64| host.kick(peer))
    };
    let peers = {
        let host = host.clone();
        Arc::new(move || host.peers())
    };
    // 入る: 別のプロセスで、このアプリをもう 1 つ開く。入れなかったら、その理由を知らせる。
    let join = Arc::new(
        |address: String, fingerprint: Option<String>, failed: Box<dyn FnOnce(String) + Send>| {
            let exe = match std::env::current_exe() {
                Ok(e) => e,
                Err(e) => return failed(e.to_string()),
            };
            let mut cmd = background::command(&exe);
            cmd.arg("--join").arg(&address);
            if let Some(f) = &fingerprint {
                cmd.arg("--fingerprint").arg(f);
            }
            cmd.stderr(std::process::Stdio::piped());
            match cmd.spawn() {
                Ok(mut child) => {
                    std::thread::spawn(move || {
                        // 最後の行だけ覚えておく（入れなかったときの理由）。
                        let mut last = String::new();
                        if let Some(e) = child.stderr.take() {
                            use std::io::BufRead as _;
                            for line in std::io::BufReader::new(e).lines().map_while(Result::ok) {
                                if !line.trim().is_empty() {
                                    last = line;
                                }
                            }
                        }
                        if let Ok(status) = child.wait()
                            && status.code() == Some(2)
                        {
                            failed(last);
                        }
                    });
                }
                Err(e) => failed(e.to_string()),
            }
        },
    );
    CollabHook {
        me: (name, uuid),
        rename,
        publish,
        kick,
        peers,
        join,
    }
}

/// この PC の LAN の IP アドレス（外へ出るときに使うもの。実際には何も送らない）。
fn lan_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:80").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
}

/// 記録は、画面（端末）と、データの置き場の `logs/nucleus.log` の両方に書く。Windows のリリース版は端末を
/// 出さないので、困ったときはこのファイルを見る（起動のたびに書き直す。前回の分は `nucleus.old.log`）。
fn init_log() {
    struct Tee(Option<std::fs::File>);
    impl std::io::Write for Tee {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let _ = std::io::stderr().write_all(buf);
            if let Some(f) = &mut self.0 {
                let _ = f.write_all(buf);
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            if let Some(f) = &mut self.0 {
                f.flush()?;
            }
            Ok(())
        }
    }
    let dir = remote::unwire(&host::fs::host_info().data_dir).join("logs");
    let file = std::fs::create_dir_all(&dir).ok().and_then(|_| {
        let path = dir.join("nucleus.log");
        let _ = std::fs::rename(&path, dir.join("nucleus.old.log"));
        std::fs::File::create(path).ok()
    });
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .target(env_logger::Target::Pipe(Box::new(Tee(file))))
        .init();
}
