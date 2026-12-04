//! 実物の debugpy（Python のデバッグアダプター）と、ホスト（host::local）越しにデバッグする:
//! ブレークポイントで止まり、呼び出し履歴と変数が読め、最後まで動かせるか（debugpy がなければスキップ）。
#![allow(clippy::disallowed_methods)] // テストでは python を直接動かしてよい

use std::time::Duration;

use dap::{AdapterConfig, Link, Session};
use futures::StreamExt as _;
use serde_json::json;

#[test]
fn debugs_a_python_program_with_debugpy() {
    let installed = std::process::Command::new("python3")
        .args(["-c", "import debugpy"])
        .output()
        .is_ok_and(|o| o.status.success());
    if !installed {
        eprintln!("debugpy がないのでスキップ");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("main.py");
    std::fs::write(&program, "x = 1\ny = x + 1\nprint('y =', y)\n").unwrap();
    let program = program.to_string_lossy().into_owned();

    futures::executor::block_on(async {
        let client = host::local(&host::Host::new());
        let id = client
            .lsp_start(
                "python3".into(),
                vec!["-m".into(), "debugpy.adapter".into()],
                dir.path(),
            )
            .await
            .expect("starts");
        let incoming = client
            .subscribe_where(move |e| matches!(e, remote::Event::LspMessage { id: i, .. } if *i == id))
            .filter_map(|e| {
                futures::future::ready(match e {
                    remote::Event::LspMessage { body, .. } => Some(body),
                    _ => None,
                })
            })
            .boxed();
        let (c1, c2) = (client.clone(), client.clone());
        let link = Link {
            send: Box::new(move |body| c1.send(remote::Request::LspSend { id, body })),
            incoming,
            stop: Box::new(move || c2.send(remote::Request::LspStop { id })),
        };
        let spawn: dap::Spawn = Box::new(|fut| {
            std::thread::spawn(move || futures::executor::block_on(fut));
        });
        let (tx, mut events) = futures::channel::mpsc::unbounded();
        let config = AdapterConfig {
            kind: "debugpy".into(),
            command: "python3".into(),
            args: vec![],
        };
        let session = Session::connect(config, link, tx, spawn).await.expect("initializes");
        let verified = session
            .start(
                "launch",
                json!({
                    "program": program,
                    "console": "internalConsole",
                    "cwd": dir.path(),
                    "env": { "PYDEVD_DISABLE_FILE_VALIDATION": "1" },
                }),
                vec![(program.clone(), vec![2])],
            )
            .await
            .expect("launches");
        assert_eq!(verified[0].1.len(), 1);

        let mut next = async |name: &str| loop {
            let e = with_timeout(events.next(), Duration::from_secs(30))
                .await
                .flatten()
                .unwrap_or_else(|| panic!("`{name}` が届かない"));
            if e.event == name {
                return e;
            }
        };
        let stopped = next("stopped").await;
        let thread = stopped.body["threadId"].as_i64().expect("thread id");
        let threads = session.request("threads", json!({})).await.unwrap();
        assert!(!dap::items::<dap::Thread>(&threads, "threads").is_empty());
        let trace = session
            .request("stackTrace", json!({ "threadId": thread, "levels": 20 }))
            .await
            .unwrap();
        let frames: Vec<dap::StackFrame> = dap::items(&trace, "stackFrames");
        assert_eq!(frames[0].line, 2, "{frames:?}");
        let scopes = session
            .request("scopes", json!({ "frameId": frames[0].id }))
            .await
            .unwrap();
        let scopes: Vec<dap::Scope> = dap::items(&scopes, "scopes");
        let vars = session
            .request(
                "variables",
                json!({ "variablesReference": scopes[0].variables_reference }),
            )
            .await
            .unwrap();
        let vars: Vec<dap::Variable> = dap::items(&vars, "variables");
        assert!(vars.iter().any(|v| v.name == "x" && v.value == "1"), "{vars:?}");

        session
            .request("continue", json!({ "threadId": thread }))
            .await
            .unwrap();
        let mut output = String::new();
        loop {
            let e = next_any(&mut events).await;
            match e.event.as_str() {
                "output" => output.push_str(e.body["output"].as_str().unwrap_or_default()),
                "terminated" => break,
                _ => {}
            }
        }
        assert!(output.contains("y = 2"), "{output}");
        let _ = session.request("disconnect", json!({})).await;
        session.kill();
    });
}

async fn next_any(events: &mut futures::channel::mpsc::UnboundedReceiver<dap::Event>) -> dap::Event {
    with_timeout(events.next(), Duration::from_secs(30))
        .await
        .flatten()
        .expect("イベントが届かない")
}

async fn with_timeout<T>(f: impl std::future::Future<Output = T>, d: Duration) -> Option<T> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        std::thread::sleep(d);
        let _ = tx.send(());
    });
    match futures::future::select(Box::pin(f), rx).await {
        futures::future::Either::Left((v, _)) => Some(v),
        futures::future::Either::Right(_) => None,
    }
}
