//! Nucleus の起動（docs/ARCHITECTURE.md §5）。
//!
//! 最初のフレームは拡張を待たずに描く: テーマはキャッシュ（なければ同梱テーマ）、
//! 文言は同梱の Core 文言で即座に有効にしてからウィンドウを開く。

// Windows のリリース版では、黒いコンソール画面を一緒に出さない（開発版はログを見るために出す）。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui_kit::App;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    gpui_kit::application()
        .with_assets(workspace::Assets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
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

            let paths = std::env::args_os().skip(1).map(std::path::PathBuf::from).collect();
            if let Err(e) = workspace::open_main_window(paths, cx) {
                log::error!("ウィンドウを開けなかった: {e}");
                cx.quit();
            }
            cx.activate(true);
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
    #[cfg(not(unix))]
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
                let options = nucleus_server::Options {
                    host: o.host,
                    port: o.port,
                    gate: nucleus_server::Gate::Approval(approve),
                    tls: if o.tls {
                        nucleus_server::Tls::SelfSigned
                    } else {
                        nucleus_server::Tls::Off
                    },
                    web_dir: web_dir(),
                };
                let running = nucleus_server::start(options, host.clone()).map_err(|e| format!("{e:#}"))?;
                Ok(Published {
                    url: running.url.clone(),
                    fingerprint: running.fingerprint.clone(),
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
    CollabHook {
        me: (name, uuid),
        rename,
        publish,
        kick,
        peers,
    }
}
