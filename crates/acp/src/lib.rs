//! AI のエージェントと ACP（Agent Client Protocol）で話す（Zed と同じ仕組み）。
//!
//! エージェント（Claude Code・Gemini CLI・Codex など）は別のプログラムで、標準入出力で 1 行に 1 つの JSON
//! （JSON-RPC 2.0）をやり取りする。起動と読み書きはホストが受け持ち、ここは要求と応答の対応付けと型だけ。
//! どのエージェントを使うかは拡張機能の `contributes.agent_servers` が決める（Core には書かない）。

mod types;

use std::{
    collections::HashMap,
    future::Future,
    path::Path,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicI64, Ordering},
    },
};

use anyhow::anyhow;
use futures::{
    StreamExt as _,
    channel::{mpsc::UnboundedSender, oneshot},
};
use serde_json::{Value, json};
pub use types::*;

/// エージェントとのつながり。起動と読み書きはほか（ホスト）が受け持つ。
pub struct Link {
    /// メッセージ（JSON）を 1 つ送る。
    pub send: Box<dyn Fn(Vec<u8>) + Send + Sync>,
    /// エージェントからのメッセージ（JSON）。エージェントが終わると閉じる。
    pub incoming: futures::stream::BoxStream<'static, Vec<u8>>,
    /// エージェントを止める。
    pub stop: Box<dyn Fn() + Send + Sync>,
}

/// 読み込みの Future を動かしてもらうための入れ物。
pub type Spawn = Box<dyn FnOnce(Pin<Box<dyn Future<Output = ()> + Send>>)>;

/// エージェントから届いたもの。
#[derive(Debug)]
pub enum Incoming {
    /// 会話の更新。
    Update { session_id: String, update: Update },
    /// 頼みごと。[`Agent::respond`] で答える。
    Call { id: Value, call: AgentCall },
    /// エージェントが終わった。
    Exited,
}

/// エージェントが返したエラー。
#[derive(Clone, Debug)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for RpcError {}

impl RpcError {
    /// ログインが要る（決まりの `-32000`）。
    pub fn is_auth_required(&self) -> bool {
        self.code == -32000
    }
}

type Pending = Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value, RpcError>>>>>;

pub struct Agent {
    send: Arc<dyn Fn(Vec<u8>) + Send + Sync>,
    stop: Box<dyn Fn() + Send + Sync>,
    pending: Pending,
    next_id: AtomicI64,
    /// initialize の答え（ログインのしかた・できること）。
    pub info: InitializeResponse,
}

impl Agent {
    /// つながったエージェントに initialize まで済ませる。届いたものは `incoming` へ。
    pub async fn connect(link: Link, incoming: UnboundedSender<Incoming>, spawn: Spawn) -> anyhow::Result<Arc<Agent>> {
        let Link {
            send,
            incoming: mut stream,
            stop,
        } = link;
        let send: Arc<dyn Fn(Vec<u8>) + Send + Sync> = Arc::from(send);
        let pending: Pending = Arc::default();
        {
            let pending = pending.clone();
            let send = send.clone();
            spawn(Box::pin(async move {
                while let Some(body) = stream.next().await {
                    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
                        log::debug!(
                            "エージェントの出力（JSON ではない）: {}",
                            String::from_utf8_lossy(&body)
                        );
                        continue;
                    };
                    route(msg, &pending, &send, &incoming);
                }
                for (_, tx) in pending.lock().expect("pending").drain() {
                    let _ = tx.send(Err(RpcError {
                        code: -1,
                        message: "agent exited".into(),
                    }));
                }
                let _ = incoming.unbounded_send(Incoming::Exited);
            }));
        }
        let mut agent = Agent {
            send,
            stop,
            pending,
            next_id: AtomicI64::new(1),
            info: InitializeResponse::default(),
        };
        let result = agent
            .request(
                "initialize",
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "clientCapabilities": {
                        "fs": { "readTextFile": true, "writeTextFile": true },
                        "terminal": false
                    },
                    "clientInfo": { "name": "nucleus", "title": "Nucleus", "version": env!("CARGO_PKG_VERSION") }
                }),
            )
            .await?;
        agent.info = serde_json::from_value(result)?;
        Ok(Arc::new(agent))
    }

    /// 要求を送り、答えを待つ。エージェントのエラーは [`RpcError`] として返す（downcast できる）。
    pub async fn request(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().expect("pending").insert(id, tx);
        self.write(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        match rx.await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(anyhow::Error::new(e)),
            Err(_) => Err(anyhow!("応答がない")),
        }
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.write(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// 頼みごと（[`Incoming::Call`]）に答える。
    pub fn respond(&self, id: Value, result: Result<Value, RpcError>) {
        self.write(reply(id, result));
    }

    /// 新しい会話を始める。
    pub async fn new_session(&self, cwd: &Path) -> anyhow::Result<NewSessionResponse> {
        let v = self
            .request("session/new", json!({ "cwd": cwd.to_string_lossy(), "mcpServers": [] }))
            .await?;
        Ok(serde_json::from_value(v)?)
    }

    /// ログインする（`authMethods` の 1 つ）。
    pub async fn authenticate(&self, method_id: &str) -> anyhow::Result<()> {
        self.request("authenticate", json!({ "methodId": method_id })).await?;
        Ok(())
    }

    /// 送って、そのやり取りが終わるまで待つ。途中の返事は [`Incoming::Update`] で届く。
    pub async fn prompt(&self, session_id: &str, prompt: Vec<ContentBlock>) -> anyhow::Result<StopReason> {
        let v = self
            .request("session/prompt", json!({ "sessionId": session_id, "prompt": prompt }))
            .await?;
        Ok(StopReason::parse(
            v.get("stopReason").and_then(Value::as_str).unwrap_or("end_turn"),
        ))
    }

    /// いまのやり取りを止める（[`Agent::prompt`] は `cancelled` で終わる）。
    pub fn cancel(&self, session_id: &str) {
        self.notify("session/cancel", json!({ "sessionId": session_id }));
    }

    /// モードを変える。
    pub async fn set_mode(&self, session_id: &str, mode_id: &str) -> anyhow::Result<()> {
        self.request(
            "session/set_mode",
            json!({ "sessionId": session_id, "modeId": mode_id }),
        )
        .await?;
        Ok(())
    }

    fn write(&self, msg: Value) {
        if let Ok(body) = serde_json::to_vec(&msg) {
            (self.send)(body);
        }
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        (self.stop)();
    }
}

fn reply(id: Value, result: Result<Value, RpcError>) -> Value {
    match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": e.code, "message": e.message } }),
    }
}

