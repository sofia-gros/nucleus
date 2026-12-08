//! タスク: `tasks.json`（VS Code と同じ形）と拡張機能の `contributes.tasks` を、コマンドパレットの
//! 「タスクの実行」から動かす。出力は出力パネルに流し、`problemMatcher` で読んだ問題を問題の一覧に出す。
//!
//! 動かすのはホスト（`remote::Request::TaskStart`）なので、リモートでもブラウザ版でも同じ。
//! フォルダの中のプログラムを動かすので、信頼したフォルダだけ。

mod config;
mod matcher;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use extension_host::manifest::ProblemMatcher;
use futures::StreamExt as _;
use gpui_kit::{
    AppContext as _, Context, Task, Window, actions,
    component::{WindowExt as _, notification::Notification},
};
use i18n::Translate as _;
use remote::RemoteExt as _;

pub(crate) use config::TaskDef;
use config::{MatcherRef, TASK_FILES, TEMPLATE};
use matcher::LineMatcher;

use crate::Workspace;

actions!(
    workspace,
    [
        RunTask,
        RunBuildTask,
        RunTestTask,
        RerunLastTask,
        TerminateTask,
        ConfigureTasks
    ]
);

#[derive(Default)]
pub(crate) struct Tasks {
    /// 動いているタスク（ホストでの番号 → 名前）。
    running: HashMap<u64, String>,
    last: Option<TaskDef>,
}

/// 問題の一覧での、このタスクの持ち主の名前。
fn owner(label: &str) -> String {
    format!("task:{label}")
}

/// 出力パネルのチャンネル。
fn channel(label: &str) -> String {
    format!("task/{label}")
}

impl Workspace {
    /// プロジェクトのタスクを集める（tasks.json → 拡張機能の順）。
    fn collect_tasks(&self, cx: &Context<Self>) -> Task<Vec<TaskDef>> {
        let root = self.project.read(cx).root();
        let client = cx.remote();
        let mut from_extensions = Vec::new();
        if let (Some(store), Some(root)) = (extension_host::ExtensionStore::get(cx), root.as_deref()) {
            for e in store.enabled() {
                for t in &e.manifest.contributes.tasks {
                    if t.applies(|name| root.join(name).exists()) {
                        from_extensions.push(config::from_contribution(t, &e.manifest.name));
                    }
                }
            }
        }
        cx.background_spawn(async move {
            let mut out = Vec::new();
            if let Some(root) = root {
                for f in TASK_FILES {
                    if let Ok(bytes) = client.read_file(&root.join(f), 1 << 20).await {
                        match config::parse_tasks_json(&String::from_utf8_lossy(&bytes)) {
                            Ok(list) => out.extend(list),
                            Err(e) => log::warn!("{f} を読めない: {e}"),
                        }
                        break;
                    }
                }
            }
            out.extend(from_extensions);
            out
        })
    }

