//! デバッグアダプターとのつながり（1 回のデバッグ）。

use std::{
    collections::HashMap,
    future::Future,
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

/// アダプターとのつながり。アダプターの起動と読み書きは、ほか（ホスト）が受け持つ。
pub struct Link {
    /// メッセージ（JSON）を 1 つ送る。
    pub send: Box<dyn Fn(Vec<u8>) + Send + Sync>,
    /// アダプターからのメッセージ（JSON）。アダプターが終わると閉じる。
    pub incoming: futures::stream::BoxStream<'static, Vec<u8>>,
    /// アダプターを止める。
    pub stop: Box<dyn Fn() + Send + Sync>,
}

/// 読み込みの Future を動かしてもらうための入れ物（実行のしかたは呼び出し側が決める）。
pub type Spawn = Box<dyn FnOnce(Pin<Box<dyn Future<Output = ()> + Send>>)>;

/// アダプターの起動方法（拡張機能の `contributes.debuggers`）。
#[derive(Clone, Debug, PartialEq)]
pub struct AdapterConfig {
    /// デバッガーの種類（`type`。launch.json の `type` と同じ）。
    pub kind: String,
    pub command: String,
    pub args: Vec<String>,
}

/// アダプターからのイベント。アダプターが終わったら `event` が `"adapterExited"` のものを 1 つ送る。
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub event: String,
    pub body: Value,
}

type Pending = Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value, String>>>>>;

/// 1 回のデバッグ（アダプターとのつながり）。
pub struct Session {
    pub config: AdapterConfig,
    /// `initialize` の応答（アダプターができること）。
    pub capabilities: Value,
    send: Arc<dyn Fn(Vec<u8>) + Send + Sync>,
    stop: Box<dyn Fn() + Send + Sync>,
    pending: Pending,
    seq: Arc<AtomicI64>,
    /// `initialized` イベントが届いたら閉じる（[`Session::start`] が待つ）。
    initialized: Mutex<Option<oneshot::Receiver<()>>>,
}

