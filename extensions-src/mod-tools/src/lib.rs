//! 公式の Horizon / Sunrise Mod Tools（API 1.6.0）。
//!
//! - 新しい Mod を作るフォーム（エディタのタブ）。作るのは公式の道具（`cargo sunrise-mod new` など）。
//! - タイトルバーの実行の構成（check・build・run）。出力は出力パネル、エラーは問題パネル。
//! - hook を探して入れる（SDK の `trait Hooks` と `surface.json` から）。
//! - 補完とホバー: マニフェストのキー、データの JSON の ID（プロジェクトのファイルから）、Rust の hook の名前。
//! - GUI エディタ（`*.screen.json`）: 部品を置いて、Horizon のメニューの型と Sunrise の画面のコードを書き出す。
//! - PlutoLib: 使うと決めたらリリースページから対応した版を取って入れ、そのソースからイベントを探す・補完する（`pluto.rs`）。
//!
//! `build.sh` で WASM にして extensions/nucleus.mod-tools/ に置く。

use std::{cell::RefCell, collections::HashMap};

use nucleus_extension_api::{
    Extension, WorkspaceEvent, export_extension, host,
    ui::{El, TextQuery, UiEvent, complete, hover, text},
};

pub mod complete;
pub mod hooks;
pub mod newmod;
pub mod pluto;
pub mod project;
pub mod run;
pub mod runset;
pub mod screen;

use complete::Index;
use hooks::Hook;
use newmod::NewMod;
use project::{Platform, Project};
use run::Runner;
use screen::{Editor, model::Widget};

#[derive(Default)]
struct State {
    project: Option<Project>,
    newmod: NewMod,
    runner: Runner,
    /// SDK の hook（使うときに読む）。
    hooks: Option<Vec<Hook>>,
    /// プロジェクトの中の名前（使うときに読む）。
    index: Option<Index>,
    /// GUI エディタのタブ（`screen@<path>` ごと）。
    screens: HashMap<String, Editor>,
    /// 前に出ている GUI エディタ。
    active_screen: Option<String>,
    /// PlutoLib の API（`target/pluto-lib/` から読む。`Some(None)` は読んでみて無かった）。
    pluto: Option<Option<pluto::Api>>,
    /// PlutoLib を取って入れている途中。
    setup: Option<pluto::Setup>,
    /// 実行の設定（タブ `run@settings`）。
    runset: runset::Form,
}

impl State {
    fn hooks(&mut self) -> &[Hook] {
        let sunrise = self.project.as_ref().is_some_and(|p| p.platform == Platform::Sunrise);
        self.hooks
            .get_or_insert_with(|| if sunrise { hooks::load() } else { Vec::new() })
    }

    fn index(&mut self) -> &Index {
        self.index.get_or_insert_with(Index::build)
    }

    fn refresh_project(&mut self) {
        let p = project::detect();
        if p != self.project {
            self.project = p;
            self.hooks = None;
            self.index = None;
            self.pluto = None;
            self.runset.settings = runset::RunSettings::load();
        }
        self.publish_runs();
        // PlutoLib を使うと書いてあるのに、ソースが無い（`cargo clean` の後や、別の PC で開いた）: 補完のために取り直す。
        // ゲームに入れるのは、使う人が決めたときだけ。
        if self.project.as_ref().is_some_and(|p| p.pluto) && self.setup.is_none() && self.pluto_api().is_none() {
            self.start_pluto("", false);
        }
    }

    /// ▶ の構成（設定と、Horizon のコードの Mod なら依存と並べるフォルダから）。
    fn run_configs(&self) -> Vec<run::Config> {
        let Some(p) = &self.project else { return Vec::new() };
        let (folder, blocked) = if p.platform == Platform::Horizon && p.native {
            match pluto::dev_folder(p.pluto) {
                Ok(f) => (f, None),
                Err(e) => (".".to_string(), Some(e)),
            }
        } else {
            (".".to_string(), None)
        };
        let mut list = run::configs(p, &self.runset.settings, &folder);
        if let Some(b) = blocked {
            for c in &mut list {
                c.blocked.get_or_insert(b.clone());
            }
        }
        list
    }

