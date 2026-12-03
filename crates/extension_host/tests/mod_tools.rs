//! 公式の Horizon / Sunrise Mod Tools（WASM、API 1.6.0）を実際に動かす。
//! 一時フォルダに Sunrise のコードの Mod と SDK のひな形を作り、実行の構成・補完・hook・GUI エディタを試す。

use std::sync::{Arc, Mutex};

use extension_host::{
    HostContext, Manifest, UiRequest,
    runtime::{self, WasmExtension},
    ui::{Kind, UiEvent},
};
use futures::{StreamExt, executor::block_on};

const WASM: &[u8] = include_bytes!("../../../extensions-src/mod-tools/package/mod_tools.wasm");
const MANIFEST: &str = include_str!("../../../extensions-src/mod-tools/package/extension.yaml");

#[derive(Default)]
struct Ui {
    run_configs: Vec<(Vec<String>, String)>,
    opened: Vec<String>,
    inserted: Vec<String>,
    picks: Vec<(String, Vec<String>)>,
}

fn fake_ui(rx: futures::channel::mpsc::UnboundedReceiver<UiRequest>) -> Arc<Mutex<Ui>> {
    let ui = Arc::new(Mutex::new(Ui::default()));
    let out = ui.clone();
    std::thread::spawn(move || {
        let mut rx = rx;
        while let Some(req) = block_on(rx.next()) {
            match req {
                UiRequest::SetRunConfigs { items, selected, .. } => ui
                    .lock()
                    .unwrap()
                    .run_configs
                    .push((items.into_iter().map(|c| c.key).collect(), selected)),
                UiRequest::OpenFile { path, .. } => ui.lock().unwrap().opened.push(path.display().to_string()),
                UiRequest::InsertText { text, reply } => {
                    ui.lock().unwrap().inserted.push(text);
                    let _ = reply.send(Ok(()));
                }
                UiRequest::QuickPick {
                    placeholder,
                    items,
                    reply,
                    ..
                } => {
                    ui.lock()
                        .unwrap()
                        .picks
                        .push((placeholder, items.into_iter().map(|c| c.key).collect()));
                    let _ = reply.send(None);
                }
                UiRequest::PickFolder { reply, .. } => {
                    let _ = reply.send(None);
                }
                _ => {}
            }
        }
    });
    out
}

const HOOKS_RS: &str = r#"
/// The game's moments.
pub trait Hooks: Send + Sync {
    /// A player joined the server.
    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        let _ = (host, event);
    }

    /// A screen finished building its widgets.
    fn screen_init_post(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenInitPostEvent<'_>,
    ) {}
}
"#;

fn project() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let w = |p: &str, s: &str| {
        let path = d.path().join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, s).unwrap();
    };
    w(
        "sunrise-mod.toml",
        "id = \"greeter\"\nname = \"Greeter\"\nversion = \"0.1.0\"\n\n[native]\nsunrise = \"0000000000000000000000000000000000000000\"\n",
    );
    w("src/lib.rs", "#[mod_api::sunrise_mod]\nimpl Hooks for Greeter {\n}\n");
    w(".sunrise/sdk/api/crates/sunrise-mod-api/src/hooks.rs", HOOKS_RS);
    w(
        ".sunrise/sdk/surface.json",
        r#"{"schema":1,"records":[{"id":"hook:player_logged_in","doc":"Joined.","side":"server","counterparts":{"neoforge":"PlayerEvent.PlayerLoggedInEvent"}}]}"#,
    );
    w("assets/greeter/textures/block/glow.png", "png");
    w("assets/greeter/models/block/glow.json", "{}");
    d
}

fn start(root: &std::path::Path) -> (WasmExtension, Arc<Mutex<Ui>>) {
    let manifest = Manifest::from_yaml(MANIFEST).unwrap();
    assert!(manifest.validate().is_empty(), "{:?}", manifest.validate());
    let (host, rx) = HostContext::new();
    host.set_workspace_root(Some(root.to_path_buf()));
    let ui = fake_ui(rx);
    let (ext, ready) = runtime::spawn(manifest, Arc::from(WASM), host);
    block_on(ready).unwrap().expect("activate");
    (ext, ui)
}