impl Session {
    /// つながったアダプターに `initialize` まで済ませる。イベントは `events` へ送る。
    pub async fn connect(
        config: AdapterConfig,
        link: Link,
        events: UnboundedSender<Event>,
        spawn: Spawn,
    ) -> anyhow::Result<Session> {
        let Link {
            send,
            mut incoming,
            stop,
        } = link;
        let send: Arc<dyn Fn(Vec<u8>) + Send + Sync> = Arc::from(send);
        let pending: Pending = Arc::default();
        let seq = Arc::new(AtomicI64::new(1));
        let (initialized_tx, initialized_rx) = oneshot::channel::<()>();
        {
            let mut initialized_tx = Some(initialized_tx);
            let pending = pending.clone();
            let send = send.clone();
            let seq = seq.clone();
            let kind = config.kind.clone();
            spawn(Box::pin(async move {
                while let Some(body) = incoming.next().await {
                    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
                        continue;
                    };
                    match msg.get("type").and_then(Value::as_str) {
                        Some("response") => {
                            let Some(id) = msg.get("request_seq").and_then(Value::as_i64) else {
                                continue;
                            };
                            let result = if msg.get("success").and_then(Value::as_bool) == Some(true) {
                                Ok(msg.get("body").cloned().unwrap_or(Value::Null))
                            } else {
                                Err(error_message(&msg))
                            };
                            if let Some(tx) = pending.lock().expect("pending").remove(&id) {
                                let _ = tx.send(result);
                            }
                        }
                        Some("event") => {
                            let event = msg.get("event").and_then(Value::as_str).unwrap_or_default().to_string();
                            let body = msg.get("body").cloned().unwrap_or(Value::Null);
                            if event == "initialized"
                                && let Some(tx) = initialized_tx.take()
                            {
                                let _ = tx.send(());
                            }
                            let _ = events.unbounded_send(Event { event, body });
                        }
                        // アダプターからの要求（runInTerminal など）。まだ扱わないので断る。
                        Some("request") => {
                            let command = msg.get("command").and_then(Value::as_str).unwrap_or_default();
                            let reply = json!({
                                "seq": seq.fetch_add(1, Ordering::Relaxed),
                                "type": "response",
                                "request_seq": msg.get("seq").cloned().unwrap_or(Value::Null),
                                "command": command,
                                "success": false,
                                "message": format!("Nucleus は `{command}` にまだ対応していない"),
                            });
                            send(serde_json::to_vec(&reply).expect("json"));
                        }
                        _ => {}
                    }
                }
                log::info!("デバッグアダプター `{kind}` の出力が終わった");
                for (_, tx) in pending.lock().expect("pending").drain() {
                    let _ = tx.send(Err("デバッグアダプターが終わった".into()));
                }
                let _ = events.unbounded_send(Event {
                    event: "adapterExited".into(),
                    body: Value::Null,
                });
            }));
        }
        let mut session = Session {
            config,
            capabilities: Value::Null,
            send,
            stop,
            pending,
            seq,
            initialized: Mutex::new(Some(initialized_rx)),
        };
        let args = json!({
            "clientID": "nucleus",
            "clientName": "Nucleus",
            "adapterID": session.config.kind,
            "locale": "ja",
            "linesStartAt1": true,
            "columnsStartAt1": true,
            "pathFormat": "path",
            "supportsVariableType": true,
            "supportsVariablePaging": false,
            "supportsRunInTerminalRequest": false,
            "supportsProgressReporting": false,
        });
        session.capabilities = session.request("initialize", args).await?;
        Ok(session)
    }

    /// 要求を送り、応答の `body` を待つ（失敗はアダプターの文言のエラー）。
    pub fn request(&self, command: &str, arguments: Value) -> impl Future<Output = anyhow::Result<Value>> + use<> {
        let id = self.seq.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().expect("pending").insert(id, tx);
        let msg = json!({ "seq": id, "type": "request", "command": command, "arguments": arguments });
        (self.send)(serde_json::to_vec(&msg).expect("json"));
        let command = command.to_string();
        async move {
            rx.await
                .map_err(|_| anyhow!("{command}: 応答がない"))?
                .map_err(|e| anyhow!("{command}: {e}"))
        }
    }

    /// デバッグを始める: `launch`（か `attach`）を送り、`initialized` を待ってブレークポイント
    /// （ファイルの場所と 1 から数えた行）と `configurationDone` を送ってから、`launch` の応答を待つ。
    /// 返すのはファイルごとのブレークポイント（アダプターが確かめたもの）。
    pub async fn start(
        &self,
        request: &str,
        configuration: Value,
        breakpoints: Vec<(String, Vec<i64>)>,
    ) -> anyhow::Result<Vec<(String, Vec<crate::Breakpoint>)>> {
        let launch = self.request(request, configuration);
        let initialized = self
            .initialized
            .lock()
            .expect("initialized")
            .take()
            .ok_or_else(|| anyhow!("もう始めている"))?;
        // launch が先に失敗したら（プログラムが無いなど）、そのエラーを返す。
        let mut launch = Box::pin(launch);
        let launch_done = match futures::future::select(initialized, launch.as_mut()).await {
            futures::future::Either::Left((Ok(()), _)) => None,
            futures::future::Either::Left((Err(_), _)) => return Err(anyhow!("デバッグアダプターが終わった")),
            futures::future::Either::Right((result, _)) => Some(result?),
        };
        let mut verified = Vec::new();
        for (path, lines) in breakpoints {
            let body = self.set_breakpoints(&path, &lines).await?;
            verified.push((path, body));
        }
        if self.supports("supportsConfigurationDoneRequest") {
            self.request("configurationDone", Value::Null).await?;
        }
        if launch_done.is_none() {
            launch.await?;
        }
        Ok(verified)
    }

    /// ファイルのブレークポイントを置き換える（行は 1 から数える）。
    pub async fn set_breakpoints(&self, path: &str, lines: &[i64]) -> anyhow::Result<Vec<crate::Breakpoint>> {
        let args = json!({
            "source": { "path": path },
            "breakpoints": lines.iter().map(|l| json!({ "line": l })).collect::<Vec<_>>(),
            "lines": lines,
        });
        let body = self.request("setBreakpoints", args).await?;
        Ok(crate::items(&body, "breakpoints"))
    }

    /// アダプターができるか（`initialize` の応答の `supportsXxx`）。
    pub fn supports(&self, capability: &str) -> bool {
        self.capabilities.get(capability).and_then(Value::as_bool) == Some(true)
    }

    /// アダプターを止める。
    pub fn kill(&self) {
        (self.stop)();
    }
}

