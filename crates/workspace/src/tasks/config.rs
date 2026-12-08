//! タスクの定義: プロジェクトの `.nucleus/tasks.json`（無ければ `.vscode/tasks.json`、VS Code と同じ形）と、
//! 拡張機能の `contributes.tasks` を、同じ [`TaskDef`] にそろえる。

use std::collections::HashMap;

use extension_host::manifest::{ProblemMatcher, TaskContribution};
use serde_json::Value;

/// 読む tasks.json（前のものを先に）。
pub(crate) const TASK_FILES: &[&str] = &[".nucleus/tasks.json", ".vscode/tasks.json"];

/// 「タスクの構成」で作る tasks.json のひな形。
pub(crate) const TEMPLATE: &str = r#"{
  // タスクの決まりは VS Code の tasks.json と同じです。
  // 「タスクの実行」で選び、Ctrl+Shift+B で既定のビルドタスクを動かします。
  // ${workspaceFolder}・${file}・${relativeFile}・${fileDirname} などが使えます。
  "version": "2.0.0",
  "tasks": [
    {
      "label": "build",
      "type": "shell",
      "command": "echo Hello",
      "group": { "kind": "build", "isDefault": true },
      "problemMatcher": []
    }
  ]
}
"#;

/// 出力から問題を読む決まり: 名前（`$rustc` など）か、その場で書いたもの。
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MatcherRef {
    Named(String),
    Inline(Box<ProblemMatcher>),
}

/// 1 つのタスク（変数はまだ置き換えていない）。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TaskDef {
    pub label: String,
    /// 一覧の名前の横に出す（拡張機能の名前・説明）。
    pub detail: Option<String>,
    /// シェルを通して動かすか（`type: shell`）。
    pub shell: bool,
    pub command: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
    /// `build`・`test` など。
    pub group: Option<String>,
    pub is_default: bool,
    pub matchers: Vec<MatcherRef>,
    /// 先に動かすタスクの名前（順に、失敗したら止める）。
    pub depends_on: Vec<String>,
}

/// tasks.json の `tasks` を読む（コメントと最後の `,` があってもよい）。読めない項目は飛ばす。
pub(crate) fn parse_tasks_json(text: &str) -> Result<Vec<TaskDef>, String> {
    let v: Value = serde_json::from_str(&settings::strip_comments(text)).map_err(|e| e.to_string())?;
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    };
    Ok(v.get("tasks")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|raw| {
                    // OS ごとの上書き（`"windows": { "command": … }`）を重ねる。
                    let mut t = raw.clone();
                    if let (Some(over), Some(obj)) = (raw.get(os).and_then(Value::as_object), t.as_object_mut()) {
                        for (k, v) in over {
                            obj.insert(k.clone(), v.clone());
                        }
                    }
                    from_json(&t)
                })
                .collect()
        })
        .unwrap_or_default())
}

fn strings(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| match x {
                Value::String(s) => Some(s.clone()),
                // `{ "value": "…", "quoting": … }` の形。
                Value::Object(o) => o.get("value").and_then(Value::as_str).map(str::to_string),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn from_json(t: &Value) -> Option<TaskDef> {
    let get = |k: &str| t.get(k);
    let str_of = |k: &str| get(k).and_then(Value::as_str).map(str::to_string);
    let command = match get("command") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(o)) => o.get("value").and_then(Value::as_str)?.to_string(),
        _ => String::new(),
    };
    let depends_on = strings(get("dependsOn"));
    // コマンドも、先に動かすものも無いものは動かせない。
    if command.is_empty() && depends_on.is_empty() {
        return None;
    }
    let label = str_of("label")
        .or_else(|| str_of("taskName"))
        .unwrap_or_else(|| command.clone());
    let (group, is_default) = match get("group") {
        Some(Value::String(s)) => (Some(s.clone()), false),
        Some(Value::Object(o)) => (
            o.get("kind").and_then(Value::as_str).map(str::to_string),
            o.get("isDefault").is_some_and(|d| d.as_bool().unwrap_or(true)),
        ),
        _ => (None, false),
    };
    let options = get("options");
    let env = options
        .and_then(|o| o.get("env"))
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                .collect()
        })
        .unwrap_or_default();
    Some(TaskDef {
        label,
        detail: str_of("detail"),
        // VS Code の既定は process だが、`command` に引数ごと書かれることが多いので、`args` が無ければシェルで。
        shell: match str_of("type").as_deref() {
            Some("process") => false,
            Some("shell") => true,
            _ => get("args").is_none(),
        },
        command,
        args: strings(get("args")),
        cwd: options
            .and_then(|o| o.get("cwd"))
            .and_then(Value::as_str)
            .map(str::to_string),
        env,
        group,
        is_default,
        matchers: matchers(get("problemMatcher")),
        depends_on,
    })
}