/// 届いた 1 つを振り分ける: 答えは待っている要求へ、頼みごとと通知は `incoming` へ。
fn route(
    msg: Value,
    pending: &Pending,
    send: &Arc<dyn Fn(Vec<u8>) + Send + Sync>,
    incoming: &UnboundedSender<Incoming>,
) {
    let method = msg.get("method").and_then(Value::as_str);
    let id = msg.get("id").filter(|id| !id.is_null()).cloned();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    match (method, id) {
        (None, Some(id)) => {
            let Some(id) = id.as_i64() else { return };
            let result = match msg.get("error") {
                Some(e) => Err(RpcError {
                    code: e.get("code").and_then(Value::as_i64).unwrap_or(0),
                    message: e.get("message").and_then(Value::as_str).unwrap_or("error").to_string(),
                }),
                None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
            };
            if let Some(tx) = pending.lock().expect("pending").remove(&id) {
                let _ = tx.send(result);
            }
        }
        (Some(method), Some(id)) => match AgentCall::parse(method, &params) {
            Some(call) => {
                let _ = incoming.unbounded_send(Incoming::Call { id, call });
            }
            None => {
                // 知らない頼みごと（ターミナルなど、できると伝えていないもの）。
                let body = reply(
                    id,
                    Err(RpcError {
                        code: -32601,
                        message: format!("method not found: {method}"),
                    }),
                );
                if let Ok(body) = serde_json::to_vec(&body) {
                    send(body);
                }
            }
        },
        (Some("session/update"), None) => {
            let session_id = params
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let update = params
                .get("update")
                .map(Update::parse)
                .unwrap_or(Update::Other(String::new()));
            let _ = incoming.unbounded_send(Incoming::Update { session_id, update });
        }
        _ => {}
    }
}

/// パスを `file://` の URI にする（プロンプトでファイルを渡すとき）。
pub fn path_to_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let encoded: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "/-_.~:".contains(c) {
                c.to_string()
            } else {
                let mut buf = [0u8; 4];
                c.encode_utf8(&mut buf).bytes().map(|b| format!("%{b:02X}")).collect()
            }
        })
        .collect();
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

#[cfg(test)]
mod tests {
    use futures::{channel::mpsc, executor::LocalPool, task::SpawnExt as _};

    use super::*;

    /// にせのエージェント: こちらが送ったものを受け取り、決まった答えを返す。
    fn fake_agent(
        pool: &LocalPool,
    ) -> (
        Link,
        Spawn,
        mpsc::UnboundedReceiver<Vec<u8>>,
        mpsc::UnboundedSender<Vec<u8>>,
    ) {
        let (to_agent, from_client) = mpsc::unbounded::<Vec<u8>>();
        let (to_client, from_agent) = mpsc::unbounded::<Vec<u8>>();
        let link = Link {
            send: Box::new(move |b| {
                let _ = to_agent.unbounded_send(b);
            }),
            incoming: from_agent.boxed(),
            stop: Box::new(|| {}),
        };
        let spawner = pool.spawner();
        let spawn: Spawn = Box::new(move |fut| spawner.spawn(fut).expect("spawn"));
        (link, spawn, from_client, to_client)
    }

    fn line(v: Value) -> Vec<u8> {
        serde_json::to_vec(&v).unwrap()
    }