    fn publish_runs(&mut self) {
        let list = self.run_configs();
        self.runner.publish(&list);
    }

    /// 構成を動かす。Horizon のコードの Mod は、先に依存と並べたフォルダへ写す。
    fn start_run(&mut self, key: &str) -> Result<(), String> {
        let p = self
            .project
            .clone()
            .ok_or("Open a Horizon or Sunrise mod project first.")?;
        let c = self
            .run_configs()
            .into_iter()
            .find(|c| c.key == key)
            .ok_or_else(|| format!("{} has no `{key}`.", p.platform.name()))?;
        if let Some(why) = &c.blocked {
            if why.contains("Run Settings") {
                runset::open(&mut self.runset);
            }
            return Err(why.clone());
        }
        if c.stage {
            let dir = c.steps[0].args[1].clone();
            pluto::stage(&dir, &p.id)?;
        }
        self.runner.start(c)
    }

    fn pluto_api(&mut self) -> Option<&pluto::Api> {
        if !self.project.as_ref().is_some_and(|p| p.pluto) {
            return None;
        }
        self.pluto.get_or_insert_with(|| pluto::Api::load("")).as_ref()
    }

    /// PlutoLib を取ってくる（`base` はプロジェクトのフォルダ、`""` は開いているフォルダ）。
    fn start_pluto(&mut self, base: &str, install: bool) {
        let (requirement, horizon) = host::read_file(&format!("{base}horizon-mixin.toml"))
            .map(|t| pluto::manifest_facts(&t))
            .unwrap_or_default();
        let setup = pluto::Setup {
            base: base.into(),
            // 新しい Mod のフォームが書いた仮の条件（`^0.1`）には縛られず、一番新しいものを選ぶ。
            // 開いている Mod で使う人が書いた条件は守る。
            requirement: if install && !base.is_empty() { None } else { requirement },
            horizon,
            install,
            ..Default::default()
        };
        if install {
            host::notify(host::NotificationLevel::Info, "Getting PlutoLib from its release page…");
        }
        setup.start();
        self.setup = Some(setup);
    }