    /// 一覧から選んで動かす。`group` なら、そのグループの既定のものをすぐ動かす（1 つも無ければ全部から選ぶ）。
    pub(crate) fn run_task_picker(&mut self, group: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.require_trust(window, cx) {
            return;
        }
        let collect = self.collect_tasks(cx);
        cx.spawn_in(window, async move |this, cx| {
            let all = collect.await;
            this.update_in(cx, |this, window, cx| {
                let in_group: Vec<&TaskDef> = match group {
                    Some(g) => all.iter().filter(|t| t.group.as_deref() == Some(g)).collect(),
                    None => Vec::new(),
                };
                if let Some(t) = in_group
                    .iter()
                    .find(|t| t.is_default)
                    .or(in_group.first().filter(|_| in_group.len() == 1))
                {
                    let t = (*t).clone();
                    this.run_task(t, all, window, cx).detach();
                    return;
                }
                let choices: Vec<&TaskDef> = if in_group.is_empty() {
                    all.iter().collect()
                } else {
                    in_group
                };
                if choices.is_empty() {
                    let msg = cx.t("core.task.none");
                    window.push_notification(Notification::info(msg), cx);
                    return;
                }
                let (tx, rx) = futures::channel::oneshot::channel();
                let items = choices
                    .iter()
                    .enumerate()
                    .map(|(i, t)| extension_host::ui::Choice {
                        key: i.to_string(),
                        label: t.label.clone(),
                        detail: t.detail.clone().or_else(|| t.group.clone()),
                        icon: Some(
                            if t.group.as_deref() == Some("test") {
                                "flask-conical"
                            } else {
                                "play"
                            }
                            .into(),
                        ),
                    })
                    .collect();
                let picked: Vec<TaskDef> = choices.into_iter().cloned().collect();
                let placeholder = cx.t("core.task.choose").to_string();
                this.open_pick(
                    crate::palette::Pick {
                        items,
                        placeholder,
                        input: None,
                        reply: Some(tx),
                    },
                    window,
                    cx,
                );
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Some(key)) = rx.await else { return };
                    let Some(t) = key.parse::<usize>().ok().and_then(|i| picked.get(i).cloned()) else {
                        return;
                    };
                    this.update_in(cx, |this, window, cx| this.run_task(t, all, window, cx).detach())
                        .ok();
                })
                .detach();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn rerun_last_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.tasks.last.clone() {
            Some(t) if self.require_trust(window, cx) => {
                let collect = self.collect_tasks(cx);
                cx.spawn_in(window, async move |this, cx| {
                    let all = collect.await;
                    this.update_in(cx, |this, window, cx| this.run_task(t, all, window, cx).detach())
                        .ok();
                })
                .detach();
            }
            Some(_) => {}
            None => self.run_task_picker(None, window, cx),
        }
    }

    /// 動いているタスクを止める（1 つなら、それを）。
    pub(crate) fn terminate_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = cx.remote();
        match self.tasks.running.len() {
            0 => {
                let msg = cx.t("core.task.not-running");
                window.push_notification(Notification::info(msg), cx);
            }
            1 => {
                let id = *self.tasks.running.keys().next().expect("1 つある");
                client.task_stop(id);
            }
            _ => {
                let (tx, rx) = futures::channel::oneshot::channel();
                let items = self
                    .tasks
                    .running
                    .iter()
                    .map(|(id, label)| extension_host::ui::Choice {
                        key: id.to_string(),
                        label: label.clone(),
                        detail: None,
                        icon: Some("square".into()),
                    })
                    .collect();
                let placeholder = cx.t("core.task.choose-terminate").to_string();
                self.open_pick(
                    crate::palette::Pick {
                        items,
                        placeholder,
                        input: None,
                        reply: Some(tx),
                    },
                    window,
                    cx,
                );
                cx.spawn(async move |_, _| {
                    if let Ok(Some(key)) = rx.await
                        && let Ok(id) = key.parse()
                    {
                        client.task_stop(id);
                    }
                })
                .detach();
            }
        }
    }