    #[test]
    fn initialize_prompt_updates_and_calls_round_trip() {
        let mut pool = LocalPool::new();
        let (link, spawn, mut from_client, to_client) = fake_agent(&pool);
        let (incoming_tx, mut incoming) = mpsc::unbounded();

        // にせのエージェントの動き。
        pool.spawner()
            .spawn(async move {
                let msg: Value = serde_json::from_slice(&from_client.next().await.unwrap()).unwrap();
                assert_eq!(msg["method"], "initialize");
                assert_eq!(msg["params"]["clientCapabilities"]["fs"]["readTextFile"], true);
                to_client
                    .unbounded_send(line(json!({
                        "jsonrpc": "2.0", "id": msg["id"],
                        "result": { "protocolVersion": 1, "authMethods": [{ "id": "login", "name": "Log in" }] }
                    })))
                    .unwrap();
                let msg: Value = serde_json::from_slice(&from_client.next().await.unwrap()).unwrap();
                assert_eq!(msg["method"], "session/new");
                to_client
                    .unbounded_send(line(
                        json!({ "jsonrpc": "2.0", "id": msg["id"], "result": { "sessionId": "s1" } }),
                    ))
                    .unwrap();
                let prompt: Value = serde_json::from_slice(&from_client.next().await.unwrap()).unwrap();
                assert_eq!(prompt["params"]["prompt"][0]["text"], "やあ");
                to_client
                    .unbounded_send(line(json!({
                        "jsonrpc": "2.0", "method": "session/update",
                        "params": { "sessionId": "s1", "update": {
                            "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "どうも" } } }
                    })))
                    .unwrap();
                // 頼みごと（知っているもの・知らないもの）。
                to_client
                    .unbounded_send(line(json!({
                        "jsonrpc": "2.0", "id": 90, "method": "fs/read_text_file",
                        "params": { "sessionId": "s1", "path": "/a.txt" }
                    })))
                    .unwrap();
                to_client
                    .unbounded_send(line(
                        json!({ "jsonrpc": "2.0", "id": 91, "method": "terminal/create", "params": {} }),
                    ))
                    .unwrap();
                let unknown: Value = serde_json::from_slice(&from_client.next().await.unwrap()).unwrap();
                assert_eq!(unknown["id"], 91);
                assert_eq!(unknown["error"]["code"], -32601);
                let answer: Value = serde_json::from_slice(&from_client.next().await.unwrap()).unwrap();
                assert_eq!(
                    answer,
                    json!({ "jsonrpc": "2.0", "id": 90, "result": { "content": "中身" } })
                );
                to_client
                    .unbounded_send(line(
                        json!({ "jsonrpc": "2.0", "id": prompt["id"], "result": { "stopReason": "end_turn" } }),
                    ))
                    .unwrap();
            })
            .unwrap();

        let agent = pool.run_until(Agent::connect(link, incoming_tx, spawn)).unwrap();
        assert_eq!(agent.info.auth_methods[0].id, "login");
        let session = pool.run_until(agent.new_session(Path::new("/p"))).unwrap();
        assert_eq!(session.session_id, "s1");

        let agent2 = agent.clone();
        let prompt = pool
            .spawner()
            .spawn_with_handle(async move {
                agent2
                    .prompt("s1", vec![ContentBlock::Text { text: "やあ".into() }])
                    .await
                    .unwrap()
            })
            .unwrap();
        let first = pool.run_until(incoming.next()).unwrap();
        assert!(matches!(
            first,
            Incoming::Update { update: Update::AgentMessage(Content::Text(ref t)), .. } if t == "どうも"
        ));
        let Incoming::Call { id, call } = pool.run_until(incoming.next()).unwrap() else {
            panic!("call");
        };
        assert!(matches!(call, AgentCall::ReadTextFile { ref path, .. } if path == "/a.txt"));
        agent.respond(id, Ok(json!({ "content": "中身" })));
        assert_eq!(pool.run_until(prompt), StopReason::EndTurn);
    }

    #[test]
    fn errors_keep_their_code() {
        let mut pool = LocalPool::new();
        let (link, spawn, mut from_client, to_client) = fake_agent(&pool);
        let (incoming_tx, _incoming) = mpsc::unbounded();
        pool.spawner()
            .spawn(async move {
                let msg: Value = serde_json::from_slice(&from_client.next().await.unwrap()).unwrap();
                to_client
                    .unbounded_send(line(
                        json!({ "jsonrpc": "2.0", "id": msg["id"], "result": { "protocolVersion": 1 } }),
                    ))
                    .unwrap();
                let msg: Value = serde_json::from_slice(&from_client.next().await.unwrap()).unwrap();
                to_client
                    .unbounded_send(line(json!({
                        "jsonrpc": "2.0", "id": msg["id"],
                        "error": { "code": -32000, "message": "Authentication required" }
                    })))
                    .unwrap();
            })
            .unwrap();
        let agent = pool.run_until(Agent::connect(link, incoming_tx, spawn)).unwrap();
        let err = pool.run_until(agent.new_session(Path::new("/p"))).unwrap_err();
        assert!(err.downcast_ref::<RpcError>().unwrap().is_auth_required());
    }

    #[test]
    fn uris_are_encoded() {
        assert_eq!(path_to_uri(Path::new("/a b/日.rs")), "file:///a%20b/%E6%97%A5.rs");
        assert_eq!(path_to_uri(Path::new("C:\\x\\y.rs")), "file:///C:/x/y.rs");
    }
}