/// 失敗した応答の文言（`body.error.format` の `{name}` を `variables` で埋める。無ければ `message`）。
fn error_message(msg: &Value) -> String {
    if let Some(e) = msg.pointer("/body/error")
        && let Some(format) = e.get("format").and_then(Value::as_str)
    {
        let mut text = format.to_string();
        if let Some(vars) = e.get("variables").and_then(Value::as_object) {
            for (k, v) in vars {
                text = text.replace(&format!("{{{k}}}"), v.as_str().unwrap_or_default());
            }
        }
        return text;
    }
    msg.get("message")
        .and_then(Value::as_str)
        .unwrap_or("失敗した")
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use futures::{StreamExt as _, channel::mpsc::unbounded, executor::block_on};

    use super::*;

    /// 決まった応答を返す偽のアダプター。
    fn fake() -> (
        Link,
        mpsc::Receiver<Value>,
        futures::channel::mpsc::UnboundedSender<Vec<u8>>,
    ) {
        let (out_tx, out_rx) = mpsc::channel::<Value>();
        let (in_tx, in_rx) = unbounded::<Vec<u8>>();
        let link = Link {
            send: Box::new(move |b| {
                out_tx.send(serde_json::from_slice(&b).unwrap()).unwrap();
            }),
            incoming: in_rx.boxed(),
            stop: Box::new(|| {}),
        };
        (link, out_rx, in_tx)
    }

    #[test]
    fn requests_get_their_responses_and_events_are_passed_on() {
        let (link, sent, adapter) = fake();
        let (events_tx, mut events) = unbounded();
        let tasks = Arc::new(Mutex::new(Vec::new()));
        let t = tasks.clone();
        let spawn: Spawn = Box::new(move |f| t.lock().unwrap().push(f));
        let config = AdapterConfig {
            kind: "fake".into(),
            command: "fake".into(),
            args: vec![],
        };
        // 一度だけ動かして、読み込み役を出してもらい initialize を送らせる。
        let mut connect = Box::pin(Session::connect(config, link, events_tx, spawn));
        block_on(futures::future::poll_fn(|cx| {
            let _ = connect.as_mut().poll(cx);
            std::task::Poll::Ready(())
        }));
        let reader = tasks.lock().unwrap().pop().unwrap();
        let reply = |seq: i64, success: bool, body: Value| {
            serde_json::to_vec(
                &json!({ "type": "response", "request_seq": seq, "success": success, "body": body, "message": "no" }),
            )
            .unwrap()
        };
        std::thread::spawn(move || block_on(reader));
        // initialize の応答と、イベントと、アダプターからの要求。
        adapter
            .unbounded_send(reply(1, true, json!({ "supportsConfigurationDoneRequest": true })))
            .unwrap();
        let session = block_on(connect).unwrap();
        assert_eq!(sent.recv().unwrap()["command"], "initialize");
        assert!(session.supports("supportsConfigurationDoneRequest"));
        assert!(!session.supports("supportsStepBack"));

        let threads = session.request("threads", Value::Null);
        assert_eq!(sent.recv().unwrap()["seq"], 2);
        adapter
            .unbounded_send(reply(2, true, json!({ "threads": [{ "id": 1, "name": "main" }] })))
            .unwrap();
        let body = block_on(threads).unwrap();
        assert_eq!(body["threads"][0]["name"], "main");

        let failing = session.request("evaluate", json!({ "expression": "x" }));
        sent.recv().unwrap();
        adapter
            .unbounded_send(
                serde_json::to_vec(&json!({ "type": "response", "request_seq": 3, "success": false,
                    "body": { "error": { "format": "{name} が無い", "variables": { "name": "x" } } } }))
                .unwrap(),
            )
            .unwrap();
        assert_eq!(block_on(failing).unwrap_err().to_string(), "evaluate: x が無い");

        adapter
            .unbounded_send(
                serde_json::to_vec(&json!({ "type": "event", "event": "stopped", "body": { "threadId": 1 } })).unwrap(),
            )
            .unwrap();
        let e = block_on(events.next()).unwrap();
        assert_eq!((e.event.as_str(), e.body["threadId"].as_i64()), ("stopped", Some(1)));

        adapter
            .unbounded_send(
                serde_json::to_vec(&json!({ "type": "request", "seq": 9, "command": "runInTerminal" })).unwrap(),
            )
            .unwrap();
        let r = sent.recv().unwrap();
        assert_eq!(
            (r["request_seq"].as_i64(), r["success"].as_bool()),
            (Some(9), Some(false))
        );

        drop(adapter);
        assert_eq!(block_on(events.next()).unwrap().event, "adapterExited");
    }
}
