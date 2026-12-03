//! タイトルバーの実行の構成（check・build・run）と、その出力から問題を拾うこと。
//!
//! JetBrains・VS Code の「実行」と同じく、タイトルバーで構成を選んで ▶ で動かす。出力は出力パネルに流れ、
//! `--> src/lib.rs:10:5` の形のエラーと警告は問題パネルとエディタに出す。

use std::collections::BTreeMap;

use nucleus_extension_api::host::{self, Diagnostic, DiagnosticSeverity};

use crate::project::{Platform, Project};

pub const TASK: &str = "run";

/// 実行の構成の 1 つ。
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub key: &'static str,
    pub label: String,
    pub icon: &'static str,
    pub command: &'static str,
    pub args: Vec<String>,
}

/// プロジェクトで選べる構成。
pub fn configs(p: &Project) -> Vec<Config> {
    let tool = p.platform.tool();
    let cargo = |key, label: &str, icon, args: &[&str]| Config {
        key,
        label: format!("{}: {label}", p.platform.name()),
        icon,
        command: "cargo",
        args: std::iter::once(tool)
            .chain(args.iter().copied())
            .map(String::from)
            .collect(),
    };
    match (p.platform, p.native) {
        (Platform::Sunrise, true) => vec![
            cargo("run", "Run", "play", &["run"]),
            cargo("check", "Check", "check", &["check"]),
            cargo("build", "Build", "hammer", &["build"]),
        ],
        (Platform::Sunrise, false) => vec![
            cargo("check", "Check", "check", &["check"]),
            cargo("build", "Build", "hammer", &["build"]),
        ],
        (Platform::Horizon, false) => {
            let file = format!("target/horizon-mod/{}.hmod", p.id);
            let mut check = cargo("check", "Check", "check", &["check"]);
            check.args.push(file);
            vec![
                cargo("run", "Run", "play", &["run"]),
                cargo("build", "Build", "hammer", &["build"]),
                check,
            ]
        }
        (Platform::Horizon, true) => vec![Config {
            key: "build",
            label: "Horizon: Native build".into(),
            icon: "hammer",
            command: "horizon-launcher",
            args: vec!["native-build".into(), ".".into(), "--trust-native-code".into()],
        }],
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
}

impl Runner {
    pub fn publish(&mut self, project: Option<&Project>) {
        let Some(p) = project else {
            host::set_run_configs(&[], "");
            return;
        };
        let list = configs(p);
        if !list.iter().any(|c| c.key == self.selected) {
            self.selected = list.first().map(|c| c.key.to_string()).unwrap_or_default();
        }
        let items: Vec<host::Choice> = list
            .iter()
            .map(|c| host::Choice {
                key: c.key.into(),
                label: c.label.clone(),
                detail: Some(format!("{} {}", c.command, c.args.join(" "))),
                icon: Some(c.icon.into()),
            })
            .collect();
        host::set_run_configs(&items, &self.selected);
    }

    pub fn start(&mut self, project: Option<&Project>, key: &str) -> Result<(), String> {
        let p = project.ok_or("Open a Horizon or Sunrise mod project first.")?;
        let c = configs(p)
            .into_iter()
            .find(|c| c.key == key)
            .ok_or_else(|| format!("{} has no `{key}`.", p.platform.name()))?;
        if self.running.is_some() {
            host::stop_task(TASK);
        }
        host::spawn_task(TASK, &c.label, c.command, &c.args, None)?;
        self.running = Some(c.label);
        Ok(())
    }

    /// 終わった。出力の問題を出す。
    pub fn finished(&mut self, output: &str) {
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
        let c = configs(&p);
        assert_eq!(c[2].args, ["horizon-mod", "check", "target/horizon-mod/my_mod.hmod"]);
        assert_eq!(c[0].label, "Horizon: Run");
    }
}