    /// `$fetch` の答え（PlutoLib の取得の続き）。
    fn pluto_fetched(&mut self, key: &str, json: &str) {
        let Some(mut setup) = self.setup.take() else { return };
        let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
        let fail = |e: String| {
            host::notify(host::NotificationLevel::Error, &format!("PlutoLib: {e}"));
        };
        if let Some(e) = v["error"].as_str() {
            return fail(e.to_string());
        }
        match key {
            pluto::FETCH_RELEASES => {
                setup.candidates = pluto::candidates(v["body"].as_str().unwrap_or_default());
                if !setup.fetch_next() {
                    return fail(format!("no release of github.com/{} has pluto-lib.hnmod", pluto::REPO));
                }
            }
            pluto::FETCH_BUNDLE => {
                let bytes = match host::read_binary(&setup.download_path()) {
                    Ok(b) => b,
                    Err(e) => return fail(e),
                };
                let chosen = match setup.consider(&bytes, v["sha256"].as_str().unwrap_or_default()) {
                    Ok(Some(c)) => Some(c),
                    Ok(None) if setup.fetch_next() => {
                        self.setup = Some(setup);
                        return;
                    }
                    Ok(None) => setup.fallback.clone(),
                    Err(e) => return fail(e),
                };
                let Some((c, b)) = chosen else {
                    return fail(format!(
                        "no release matches pluto_lib = \"{}\" in horizon-mixin.toml",
                        setup.requirement.as_deref().unwrap_or("*")
                    ));
                };
                match setup.finish(&c, &b) {
                    Ok(what) => {
                        self.pluto = None;
                        self.publish_runs();
                        if setup.install {
                            host::notify(
                                host::NotificationLevel::Info,
                                &format!(
                                    "{what} is ready: completion, hover and \"Mod: Find PlutoLib Event…\". Installing it in the game…"
                                ),
                            );
                        }
                    }
                    Err(e) => fail(e),
                }
                return;
            }
            _ => {}
        }
        self.setup = Some(setup);
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static CLIPBOARD: RefCell<Vec<Widget>> = const { RefCell::new(Vec::new()) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// GUI エディタの部品のコピー（タブをまたいで使う）。
pub fn with_clipboard<R>(f: impl FnOnce(&mut Vec<Widget>) -> R) -> R {
    CLIPBOARD.with(|c| f(&mut c.borrow_mut()))
}

/// ステータスバー: 動いている構成（押すと止める）と、前に出ている GUI エディタの情報。
fn update_status(s: &State) {
    let mut items = Vec::new();
    if let Some(label) = &s.runner.running {
        items.push(host::StatusItem {
            key: "stop".into(),
            text: format!("{label} — stop"),
            tooltip: Some("Stop the running configuration".into()),
            icon: Some("square".into()),
        });
    }
    if let Some(ed) = s.active_screen.as_ref().and_then(|k| s.screens.get(k)) {
        items.extend(ed.status_items());
    }
    host::set_status(&items);
}

fn notify_err(r: Result<(), String>) {
    if let Err(e) = r {
        host::notify(host::NotificationLevel::Error, &e);
    }
}

/// hook を探す画面を出す。
fn find_hook(s: &mut State) -> Result<(), String> {
    match &s.project {
        Some(p) if p.platform == Platform::Sunrise && p.native => {}
        Some(p) if p.platform == Platform::Horizon => {
            return Err("Hook search reads the Sunrise SDK. Horizon trait mods implement horizon_client::mod_api::Hooks — rust-analyzer completes them.".into());
        }
        _ => return Err("Open a Sunrise code mod (with sunrise-mod.toml and [native]) to search its hooks.".into()),
    }
    if s.hooks().is_empty() {
        s.hooks = None;
        return Err("The SDK is not in .sunrise/sdk/ yet. Run \"Sunrise: Check\" once to fetch it.".into());
    }
    let items: Vec<host::Choice> = s
        .hooks()
        .iter()
        .map(|h| {
            let mut detail = h.summary();
            if !h.counterparts.is_empty() {
                if !detail.is_empty() {
                    detail.push_str("  ·  ");
                }
                detail.push_str(&h.counterparts.join(", "));
            }
            host::Choice {
                key: h.name.clone(),
                label: h.name.clone(),
                detail: (!detail.is_empty()).then_some(detail),
                icon: Some(match h.side.as_deref() {
                    Some("client") => "monitor".into(),
                    Some("server") => "box".into(),
                    _ => "code".into(),
                }),
            }
        })
        .collect();
    host::quick_pick(
        "hook",
        "Find a hook by name, description or its NeoForge / Fabric name",
        &items,
    );
    Ok(())
}

const TEMPLATES: &[(&str, &str, &str)] = &[
    (
        "machine",
        "Machine",
        "Input, fuel and result slots with an arrow and a flame (like a furnace)",
    ),
    ("chest", "Chest", "Three rows of nine slots"),
    ("empty", "Empty", "The player's inventory only"),
    ("settings", "Settings", "A text field and two buttons, no slots"),
];

/// 新しい GUI の配置を作って開く。
/// PlutoLib のイベントを探す画面を出す。
fn find_pluto_event(s: &mut State) -> Result<(), String> {
    match &s.project {
        Some(p) if p.platform == Platform::Horizon && p.native => {}
        _ => return Err("PlutoLib is for Horizon code mods (horizon-mixin.toml).".into()),
    }
    if !s.project.as_ref().is_some_and(|p| p.pluto) {
        return Err("This mod does not use PlutoLib yet. Run \"Mod: Add PlutoLib Dependency\" first.".into());
    }
    let Some(api) = s.pluto_api() else {
        if s.setup.is_none() {
            s.start_pluto("", false);
        }
        return Err("PlutoLib is being downloaded. Try again in a moment.".into());
    };
    let items: Vec<host::Choice> = api
        .events()
        .map(|e| {
            let arg = match &e.kind {
                pluto::Kind::Event { arg, .. } => arg.clone(),
                _ => String::new(),
            };
            let summary = e.summary();
            host::Choice {
                key: e.path(),
                label: e.path(),
                detail: Some(if summary.is_empty() {
                    format!("receives {arg}")
                } else {
                    format!("{summary}  ·  receives {arg}")
                }),
                icon: Some("zap".into()),
            }
        })
        .collect();
    host::quick_pick(
        "pluto-event",
        &format!(
            "Find a PlutoLib {} event by name, Fabric name or description",
            api.version
        ),
        &items,
    );
    Ok(())
}

fn new_screen(kind: &str) -> Result<(), String> {
    let taken: Vec<String> = host::list_dir("gui")
        .map(|v| v.into_iter().map(|e| e.name).collect())
        .unwrap_or_default();
    let name = (1..)
        .map(|n| {
            if n == 1 {
                kind.to_string()
            } else {
                format!("{kind}_{n}")
            }
        })
        .find(|n| !taken.contains(&format!("{n}.screen.json")))
        .unwrap_or_else(|| kind.to_string());
    let path = format!("gui/{name}.screen.json");
    host::write_file(&path, &screen::template(kind, &name).to_json())?;
    host::open_file(&path, None)
}

/// データの JSON を保存したとき: 無いテクスチャやモデルを問題にする。
fn check_refs(s: &mut State, path: &str) {
    if !path.starts_with("assets/") || !path.ends_with(".json") {
        return;
    }
    let Ok(text) = host::read_file(path) else { return };
    let own: Vec<String> = host::list_dir("assets")
        .map(|v| {
            v.into_iter()
                .filter(|e| e.is_dir && e.name != "minecraft" && e.name != "c")
                .map(|e| e.name)
                .collect()
        })
        .unwrap_or_default();
    let ix = s.index().clone();
    let items: Vec<host::Diagnostic> = complete::missing_refs(path, &text, &ix, &own)
        .into_iter()
        .map(|(line, c0, c1, message)| host::Diagnostic {
            line,
            column: c0,
            end_line: line,
            end_column: c1,
            severity: host::DiagnosticSeverity::Warning,
            message,
            source: Some("mod".into()),
        })
        .collect();
    host::set_diagnostics(path, &items);
}

struct ModTools;

impl Extension for ModTools {
    fn activate() -> Result<(), String> {
        with(|s| s.refresh_project());
        Ok(())
    }

    fn run_command(id: String) -> Result<(), String> {
        with(|s| {
            let r = match id.as_str() {
                "mod-tools.new" => {
                    newmod::open(&mut s.newmod);
                    Ok(())
                }
                "mod-tools.new-screen" => {
                    let items: Vec<host::Choice> = TEMPLATES
                        .iter()
                        .map(|(k, l, d)| host::Choice {
                            key: (*k).into(),
                            label: (*l).into(),
                            detail: Some((*d).into()),
                            icon: Some("layout-template".into()),
                        })
                        .collect();
                    host::quick_pick("new-screen", "Start the GUI layout from…", &items);
                    Ok(())
                }
                "mod-tools.find-hook" => find_hook(s),
                "mod-tools.find-pluto-event" => find_pluto_event(s),
                "mod-tools.run" => {
                    let key = s.runner.selected.clone();
                    s.start_run(&key)
                }
                "mod-tools.check" => s.start_run("check"),
                "mod-tools.build" => s.start_run("build"),
                "mod-tools.run-settings" => {
                    runset::open(&mut s.runset);
                    Ok(())
                }
                "mod-tools.stop" => {
                    host::stop_task(run::TASK);
                    Ok(())
                }
                "mod-tools.add-pluto" => match &s.project {
                    Some(p) if p.platform == Platform::Horizon && p.native => {
                        if s.setup.is_some() {
                            Err("PlutoLib is already being downloaded.".into())
                        } else {
                            // 取ってきた版で `[dependencies]` を書き、ランチャーでゲームに入れる。
                            s.start_pluto("", true);
                            Ok(())
                        }
                    }
                    _ => Err("PlutoLib is for Horizon code mods (horizon-mixin.toml).".into()),
                },
                _ => Err(format!("unknown command `{id}`")),
            };
            update_status(s);
            r
        })
    }

    fn on_event(event: WorkspaceEvent) {
        with(|s| {
            match event {
                WorkspaceEvent::RootChanged(_) => {
                    s.project = None;
                    s.refresh_project();
                }
                WorkspaceEvent::WindowFocused => {
                    // 外で足したテクスチャなど。
                    s.index = None;
                    for ed in s.screens.values_mut() {
                        ed.texture_version += 1;
                        ed.reload_from_disk();
                    }
                }
                WorkspaceEvent::FileSaved(path) => {
                    let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                    if matches!(
                        name.as_str(),
                        "sunrise-mod.toml" | "horizon-mod.toml" | "horizon-mixin.toml"
                    ) {
                        s.refresh_project();
                    }
                    if path.starts_with("assets/") || path.starts_with("data/") {
                        s.index = None;
                        check_refs(s, &path);
                    }
                    if path.ends_with(".screen.json")
                        && let Some(ed) = s.screens.get_mut(&format!("screen@{path}"))
                    {
                        ed.reload_from_disk();
                    }
                }
            }
            update_status(s);
        });
    }

    fn handle_ui_event(view: String, key: String, event: UiEvent) -> Result<(), String> {
        with(|s| {
            match view.as_str() {
                "$complete" => {
                    if let (Some(_), UiEvent::Submit(json)) = (&s.project, &event)
                        && let Some(q) = TextQuery::parse(json)
                    {
                        s.hooks();
                        s.index();
                        let mut items = complete::complete(
                            &key,
                            &q,
                            s.index.as_ref().expect("loaded"),
                            s.hooks.as_deref().unwrap_or_default(),
                        );
                        if key.ends_with(".rs")
                            && let Some(api) = s.pluto_api()
                        {
                            items.extend(pluto::complete(&q, api));
                        }
                        complete(&items);
                    }
                    return Ok(());
                }
                "$hover" => {
                    if let (Some(_), UiEvent::Submit(json)) = (&s.project, &event)
                        && let Some(q) = TextQuery::parse(json)
                    {
                        s.hooks();
                        let md = complete::hover(&key, &q, s.hooks.as_deref().unwrap_or_default()).or_else(|| {
                            key.ends_with(".rs")
                                .then(|| s.pluto_api().and_then(|api| pluto::hover(&q, api)))
                                .flatten()
                        });
                        if let Some(md) = md {
                            hover(&md);
                        }
                    }
                    return Ok(());
                }
                "$status" => match key.as_str() {
                    "stop" => host::stop_task(run::TASK),
                    "screen-size" => {
                        if let Some(ed) = s.active_screen.clone().and_then(|k| s.screens.get_mut(&k)) {
                            ed.fit();
                        }
                    }
                    _ => {}
                },
                "$run" => match event {
                    UiEvent::Change(k) if k == run::SETTINGS => {
                        runset::open(&mut s.runset);
                        s.publish_runs();
                    }
                    UiEvent::Change(k) => {
                        s.runner.selected = k;
                        s.publish_runs();
                    }
                    _ => notify_err(s.start_run(&key)),
                },
                "$task" => {
                    if let UiEvent::Submit(json) = event {
                        let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
                        let code = v["code"].as_i64().unwrap_or(-1) as i32;
                        let output = v["output"].as_str().unwrap_or_default();
                        match key.as_str() {
                            "new" => {
                                // PlutoLib を使うなら、作ったフォルダに取ってきて、ゲームに入れる。
                                if let Some(target) = newmod::finished(&mut s.newmod, code, output)
                                    && s.newmod.pluto
                                {
                                    s.start_pluto(&format!("{}/", target.trim_end_matches(['/', '\\'])), true);
                                }
                            }
                            pluto::INSTALL_TASK => {
                                if code == 0 {
                                    host::notify(host::NotificationLevel::Info, "PlutoLib is installed in the game.");
                                } else {
                                    host::notify(
                                        host::NotificationLevel::Warning,
                                        "horizon-launcher could not install PlutoLib. See the Output panel; \"Mod: Add PlutoLib Dependency\" tries again.",
                                    );
                                }
                            }
                            run::TASK => {
                                // 全部の手順が成功して終わったら、作られたものを読み直す。
                                let more = s.runner.finished(code, output);
                                s.index = if !more && code == 0 { None } else { s.index.take() };
                            }
                            _ => {}
                        }
                    }
                }
                "$fetch" => {
                    if let UiEvent::Submit(json) = &event {
                        s.pluto_fetched(&key, json);
                    }
                }
                "$quickpick" => {
                    if let UiEvent::Submit(choice) = event {
                        match key.as_str() {
                            "pluto-event" => {
                                if let Some(e) = s.pluto_api().and_then(|api| api.find_path(&choice)) {
                                    notify_err(host::insert_text(&e.snippet("    ")));
                                }
                            }
                            "hook" => {
                                if let Some(h) = s.hooks().iter().find(|h| h.name == choice) {
                                    notify_err(host::insert_text(&h.snippet("    ")));
                                }
                            }
                            "new-screen" => notify_err(new_screen(&choice)),
                            _ => {}
                        }
                    }
                }
                runset::VIEW => match key.as_str() {
                    "$tab" | "$closed" | "$save" => {}
                    _ => {
                        if runset::handle(&mut s.runset, &key, event) {
                            s.publish_runs();
                        }
                    }
                },
                newmod::VIEW => match key.as_str() {
                    "$tab" | "$closed" | "$save" => {}
                    _ => newmod::handle(&mut s.newmod, &key, event),
                },
                v if v.starts_with("screen@") => match (key.as_str(), &event) {
                    ("$tab", UiEvent::Toggle(true)) => {
                        s.active_screen = Some(view.clone());
                        s.screens
                            .entry(view.clone())
                            .or_insert_with(|| Editor::open(&view[7..]));
                    }
                    ("$tab", _) => {
                        if s.active_screen.as_deref() == Some(view.as_str()) {
                            s.active_screen = None;
                        }
                    }
                    ("$closed", _) => {
                        s.screens.remove(&view);
                        if s.active_screen.as_deref() == Some(view.as_str()) {
                            s.active_screen = None;
                        }
                    }
                    _ => {
                        let ed = s
                            .screens
                            .entry(view.clone())
                            .or_insert_with(|| Editor::open(&view[7..]));
                        screen::handle(ed, &view, &key, event);
                    }
                },
                _ => {}
            }
            update_status(s);
            Ok(())
        })
    }

    fn render(view: String) -> El {
        with(|s| {
            if view == newmod::VIEW {
                return newmod::render(&s.newmod);
            }
            if view == runset::VIEW {
                return runset::render(&s.runset, s.project.as_ref());
            }
            if let Some(path) = view.strip_prefix("screen@") {
                let ed = s.screens.entry(view.clone()).or_insert_with(|| Editor::open(path));
                if ed.preview {
                    host::set_timer(&view, 50);
                }
                return screen::render(ed);
            }
            text(format!("Unknown view {view}"))
        })
    }
}

export_extension!(ModTools);
