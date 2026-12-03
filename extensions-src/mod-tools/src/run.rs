//! タイトルバーの実行の構成（check・build・run）と、その出力から問題を拾うこと。
//!
//! JetBrains・VS Code の「実行」と同じく、タイトルバーで構成を選んで ▶ で動かす。出力は出力パネルに流れ、
//! `--> src/lib.rs:10:5` の形のエラーと警告は問題パネルとエディタに出す。

use std::collections::BTreeMap;

use nucleus_extension_api::host::{self, Diagnostic, DiagnosticSeverity};

use crate::{
    project::{Platform, Project},
    runset::RunSettings,
};

pub const TASK: &str = "run";
/// 構成の一覧の「Run Settings…」。選ぶと設定を開く（選んだままにはしない）。
pub const SETTINGS: &str = "$settings";

/// 1 つのコマンド。
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub command: &'static str,
    pub args: Vec<String>,
}

/// 実行の構成の 1 つ。`steps` を順に動かし、どれかが失敗したら止める。
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub key: &'static str,
    pub label: String,
    pub icon: &'static str,
    pub steps: Vec<Step>,
    /// 動かす前に、依存の Mod と一緒にビルドするフォルダを作る（Horizon のコードの Mod）。
    pub stage: bool,
    /// 動かせない理由（設定が足りない）。
    pub blocked: Option<String>,
}

impl Config {
    pub fn describe(&self) -> String {
        self.steps
            .iter()
            .map(|s| format!("{} {}", s.command, s.args.join(" ")))
            .collect::<Vec<_>>()
            .join("  →  ")
    }
}