fn wait(mut f: impl FnMut() -> bool) {
    for _ in 0..200 {
        if f() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn query(ext: &WasmExtension, view: &str, path: &str, text: &str) -> extension_host::ui::QueryResult {
    let line = text.lines().count().saturating_sub(1);
    let column = text.lines().last().unwrap_or("").chars().count();
    let json = serde_json::json!({"line": line, "column": column, "text": text, "trigger": null}).to_string();
    block_on(ext.query(view, path, json)).unwrap().unwrap()
}

#[test]
fn run_configs_completion_and_hooks() {
    let d = project();
    let (ext, ui) = start(d.path());
    wait(|| !ui.lock().unwrap().run_configs.is_empty());
    let (keys, selected) = ui.lock().unwrap().run_configs[0].clone();
    assert_eq!(keys, ["run", "check", "build", "$settings"]);
    assert_eq!(selected, "run");

    // マニフェストのキー。
    let r = query(&ext, "$complete", "sunrise-mod.toml", "id = \"greeter\"\nsi");
    assert!(r.completions.iter().any(|c| c.label == "side"), "{:?}", r.completions);
    // データの JSON の ID（プロジェクトのファイルから）。
    let r = query(
        &ext,
        "$complete",
        "assets/greeter/models/block/glow.json",
        "{\n  \"textures\": {\n    \"all\": \"gre",
    );
    assert!(
        r.completions.iter().any(|c| c.label == "greeter:block/glow"),
        "{:?}",
        r.completions
    );
    // Rust: `impl Hooks` の中の `fn ` で hook（SDK のソースから、引数の型もそのまま）。
    let r = query(
        &ext,
        "$complete",
        "src/lib.rs",
        "#[mod_api::sunrise_mod]\nimpl Hooks for Greeter {\n    fn pla",
    );
    let hook = r
        .completions
        .iter()
        .find(|c| c.label == "player_logged_in")
        .expect("hook");
    assert_eq!(
        hook.detail.as_deref(),
        Some("fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>)")
    );
    // ホバー: surface.json の NeoForge での名前。
    let r = query(&ext, "$hover", "src/lib.rs", "    fn player_logged_in");
    assert!(r.hover.unwrap().contains("PlayerEvent.PlayerLoggedInEvent"));

    // hook を探す → 選ぶと入れる。
    block_on(ext.run_command("mod-tools.find-hook")).unwrap().unwrap();
    wait(|| !ui.lock().unwrap().picks.is_empty());
    assert_eq!(ui.lock().unwrap().picks[0].1, ["player_logged_in", "screen_init_post"]);
    block_on(ext.ui_event("$quickpick", "hook", UiEvent::Submit("screen_init_post".into())))
        .unwrap()
        .unwrap();
    wait(|| !ui.lock().unwrap().inserted.is_empty());
    assert_eq!(
        ui.lock().unwrap().inserted[0],
        "fn screen_init_post(&self, host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {\n        \n    }"
    );

    // 作成のフォームは描ける。
    let r = block_on(ext.render("new@form")).unwrap().unwrap();
    runtime::validate_tree(&r.nodes).unwrap();
    assert!(r.fields.contains_key("platform") && r.fields.contains_key("kind"));
}

#[test]
fn gui_editor_places_saves_and_generates() {
    let d = project();
    let (ext, ui) = start(d.path());
    // 新しい配置（雛形から）。
    block_on(ext.ui_event("$quickpick", "new-screen", UiEvent::Submit("machine".into())))
        .unwrap()
        .unwrap();
    let file = d.path().join("gui/machine.screen.json");
    assert!(file.exists());
    wait(|| !ui.lock().unwrap().opened.is_empty());

    let view = "screen@gui/machine.screen.json";
    let ev = |key: &str, e: UiEvent| block_on(ext.ui_event(view, key, e)).unwrap().unwrap();
    ev("$tab", UiEvent::Toggle(true));
    ev(
        "canvas",
        UiEvent::Change(r#"{"resize":{"width":800,"height":600}}"#.into()),
    );
    let r = block_on(ext.render(view)).unwrap().unwrap();
    runtime::validate_tree(&r.nodes).unwrap();
    assert_eq!(r.panes.get("palette"), Some(&220.0));
    assert_eq!(r.panes.get("props"), Some(&250.0));
    assert!(
        r.nodes
            .iter()
            .any(|n| matches!(&n.kind, Kind::Canvas(c) if c.key == "canvas"))
    );
    // スロットの絵（四角形）と題の文字。
    let Kind::Canvas(c) = &r
        .nodes
        .iter()
        .find(|n| matches!(&n.kind, Kind::Canvas(_)))
        .unwrap()
        .kind
    else {
        unreachable!()
    };
    assert!(c.rects.len() > 100);
    assert!(r.texts["canvas"].iter().any(|t| t.spans[0].text == "container.machine"));

    // ボタンを選んでから画面を押すと置かれる。倍率は 800×600 に 176×166 が入る 3 倍、左上は (136, 51)。
    ev("add:button", UiEvent::Click);
    let down = |x: f32, y: f32, kind| {
        UiEvent::Pointer(extension_host::ui::PointerEvent {
            kind,
            x,
            y,
            height: 600.0,
        })
    };
    use extension_host::ui::PointerKind;
    ev("canvas", down(136.0 + 3.0 * 10.0, 51.0 + 3.0 * 60.0, PointerKind::Down));
    ev("canvas", down(136.0 + 3.0 * 10.0, 51.0 + 3.0 * 60.0, PointerKind::Up));
    // 属性で名前を変える。
    ev("p:id", UiEvent::Change("start".into()));
    ev("p:text", UiEvent::Change("gui.greeter.start".into()));
    // ドラッグで動かす（3 倍なので 90px が 30 画素。真ん中が炎の右端 70 にそろう位置）。
    ev("canvas", down(136.0 + 3.0 * 15.0, 51.0 + 3.0 * 65.0, PointerKind::Down));
    ev(
        "canvas",
        down(136.0 + 3.0 * 15.0 + 90.0, 51.0 + 3.0 * 65.0, PointerKind::Drag),
    );
    ev(
        "canvas",
        down(136.0 + 3.0 * 15.0 + 90.0, 51.0 + 3.0 * 65.0, PointerKind::Up),
    );
    ev("$save", UiEvent::Click);
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let start = saved["widgets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == "start")
        .unwrap();
    assert_eq!(
        (start["type"].as_str(), start["x"].as_i64(), start["y"].as_i64()),
        (Some("button"), Some(40), Some(60))
    );
    assert_eq!(start["text"], "gui.greeter.start");

    // 元に戻す（Ctrl+Z）で動かす前に。
    ev(
        "canvas",
        UiEvent::Change(r#"{"key":{"key":"z","ctrl":true,"shift":false,"alt":false}}"#.into()),
    );
    ev("$save", UiEvent::Click);
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let start = saved["widgets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == "start")
        .unwrap();
    assert_eq!(start["x"].as_i64(), Some(10));

    // コードを作る（Sunrise のコードの Mod なので widgets の Rust）。
    ev("generate", UiEvent::Click);
    let code = std::fs::read_to_string(d.path().join("src/screens/machine.rs")).unwrap();
    assert!(
        code.contains("Text::translate(\"gui.greeter.start\", vec![])"),
        "{code}"
    );
    assert!(code.contains("move |_state, host| on_click(\"start\", host)"));

    // プレビュー: スロットにダミーのアイテムを置く。
    ev("preview", UiEvent::Click);
    ev("dummy:diamond", UiEvent::Click);
    // input スロット（55, 16）の中。
    ev("canvas", down(136.0 + 3.0 * 60.0, 51.0 + 3.0 * 20.0, PointerKind::Down));
    let r = block_on(ext.render(view)).unwrap().unwrap();
    assert!(
        r.texts["canvas"].iter().any(|t| t.spans[0].text == "D"),
        "the diamond is drawn"
    );
}

/// Horizon のコードの Mod で、PlutoLib のソースが `target/pluto-lib/` にある（リリースから取ってきた後）。
fn pluto_project() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let w = |p: &str, s: &str| {
        let path = d.path().join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, s).unwrap();
    };
    w(
        "horizon-mixin.toml",
        "[mod]\nid = \"greeter\"\nversion = \"0.1.0\"\n\n[api]\npath = \"api\"\n\n[dependencies]\npluto_lib = \"^0.1\"\n",
    );
    w("api/src/lib.rs", "pub fn hooks() {}\n");
    w(
        "target/pluto-lib/release.json",
        r#"{"tag": "pluto-lib-v0.1.0", "version": "0.1.0", "horizon": "441f"}"#,
    );
    w(
        "target/pluto-lib/api/src/lib.rs",
        "mod exports;\npub mod pure;\npub use crate::exports::*;\n",
    );
    w(
        "target/pluto-lib/api/src/exports.rs",
        "pub use crate::pure::networking_api_v1::{self, PlayerConnection, ServerPlayConnectionEvents};\n",
    );
    w("target/pluto-lib/api/src/pure/mod.rs", "pub mod networking_api_v1;\n");
    w(
        "target/horizon-dev/pluto-lib-v0.1.0/pluto_lib/horizon-native.json",
        r#"{"schema": 1, "id": "pluto_lib", "version": "0.1.0"}"#,
    );
    w(
        "target/pluto-lib/api/src/pure/networking_api_v1.rs",
        "/// What a connection callback receives.\npub struct PlayerConnection;\n\n/// Fabric: `ServerPlayConnectionEvents`.\npub struct ServerPlayConnectionEvents;\n\nimpl ServerPlayConnectionEvents {\n    /// A player has joined the server.\n    pub const JOIN: &'static Event<PlayerConnection, ()> = &JOIN;\n}\n",
    );
    d
}

#[test]
fn pluto_events_completion_and_hover() {
    let d = pluto_project();
    let (ext, ui) = start(d.path());

    // PlutoLib のイベントを探す → 選ぶと登録の形を入れる（`use` が要らない形）。
    block_on(ext.run_command("mod-tools.find-pluto-event"))
        .unwrap()
        .unwrap();
    wait(|| !ui.lock().unwrap().picks.is_empty());
    let (placeholder, keys) = ui.lock().unwrap().picks[0].clone();
    assert!(placeholder.contains("0.1.0"), "{placeholder}");
    assert_eq!(keys, ["ServerPlayConnectionEvents::JOIN"]);
    block_on(ext.ui_event(
        "$quickpick",
        "pluto-event",
        UiEvent::Submit("ServerPlayConnectionEvents::JOIN".into()),
    ))
    .unwrap()
    .unwrap();
    wait(|| !ui.lock().unwrap().inserted.is_empty());
    assert_eq!(
        ui.lock().unwrap().inserted[0],
        "pluto_lib::ServerPlayConnectionEvents::JOIN.register(|player_connection| {\n        \n    });"
    );

    // `pluto_lib::` の後ろと、イベントの名前の補完。
    let r = query(&ext, "$complete", "api/src/lib.rs", "fn x() {\n    pluto_lib::Ser");
    assert!(
        r.completions.iter().any(|c| c.label == "ServerPlayConnectionEvents"),
        "{:?}",
        r.completions
    );
    let r = query(
        &ext,
        "$complete",
        "api/src/lib.rs",
        "    pluto_lib::ServerPlayConnectionEvents::J",
    );
    let join = r.completions.iter().find(|c| c.label == "JOIN").expect("JOIN");
    assert!(
        join.insert_text
            .as_deref()
            .unwrap()
            .starts_with("pluto_lib::ServerPlayConnectionEvents::JOIN.register(")
    );
    // ホバー: ソースの説明。
    let text = "    pluto_lib::ServerPlayConnectionEvents::JOIN";
    let r = query(&ext, "$hover", "api/src/lib.rs", text);
    assert!(r.hover.unwrap().contains("has joined"));
}

#[test]
fn build_and_run_stages_pluto_and_follows_settings() {
    let d = pluto_project();
    let (ext, ui) = start(d.path());
    wait(|| !ui.lock().unwrap().run_configs.is_empty());
    let (keys, selected) = ui.lock().unwrap().run_configs[0].clone();
    assert_eq!(keys, ["run", "build", "$settings"]);
    assert_eq!(selected, "run");

    // 設定（ワールド）を変えると保存され、構成が作り直される。
    block_on(ext.ui_event("run@settings", "world", UiEvent::Change("Test World".into())))
        .unwrap()
        .unwrap();
    let saved = std::fs::read_to_string(d.path().join(".nucleus/mod-tools.json")).unwrap();
    assert!(saved.contains("Test World"), "{saved}");
    let r = block_on(ext.render("run@settings")).unwrap().unwrap();
    runtime::validate_tree(&r.nodes).unwrap();
    assert!(r.fields.contains_key("profile"));

    // ▶: Mod を PlutoLib の隣に写してから、native-build（dev）→ play。写すのは .hnmod に入るものだけ。
    let _ = block_on(ext.run_command("mod-tools.run")).unwrap();
    let staged = d.path().join("target/horizon-dev/pluto-lib-v0.1.0/greeter");
    assert!(staged.join("horizon-mixin.toml").is_file());
    assert!(staged.join("api/src/lib.rs").is_file());
    assert!(!staged.join("target").exists());
    assert!(!staged.join(".nucleus").exists());
}
