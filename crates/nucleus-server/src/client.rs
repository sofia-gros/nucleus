//! デスクトップ版から、公開されているところへ入る（WebSocket）。
//!
//! 自分で作った証明書のサーバーには、相手から聞いた指紋（SHA-256）と同じかを確かめてつなぐ。
//! 指紋を渡さなければ、ふつうの証明書（信頼できる認証局のもの）だけを受け入れる。

use std::{sync::Arc, time::Duration};

use futures_util::{SinkExt as _, StreamExt as _};
use rustls::{
    DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use sha2::{Digest as _, Sha256};
use tokio_tungstenite::{Connector, tungstenite::Message};

/// 入る場所（`https://192.168.1.10:8443/` など）を、WebSocket の場所（`wss://…/ws`）にする。
pub fn ws_url(address: &str) -> Result<String, String> {
    let a = address.trim().trim_end_matches('/');
    let (scheme, rest) = if let Some(r) = a.strip_prefix("https://") {
        ("wss", r)
    } else if let Some(r) = a.strip_prefix("http://") {
        ("ws", r)
    } else if let Some(r) = a.strip_prefix("wss://") {
        ("wss", r)
    } else if let Some(r) = a.strip_prefix("ws://") {
        ("ws", r)
    } else {
        ("wss", a)
    };
    let host = rest.trim_end_matches("/ws");
    if host.is_empty() || host.contains(char::is_whitespace) {
        return Err(format!("場所が正しくない: {address}"));
    }
    Ok(format!("{scheme}://{host}/ws"))
}

/// 指紋を比べやすい形に（コロンや空白を除いて大文字）。
pub fn normalize_fingerprint(f: &str) -> String {
    f.chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_uppercase()
}

#[derive(Debug)]
struct Pinned {
    fingerprint: String,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let got: String = Sha256::digest(end_entity.as_ref())
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        if got == self.fingerprint {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(format!(
                "証明書の指紋が違う（相手のもの: {got}）"
            )))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

fn connector(fingerprint: Option<&str>) -> Connector {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .expect("ring supports the default versions");
    let config = match fingerprint.map(normalize_fingerprint).filter(|f| !f.is_empty()) {
        Some(fingerprint) => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Pinned { fingerprint, provider }))
            .with_no_client_auth(),
        None => {
            let roots = rustls::RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            };
            builder.with_root_certificates(roots).with_no_client_auth()
        }
    };
    Connector::Rustls(Arc::new(config))
}

/// つないで、入る手続きまで済ませる（持ち主が許すまで待つ）。返すのはホストへの窓口。
/// 専用のスレッドで動き続ける（切れたら `Client::disconnected`）。
pub fn join(address: &str, fingerprint: Option<&str>, me: &identity::Identity) -> Result<remote::Client, String> {
    let url = ws_url(address)?;
    let connector = connector(fingerprint);
    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let client = remote::Client::new(Box::new(move |bytes| {
        let _ = out_tx.send(bytes);
    }));
    let mut challenge = client.subscribe_where(|e| matches!(e, remote::Event::JoinChallenge(_)));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let c = client.clone();
    std::thread::Builder::new()
        .name("nucleus-join".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(r) => r,
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_string()));
                    return;
                }
            };
            runtime.block_on(async move {
                // つながらない場所（届かない IP など）は、10 秒であきらめて理由を返す。
                let connect = tokio_tungstenite::connect_async_tls_with_config(&url, None, true, Some(connector));
                let ws = match tokio::time::timeout(Duration::from_secs(10), connect).await {
                    Ok(Ok((ws, _))) => ws,
                    Ok(Err(e)) => {
                        let _ = ready_tx.send(Err(format!("{url} につなげなかった: {e}")));
                        return;
                    }
                    Err(_) => {
                        let _ = ready_tx.send(Err(format!(
                            "{url} に 10 秒つながらなかった（場所とポート、相手が公開中かを確かめてください）"
                        )));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(()));
                let (mut sink, mut stream) = ws.split();
                let writer = tokio::spawn(async move {
                    while let Some(bytes) = out_rx.recv().await {
                        if sink.send(Message::Binary(bytes.into())).await.is_err() {
                            break;
                        }
                    }
                });
                while let Some(Ok(msg)) = stream.next().await {
                    match msg {
                        Message::Binary(b) => c.receive(&b),
                        Message::Close(_) => break,
                        _ => {}
                    }
                }
                writer.abort();
                c.disconnected();
            });
        })
        .map_err(|e| e.to_string())?;
    ready_rx.recv().map_err(|_| "つなげなかった".to_string())??;
    let challenge = match futures::executor::block_on(challenge.next()) {
        Some(remote::Event::JoinChallenge(c)) => c,
        _ => return Err("サーバーから合図が来なかった".into()),
    };
    futures::executor::block_on(client.join(me.name.clone(), me.public().to_vec(), me.sign(&challenge)))
        .map_err(|e| e.to_string())?;
    Ok(client)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_become_websocket_urls() {
        assert_eq!(
            ws_url("https://192.168.1.10:8443/").unwrap(),
            "wss://192.168.1.10:8443/ws"
        );
        assert_eq!(ws_url("http://host:8080").unwrap(), "ws://host:8080/ws");
        assert_eq!(ws_url("example.com:8443").unwrap(), "wss://example.com:8443/ws");
        assert_eq!(ws_url("wss://h/ws").unwrap(), "wss://h/ws");
        assert!(ws_url("  ").is_err());
        assert_eq!(normalize_fingerprint("ab:cd 12"), "ABCD12");
    }

    /// 承認のサーバーに入って、許された権限で使えること。断られたら入れないこと。
    #[test]
    fn join_a_published_workspace() {
        let web = tempfile::tempdir().unwrap();
        std::fs::write(web.path().join("index.html"), "<html></html>").unwrap();
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("a.txt"), "hi").unwrap();
        let host = host::Host::new();
        host.share(Some(project.path().to_path_buf()));
        let approve: crate::Approve = Arc::new(|req: crate::JoinRequest| {
            Box::pin(async move { (req.name == "friend").then_some(remote::Role::View) })
        });
        let running = crate::start(
            crate::Options {
                host: "127.0.0.1".into(),
                port: 0,
                gate: crate::Gate::Approval(approve),
                tls: crate::Tls::Off,
                web_dir: web.path().to_path_buf(),
            },
            host.clone(),
        )
        .unwrap();
        let friend = identity::Identity::new("friend", [7; 32]);
        let client = join(&running.url, None, &friend).unwrap();
        let info = futures::executor::block_on(client.bootstrap()).unwrap();
        assert_eq!(info.me.unwrap().role, remote::Role::View);
        let text = futures::executor::block_on(client.read_file(&project.path().join("a.txt"), 100)).unwrap();
        assert_eq!(text, b"hi");
        assert_eq!(host.peers().iter().filter(|p| !p.owner).count(), 1);
        let stranger = identity::Identity::new("stranger", [8; 32]);
        assert!(join(&running.url, None, &stranger).is_err());
        running.stop();
    }
}