fn strings(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

/// プロジェクトで選べる構成。`folder` は Horizon のコードの Mod をビルドするフォルダ（`.` か、依存と並べたフォルダ）。
pub fn configs(p: &Project, s: &RunSettings, folder: &str) -> Vec<Config> {
    let tool = p.platform.tool();
    let cargo = |key, label: &str, icon, args: Vec<String>| Config {
        key,
        label: format!("{}: {label}", p.platform.name()),
        icon,
        steps: vec![Step {
            command: "cargo",
            args: std::iter::once(tool.to_string()).chain(args).collect(),
        }],
        stage: false,
        blocked: None,
    };
    let game = |run: &mut Vec<String>| {
        if !s.game.trim().is_empty() {
            run.push("--game".into());
            run.push(s.game.trim().into());
        }
    };
    let need_resources = || {
        s.resources
            .trim()
            .is_empty()
            .then(|| "Choose the prepared resources folder in \"Mod: Run Settings…\" first.".to_string())
    };
    match (p.platform, p.native) {
        (Platform::Sunrise, true) => {
            // Mod だけを、SDK の作り済みのゲームに対してコンパイルする（ゲームはビルドしない）。
            let mut run = strings(&["run", "--resources", s.resources.trim()]);
            run.push("--".into());
            run.extend(s.game_args());
            let mut r = cargo("run", "Run", "play", run);
            r.blocked = need_resources();
            vec![
                r,
                cargo("check", "Check", "check", strings(&["check"])),
                cargo("build", "Build", "hammer", strings(&["build"])),
            ]
        }
        (Platform::Sunrise, false) => {
            let mut run = strings(&["run"]);
            game(&mut run);
            run.extend(strings(&["--", "--resources", s.resources.trim()]));
            run.extend(s.game_args());
            let mut r = cargo("run", "Run", "play", run);
            r.blocked = need_resources();
            vec![
                r,
                cargo("check", "Check", "check", strings(&["check"])),
                cargo("build", "Build", "hammer", strings(&["build"])),
            ]
        }
        (Platform::Horizon, false) => {
            let file = format!("target/horizon-mod/{}.hmod", p.id);
            let mut run = strings(&["run"]);
            game(&mut run);
            run.push("--".into());
            run.extend(s.game_args());
            vec![
                cargo("run", "Run", "play", run),
                cargo("build", "Build", "hammer", strings(&["build"])),
                cargo("check", "Check", "check", vec!["check".into(), file]),
            ]
        }
        (Platform::Horizon, true) => {
            let instance: Vec<String> = match s.instance.trim() {
                "" => Vec::new(),
                i => vec!["--instance".into(), i.into()],
            };
            // ゲームがビルド済みなら、Mod が変えたものだけを再コンパイルする（変わっていなければ何もしない）。
            let mut build = vec![
                "native-build".to_string(),
                folder.to_string(),
                "--profile".into(),
                s.profile().into(),
            ];
            build.extend(instance.clone());
            build.push("--trust-native-code".into());
            let mut play = vec!["play".to_string()];
            play.extend(instance);
            if let Some(w) = s.world() {
                play.extend(["--world".into(), w.into()]);
                if s.creative {
                    play.push("--creative".into());
                }
            }
            for a in s.args.split_whitespace() {
                play.extend(["--arg".into(), a.into()]);
            }
            let step = |args: Vec<String>| Step {
                command: "horizon-launcher",
                args,
            };
            let stage = folder != ".";
            vec![
                Config {
                    key: "run",
                    label: "Horizon: Build & Run".into(),
                    icon: "play",
                    steps: vec![step(build.clone()), step(play)],
                    stage,
                    blocked: None,
                },
                Config {
                    key: "build",
                    label: "Horizon: Native build".into(),
                    icon: "hammer",
                    steps: vec![step(build)],
                    stage,
                    blocked: None,
                },
            ]
        }
    }
}

/// 出力から拾った問題（ワークスペースからの相対パス → 問題）。
pub fn parse_diagnostics(output: &str) -> BTreeMap<String, Vec<Diagnostic>> {
    let mut out: BTreeMap<String, Vec<Diagnostic>> = BTreeMap::new();
    // 直前の `error: ...` / `warning: ...` の見出し。
    let mut pending: Option<(DiagnosticSeverity, String)> = None;
    for line in output.lines() {
        let t = line.trim_start();
        if let Some((sev, msg)) = heading(t) {
            pending = Some((sev, msg));
            continue;
        }
        if let Some(rest) = t.strip_prefix("--> ").or_else(|| t.strip_prefix("::: ")) {
            if let Some((sev, msg)) = pending.take()
                && let Some((path, l, c)) = location(rest)
            {
                push(&mut out, path, l, c, sev, msg);
            }
            continue;
        }
        // `path:line:col: error: message`（道具やほかの検査の形）。
        if let Some((path, l, c, rest)) = inline_location(t)
            && let Some((sev, msg)) = heading(rest.trim_start())
        {
            push(&mut out, path, l, c, sev, msg);
            pending = None;
        }
    }
    out
}

fn push(
    out: &mut BTreeMap<String, Vec<Diagnostic>>,
    path: String,
    l: u32,
    c: u32,
    sev: DiagnosticSeverity,
    msg: String,
) {
    if path.starts_with('/') || path.contains(".cargo/registry") || path.starts_with(".sunrise/") {
        // 依存のクレートや SDK の中の場所は出さない（自分のファイルではない）。
        return;
    }
    let line = l.saturating_sub(1);
    let column = c.saturating_sub(1);
    let list = out.entry(path.replace('\\', "/")).or_default();
    if list.len() < 500 {
        list.push(Diagnostic {
            line,
            column,
            end_line: line,
            end_column: column + 1,
            severity: sev,
            message: msg,
            source: Some("mod".into()),
        });
    }
}

/// `error[E0425]: msg`・`warning: msg` を読む。
fn heading(t: &str) -> Option<(DiagnosticSeverity, String)> {
    let (sev, rest) = if let Some(r) = t.strip_prefix("error") {
        (DiagnosticSeverity::Error, r)
    } else {
        let r = t.strip_prefix("warning")?;
        (DiagnosticSeverity::Warning, r)
    };
    let rest = match rest.strip_prefix('[') {
        Some(r) => r.split_once(']')?.1,
        None => rest,
    };
    let msg = rest.strip_prefix(':')?.trim();
    // まとめの行（`warning: 3 warnings emitted`・`error: could not compile`）は場所がないので、見出しにしない。
    if msg.is_empty() || msg.starts_with("could not compile") || msg.ends_with("emitted") {
        return None;
    }
    Some((sev, msg.to_string()))
}

/// `src/lib.rs:10:5` を読む。
fn location(s: &str) -> Option<(String, u32, u32)> {
    let s = s.trim();
    let (rest, col) = s.rsplit_once(':')?;
    let (path, line) = rest.rsplit_once(':')?;
    Some((path.to_string(), line.parse().ok()?, col.parse().ok()?))
}

/// `path:line:col:` で始まる行。
fn inline_location(t: &str) -> Option<(String, u32, u32, &str)> {
    let mut parts = t.splitn(4, ':');
    let path = parts.next()?;
    let l: u32 = parts.next()?.trim().parse().ok()?;
    let c: u32 = parts.next()?.trim().parse().ok()?;
    let rest = parts.next()?;
    if path.is_empty() || path.contains(' ') {
        return None;
    }
    Some((path.to_string(), l, c, rest))
}

/// 動かしている構成と、問題を出したファイル。
#[derive(Default)]
pub struct Runner {
    pub selected: String,
    pub running: Option<String>,
    /// 前に問題を出したファイル（次に消すため）。
    pub marked: Vec<String>,
    /// まだ動かしていない次の手順。
    pub queue: Vec<Step>,
}

impl Runner {
    pub fn publish(&mut self, list: &[Config]) {
        if list.is_empty() {
            host::set_run_configs(&[], "");
            return;
        }
        if !list.iter().any(|c| c.key == self.selected) {
            self.selected = list.first().map(|c| c.key.to_string()).unwrap_or_default();
        }
        let mut items: Vec<host::Choice> = list
            .iter()
            .map(|c| host::Choice {
                key: c.key.into(),
                label: c.label.clone(),
                detail: Some(c.blocked.clone().unwrap_or_else(|| c.describe())),
                icon: Some(c.icon.into()),
            })
            .collect();
        // 一覧の最後から、設定（ワールド・ビルドの種類など）を開ける。
        items.push(host::Choice {
            key: SETTINGS.into(),
            label: "Run Settings…".into(),
            detail: Some("World, build profile, instance, resources".into()),
            icon: Some("settings".into()),
        });
        host::set_run_configs(&items, &self.selected);
    }

    /// 構成を動かす（`stage` は済ませてから呼ぶ）。
    pub fn start(&mut self, c: Config) -> Result<(), String> {
        if let Some(why) = c.blocked {
            return Err(why);
        }
        if self.running.is_some() {
            host::stop_task(TASK);
        }
        let mut steps = c.steps.into_iter();
        let first = steps.next().ok_or("nothing to run")?;
        host::spawn_task(TASK, &c.label, first.command, &first.args, None)?;
        self.queue = steps.collect();
        self.running = Some(c.label);
        Ok(())
    }

    /// 手順が終わった。成功なら次へ（次があれば true）、失敗なら残りをやめて出力の問題を出す。
    pub fn finished(&mut self, code: i32, output: &str) -> bool {
        if code == 0 && !self.queue.is_empty() {
            let next = self.queue.remove(0);
            let label = self.running.clone().unwrap_or_default();
            match host::spawn_task(TASK, &label, next.command, &next.args, None) {
                Ok(()) => return true,
                Err(e) => host::notify(host::NotificationLevel::Error, &e),
            }
        }
        self.queue.clear();
        self.running = None;
        let found = parse_diagnostics(output);
        for old in std::mem::take(&mut self.marked) {
            if !found.contains_key(&old) {
                host::set_diagnostics(&old, &[]);
            }
        }
        for (path, items) in &found {
            host::set_diagnostics(path, items);
            self.marked.push(path.clone());
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rustc_and_inline_errors() {
        let out = "\
   Compiling greeter v0.1.0
error[E0425]: cannot find value `x` in this scope
  --> src/lib.rs:10:5
   |
warning: unused variable: `y`
 --> src/lib.rs:3:9
warning: `greeter` (lib) generated 1 warning
error: could not compile `greeter`
sunrise-mod.toml:4:1: error: unknown key `foo`
error: something without a place
 --> /home/me/.cargo/registry/src/x/lib.rs:1:1
";
        let d = parse_diagnostics(out);
        let lib = &d["src/lib.rs"];
        assert_eq!(lib.len(), 2);
        assert_eq!((lib[0].line, lib[0].column), (9, 4));
        assert_eq!(lib[0].message, "cannot find value `x` in this scope");
        assert!(matches!(lib[1].severity, DiagnosticSeverity::Warning));
        assert_eq!(d["sunrise-mod.toml"][0].message, "unknown key `foo`");
        assert_eq!(d.len(), 2);
    }

    #[test]
    fn configs_per_project() {
        let p = Project {
            platform: Platform::Horizon,
            native: false,
            id: "my_mod".into(),
            name: "My".into(),
            manifest: "horizon-mod.toml",
            pluto: false,
        };
        let s = RunSettings::default();
        let c = configs(&p, &s, ".");
        assert_eq!(
            c[2].steps[0].args,
            ["horizon-mod", "check", "target/horizon-mod/my_mod.hmod"]
        );
        assert_eq!(c[0].label, "Horizon: Run");
        assert_eq!(
            c[0].steps[0].args,
            ["horizon-mod", "run", "--", "--world", "Dev", "--creative"]
        );

        // コードの Mod: 差分ビルド（dev）→ ワールドを開いて遊ぶ。
        let native = Project {
            native: true,
            manifest: "horizon-mixin.toml",
            pluto: true,
            ..p.clone()
        };
        let mut s = RunSettings {
            instance: "Mod Dev".into(),
            ..Default::default()
        };
        let c = configs(&native, &s, "target/horizon-dev/pluto-lib-v1.0.0");
        assert_eq!(c[0].label, "Horizon: Build & Run");
        assert!(c[0].stage);
        assert_eq!(
            c[0].steps[0].args,
            [
                "native-build",
                "target/horizon-dev/pluto-lib-v1.0.0",
                "--profile",
                "dev",
                "--instance",
                "Mod Dev",
                "--trust-native-code"
            ]
        );
        assert_eq!(
            c[0].steps[1].args,
            ["play", "--instance", "Mod Dev", "--world", "Dev", "--creative"]
        );
        s.world.clear();
        s.args = "--server-thread".into();
        let c = configs(&native, &s, ".");
        assert!(!c[0].stage);
        assert_eq!(
            c[0].steps[1].args,
            ["play", "--instance", "Mod Dev", "--arg", "--server-thread"]
        );

        // Sunrise: リソースが無ければ動かせない（理由を出す）。
        let sunrise = Project {
            platform: Platform::Sunrise,
            native: true,
            manifest: "sunrise-mod.toml",
            pluto: false,
            ..p
        };
        let c = configs(&sunrise, &RunSettings::default(), ".");
        assert!(c[0].blocked.is_some());
        let s = RunSettings {
            resources: "/r".into(),
            ..Default::default()
        };
        let c = configs(&sunrise, &s, ".");
        assert_eq!(
            c[0].steps[0].args,
            [
                "sunrise-mod",
                "run",
                "--resources",
                "/r",
                "--",
                "--world",
                "Dev",
                "--creative"
            ]
        );
    }
}
