//! Nucleus のリモート版のサーバー。
//!
//! ```text
//! nucleus-server --host 0.0.0.0 --port 8443
//! ```
//!
//! - ブラウザで `https://<このマシン>:<port>/` を開き、パスワードを入れると Nucleus が使える。
//!   ファイル・ターミナル・Git・言語サーバー・拡張機能は、すべてこのマシンで動く。
//! - パスワード: `--password`、なければ環境変数 `NUCLEUS_PASSWORD`、どちらもなければ起動のたびに作って表示する。
//! - HTTPS: 最初の起動で自分の証明書を作り（データの置き場に保存）、指紋を表示する。ブラウザは最初の 1 回だけ
//!   警告を出す。持っている証明書を使うなら `--tls-cert` と `--tls-key`。リバースプロキシの後ろなどでは `--no-tls`。
//! - 画面のファイル（`web/`）は、実行ファイルの隣の `web` フォルダ（`--web-dir` で変えられる）。

use std::{net::SocketAddr, path::PathBuf};

use anyhow::{Context as _, bail};
use nucleus_server::{Gate, Options, Tls};

const USAGE: &str = "使い方: nucleus-server [--host 0.0.0.0] [--port 8443] [--password <パスワード>]
                      [--tls-cert <cert.pem> --tls-key <key.pem> | --no-tls] [--web-dir <dir>]

  パスワードは環境変数 NUCLEUS_PASSWORD でも渡せる（--password はほかの人からコマンドが見えることがある）。
  どちらもなければ、起動のたびに作って表示する。";

struct Args {
    options: Options,
    password: String,
    generated_password: bool,
}

fn parse_args() -> anyhow::Result<Args> {
    let mut args = std::env::args().skip(1);
    let mut host = "127.0.0.1".to_string();
    let mut port = 8443u16;
    let mut password = std::env::var("NUCLEUS_PASSWORD").ok().filter(|p| !p.is_empty());
    let (mut cert, mut key, mut no_tls) = (None, None, false);
    let mut web_dir = None;
    while let Some(a) = args.next() {
        let mut value = |name: &str| args.next().with_context(|| format!("{name} の値がない"));
        match a.as_str() {
            "--host" => host = value("--host")?,
            "--port" => port = value("--port")?.parse().context("--port は数")?,
            "--password" => password = Some(value("--password")?),
            "--tls-cert" => cert = Some(PathBuf::from(value("--tls-cert")?)),
            "--tls-key" => key = Some(PathBuf::from(value("--tls-key")?)),
            "--no-tls" => no_tls = true,
            "--web-dir" => web_dir = Some(PathBuf::from(value("--web-dir")?)),
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other => bail!("知らない引数 `{other}`\n\n{USAGE}"),
        }
    }
    let tls = match (cert, key, no_tls) {
        (_, _, true) => Tls::Off,
        (Some(cert), Some(key), false) => Tls::Files { cert, key },
        (None, None, false) => Tls::SelfSigned,
        _ => bail!("--tls-cert と --tls-key は両方必要"),
    };
    let generated_password = password.is_none();
    let password = password.unwrap_or_else(nucleus_server::auth::generate_password);
    let web_dir = match web_dir {
        Some(d) => d,
        None => std::env::current_exe()?
            .parent()
            .map(|p| p.join("web"))
            .unwrap_or_else(|| PathBuf::from("web")),
    };
    Ok(Args {
        options: Options {
            host,
            port,
            gate: Gate::Password(password.clone()),
            tls,
            web_dir,
        },
        password,
        generated_password,
    })
}

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let Args {
        options,
        password,
        generated_password,
    } = parse_args()?;
    if !options.web_dir.join("index.html").is_file() {
        bail!(
            "画面のファイルが見つからない: {}（--web-dir で指定できる）",
            options.web_dir.display()
        );
    }
    let addr: SocketAddr = format!("{}:{}", options.host, options.port)
        .parse()
        .with_context(|| format!("`{}` は IP アドレスとして読めない", options.host))?;
    // TLS の暗号の実装を 1 つに決める（依存の中に 2 つ入っているため）。
    let _ = rustls::crypto::ring::default_provider().install_default();
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async move {
        let running = nucleus_server::serve::bind(addr, options, host::Host::new()).await?;
        println!();
        println!("  Nucleus のサーバーを始めました: {}", running.url);
        if generated_password {
            println!("  パスワード: {password}");
            println!("  （決めたパスワードを使うなら、環境変数 NUCLEUS_PASSWORD で渡してください）");
        }
        match &running.fingerprint {
            Some(fp) => {
                println!("  自分で作った証明書を使っています。ブラウザが最初の 1 回だけ警告を出します。");
                println!("  証明書の指紋（SHA-256）: {fp}");
            }
            None if !running.url.starts_with("https") => println!(
                "  HTTPS を使っていません。インターネットに出すときは、HTTPS のリバースプロキシの後ろに置いてください。"
            ),
            None => {}
        }
        println!();
        running.wait().await
    })
}