    /// tasks.json を開く（無ければひな形を作る）。
    pub(crate) fn configure_tasks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.project.read(cx).root() else {
            return;
        };
        let client = cx.remote();
        cx.spawn_in(window, async move |this, cx| {
            let mut found = None;
            for f in TASK_FILES {
                let p = root.join(f);
                if client.exists(&p).await.unwrap_or(false) {
                    found = Some(p);
                    break;
                }
            }
            let path = match found {
                Some(p) => p,
                None => {
                    let p = root.join(TASK_FILES[0]);
                    if let Some(dir) = p.parent() {
                        let _ = client.create_dir(dir).await;
                    }
                    if let Err(e) = client.write_file(&p, TEMPLATE.as_bytes().to_vec()).await {
                        cx.update(|window, cx| window.push_notification(Notification::error(e.message), cx))
                            .ok();
                        return;
                    }
                    p
                }
            };
            this.update_in(cx, |this, window, cx| this.open_file(path, window, cx))
                .ok();
        })
        .detach();
    }

    /// タスクを動かす。先に動かすもの（`dependsOn`）を順に動かし、失敗したら止める。終わったら終了コード。
    pub(crate) fn run_task(
        &mut self,
        task: TaskDef,
        all: Vec<TaskDef>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<i32>> {
        self.tasks.last = Some(task.clone());
        cx.spawn_in(window, async move |this, cx| {
            for dep in &task.depends_on {
                let Some(d) = all.iter().find(|t| &t.label == dep).cloned() else {
                    let dep = dep.clone();
                    cx.update(|window, cx| {
                        let msg = cx.t_args("core.task.missing-dependency", &[("name", dep.into())]);
                        window.push_notification(Notification::error(msg), cx);
                    })
                    .ok();
                    return None;
                };
                // 名前がぐるりと戻っていても止まるように、依存の依存は見ない。
                let d = TaskDef {
                    depends_on: Vec::new(),
                    ..d
                };
                let run = this
                    .update_in(cx, |this, window, cx| this.run_task(d, Vec::new(), window, cx))
                    .ok()?;
                if run.await != Some(0) {
                    return None;
                }
            }
            if task.command.is_empty() {
                return Some(0);
            }
            let start = this
                .update_in(cx, |this, window, cx| {
                    // 出力パネルを前に出す（フォーカスは動かさない）。
                    this.show_output(window, cx);
                    this.start_process(&task, cx)
                })
                .ok()?;
            start.await
        })
    }

    /// 1 つのタスクのプロセスを動かし、出力と問題を流す。
    fn start_process(&mut self, task: &TaskDef, cx: &mut Context<Self>) -> Task<Option<i32>> {
        let root = self.project.read(cx).root().unwrap_or_default();
        let file = self.active_editor(cx).map(|e| e.read(cx).path().to_path_buf());
        let mut vars = crate::debug::launch::variables(&root, file.as_deref());
        if let Some(e) = self.active_editor(cx) {
            vars.insert("lineNumber", (e.read(cx).cursor(cx).line + 1).to_string());
        }
        vars.insert("pathSeparator", std::path::MAIN_SEPARATOR.to_string());
        let t = config::expand(task, &vars);
        let matchers = self.matchers_for(&t, &root, cx);
        let (program, args) = if t.shell {
            let line = config::shell_line(&t.command, &t.args);
            if cfg!(windows) {
                ("cmd".to_string(), vec!["/C".to_string(), line])
            } else {
                ("sh".to_string(), vec!["-c".to_string(), line])
            }
        } else {
            (t.command.clone(), t.args.clone())
        };
        let cwd = t
            .cwd
            .as_deref()
            .map(|c| {
                if Path::new(c).is_absolute() {
                    PathBuf::from(c)
                } else {
                    root.join(c)
                }
            })
            .unwrap_or_else(|| root.clone());
        let mut env = t.env.clone();
        env.push(("CARGO_TERM_COLOR".into(), "never".into()));
        let spec = remote::ProcessSpec {
            program,
            args,
            cwd: Some(remote::wire(&cwd)),
            env,
            stdin: None,
        };
        let label = t.label.clone();
        let key = channel(&label);
        // 前の結果の問題を消して、出力パネルを空にする。
        self.set_task_problems(&owner(&label), HashMap::new(), cx);
        let header = format!("> {}\n", config::shell_line(&t.command, &t.args));
        self.output
            .update(cx, |o, cx| o.append(&key, &label, &header, true, cx));
        let client = cx.remote();
        let mut events = client
            .subscribe_where(|e| matches!(e, remote::Event::TaskOutput { .. } | remote::Event::TaskExited { .. }));
        let started = client.task_start(spec);
        cx.spawn(async move |this, cx| {
            let id = match started.await {
                Ok(id) => id,
                Err(e) => {
                    let text = format!("{}\n", e.message);
                    this.update(cx, |this, cx| {
                        this.output.update(cx, |o, cx| {
                            o.append(&key, &label, &text, false, cx);
                            o.finish(&key, -1, cx);
                        });
                    })
                    .ok();
                    return None;
                }
            };
            this.update(cx, |this, _| this.tasks.running.insert(id, label.clone()))
                .ok();
            let mut matchers = matchers;
            let mut problems: HashMap<PathBuf, Vec<lsp_types::Diagnostic>> = HashMap::new();
            let mut partial = String::new();
            let mut code = None;
            while let Some(first) = events.next().await {
                // 届いたものをまとめて 1 回で画面に出す。
                let mut batch = vec![first];
                while let Ok(e) = events.try_recv() {
                    batch.push(e);
                }
                let mut text = String::new();
                let mut exited = false;
                for e in batch {
                    match e {
                        remote::Event::TaskOutput { id: i, text: t } if i == id => text.push_str(&t),
                        remote::Event::TaskExited { id: i, code: c } if i == id => {
                            code = c;
                            exited = true;
                        }
                        _ => {}
                    }
                }
                let mut found = false;
                partial.push_str(&text);
                let mut lines: Vec<String> = partial.split('\n').map(str::to_string).collect();
                partial = if exited {
                    String::new()
                } else {
                    lines.pop().unwrap_or_default()
                };
                for line in &lines {
                    let line = crate::output::strip_ansi(line.trim_end_matches('\r'));
                    for m in matchers.iter_mut() {
                        if let Some(p) = m.feed(&line) {
                            problems.entry(p.file.clone()).or_default().push(p.to_lsp());
                            found = true;
                        }
                    }
                }
                let (label, key, list) = (label.clone(), key.clone(), problems.clone());
                let alive = this.update(cx, |this, cx| {
                    if !text.is_empty() {
                        this.output.update(cx, |o, cx| o.append(&key, &label, &text, false, cx));
                    }
                    if found {
                        this.set_task_problems(&owner(&label), list, cx);
                    }
                    if exited {
                        this.tasks.running.remove(&id);
                        this.output.update(cx, |o, cx| o.finish(&key, code.unwrap_or(-1), cx));
                    }
                });
                if alive.is_err() || exited {
                    break;
                }
            }
            code
        })
    }

    /// タスクに使う問題の決まり（名前のものは拡張機能の `problem_matchers` から探す）。
    fn matchers_for(&self, t: &TaskDef, root: &Path, cx: &Context<Self>) -> Vec<LineMatcher> {
        let named: HashMap<String, ProblemMatcher> = extension_host::ExtensionStore::get(cx)
            .map(|store| {
                store
                    .enabled()
                    .flat_map(|e| e.manifest.contributes.problem_matchers.clone())
                    .map(|m| (m.name.clone(), m))
                    .collect()
            })
            .unwrap_or_default();
        t.matchers
            .iter()
            .filter_map(|m| match m {
                MatcherRef::Named(n) => {
                    let found = named.get(n);
                    if found.is_none() {
                        log::warn!("問題の決まり `${n}` が見つからない（拡張機能の problem_matchers）");
                    }
                    found.and_then(|m| LineMatcher::new(m, root))
                }
                MatcherRef::Inline(m) => LineMatcher::new(m, root),
            })
            .collect()
    }

    /// このタスクの問題を置き換える（前に出したファイルの分も消す）。
    fn set_task_problems(
        &mut self,
        owner: &str,
        problems: HashMap<PathBuf, Vec<lsp_types::Diagnostic>>,
        cx: &mut Context<Self>,
    ) {
        let mut touched: Vec<PathBuf> = Vec::new();
        for (path, list) in self.ext_lang.diagnostics.iter_mut() {
            let before = list.len();
            list.retain(|(o, _)| o != owner);
            if list.len() != before {
                touched.push(path.clone());
            }
        }
        self.ext_lang.diagnostics.retain(|_, l| !l.is_empty());
        for (path, list) in problems {
            if !list.is_empty() {
                self.ext_lang
                    .diagnostics
                    .entry(path.clone())
                    .or_default()
                    .push((owner.to_string(), list));
                touched.push(path);
            }
        }
        touched.sort();
        touched.dedup();
        for p in &touched {
            self.push_diagnostics(p, cx);
        }
        self.refresh_problems(cx);
    }
}