fn matchers(v: Option<&Value>) -> Vec<MatcherRef> {
    let one = |v: &Value| -> Option<MatcherRef> {
        match v {
            Value::String(s) => Some(MatcherRef::Named(s.trim_start_matches('$').to_string())),
            Value::Object(_) => {
                // `base` を元にした決まりは、元の名前として扱う（細かい上書きは読まない）。
                if v.get("pattern").is_none() {
                    let base = v.get("base").and_then(Value::as_str)?;
                    return Some(MatcherRef::Named(base.trim_start_matches('$').to_string()));
                }
                serde_json::from_value::<ProblemMatcher>(v.clone())
                    .ok()
                    .map(|m| MatcherRef::Inline(Box::new(m)))
            }
            _ => None,
        }
    };
    match v {
        Some(Value::Array(a)) => a.iter().filter_map(one).collect(),
        Some(v) => one(v).into_iter().collect(),
        None => Vec::new(),
    }
}

/// 拡張機能のタスクを、tasks.json のものと同じ形にする。
pub(crate) fn from_contribution(t: &TaskContribution, extension: &str) -> TaskDef {
    TaskDef {
        label: t.label.clone(),
        detail: Some(t.detail.clone().unwrap_or_else(|| extension.to_string())),
        shell: false,
        command: t.command.clone(),
        args: t.args.clone(),
        cwd: t.cwd.clone(),
        env: Vec::new(),
        group: t.group.clone(),
        is_default: false,
        matchers: t
            .problem_matcher
            .iter()
            .map(|m| MatcherRef::Named(m.trim_start_matches('$').to_string()))
            .collect(),
        depends_on: Vec::new(),
    }
}

/// シェルに渡す 1 行（引数は必要なら引用符で囲む）。
pub(crate) fn shell_line(command: &str, args: &[String]) -> String {
    let quote = |a: &String| {
        if !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:,+@%".contains(c)) {
            a.clone()
        } else if cfg!(windows) {
            format!("\"{}\"", a.replace('"', "\\\""))
        } else {
            format!("'{}'", a.replace('\'', "'\\''"))
        }
    };
    std::iter::once(command.to_string())
        .chain(args.iter().map(quote))
        .collect::<Vec<_>>()
        .join(" ")
}

/// 変数を置き換える（`${workspaceFolder}`・`${file}`・`${env:NAME}` など）。
pub(crate) fn expand(task: &TaskDef, vars: &HashMap<&'static str, String>) -> TaskDef {
    let env = |k: &str| std::env::var(k).ok();
    let s = |v: &str| match crate::debug::launch::substitute(&Value::String(v.to_string()), vars, &env) {
        Value::String(s) => s,
        _ => v.to_string(),
    };
    TaskDef {
        command: s(&task.command),
        args: task.args.iter().map(|a| s(a)).collect(),
        cwd: task.cwd.as_deref().map(s),
        env: task.env.iter().map(|(k, v)| (k.clone(), s(v))).collect(),
        ..task.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_vscode_tasks_json() {
        let text = r#"{
          // コメント
          "version": "2.0.0",
          "tasks": [
            { "label": "build", "type": "shell", "command": "cargo build",
              "group": { "kind": "build", "isDefault": true }, "problemMatcher": ["$rustc"], },
            { "label": "test", "type": "process", "command": "cargo", "args": ["test", "--", "x y"],
              "group": "test", "options": { "cwd": "${workspaceFolder}/sub", "env": { "A": "1" } },
              "problemMatcher": { "owner": "x", "pattern": { "regexp": "^(.*):(\\d+): (.*)$", "file": 1, "line": 2, "message": 3 } } },
            { "label": "all", "dependsOn": ["build", "test"] },
            { "label": "broken" }
          ]
        }"#;
        let tasks = parse_tasks_json(text).unwrap();
        assert_eq!(tasks.len(), 3);
        let b = &tasks[0];
        assert!(b.shell && b.is_default);
        assert_eq!(b.group.as_deref(), Some("build"));
        assert_eq!(b.matchers, [MatcherRef::Named("rustc".into())]);
        let t = &tasks[1];
        assert!(!t.shell);
        assert_eq!(t.args, ["test", "--", "x y"]);
        assert_eq!(t.env, [("A".to_string(), "1".to_string())]);
        assert!(matches!(&t.matchers[0], MatcherRef::Inline(m) if m.pattern.list()[0].line == Some(2)));
        assert_eq!(tasks[2].depends_on, ["build", "test"]);

        let mut vars = HashMap::new();
        vars.insert("workspaceFolder", "/p".to_string());
        assert_eq!(expand(t, &vars).cwd.as_deref(), Some("/p/sub"));
        if !cfg!(windows) {
            assert_eq!(shell_line("cargo", &t.args), "cargo test -- 'x y'");
        }
    }
}
