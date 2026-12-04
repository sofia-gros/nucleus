//! 起動構成: プロジェクトの `.nucleus/launch.json`（無ければ `.vscode/launch.json`）か、
//! デバッガーの拡張機能が持つ最初の構成。`${file}` などはここで置き換える。

use std::{collections::HashMap, path::Path};

use extension_host::manifest::DebuggerContribution;
use serde_json::Value;

/// 読む launch.json（前のものを先に）。
pub(crate) const LAUNCH_FILES: &[&str] = &[".nucleus/launch.json", ".vscode/launch.json"];

/// 1 つの起動構成。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LaunchConfig {
    pub name: String,
    /// デバッガーの種類（`type`）。
    pub kind: String,
    /// `launch` か `attach`。
    pub request: String,
    /// アダプターへそのまま渡すもの（置き換えたあとのもの）。
    pub body: Value,
}

/// launch.json の `configurations`（コメントと最後の `,` があってもよい）。
pub(crate) fn parse_launch_json(text: &str) -> Result<Vec<Value>, String> {
    let v: Value = serde_json::from_str(&settings::strip_comments(text)).map_err(|e| e.to_string())?;
    Ok(v.get("configurations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

/// 置き換える変数（VS Code と同じ名前）。
pub(crate) fn variables(root: &Path, file: Option<&Path>) -> HashMap<&'static str, String> {
    let s = |p: &Path| p.to_string_lossy().into_owned();
    let mut v = HashMap::new();
    v.insert("workspaceFolder", s(root));
    v.insert(
        "workspaceFolderBasename",
        root.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    if let Some(f) = file {
        v.insert("file", s(f));
        v.insert("fileDirname", f.parent().map(s).unwrap_or_default());
        v.insert(
            "fileBasename",
            f.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        v.insert(
            "fileBasenameNoExtension",
            f.file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        v.insert("relativeFile", f.strip_prefix(root).map(s).unwrap_or_else(|_| s(f)));
    }
    v
}

/// 文字列の中の `${名前}`・`${env:名前}` を置き換える（知らないものはそのまま）。
pub(crate) fn substitute(
    value: &Value,
    vars: &HashMap<&'static str, String>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Value {
    match value {
        Value::String(s) => Value::String(substitute_str(s, vars, env)),
        Value::Array(a) => Value::Array(a.iter().map(|v| substitute(v, vars, env)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), substitute(v, vars, env))).collect()),
        other => other.clone(),
    }
}

fn substitute_str(s: &str, vars: &HashMap<&'static str, String>, env: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after[..end];
        let value = match name.strip_prefix("env:") {
            Some(var) => env(var),
            None => vars.get(name).cloned(),
        };
        match value {
            Some(v) => out.push_str(&v),
            None => out.push_str(&rest[start..start + 2 + end + 1]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// 構成を読める形にする（`type` を知っているデバッガーのものだけ）。
pub(crate) fn to_config(raw: &Value, known: &dyn Fn(&str) -> bool) -> Option<LaunchConfig> {
    let kind = raw.get("type")?.as_str()?.to_string();
    if !known(&kind) {
        return None;
    }
    let name = raw.get("name").and_then(Value::as_str).unwrap_or(&kind).to_string();
    let request = raw
        .get("request")
        .and_then(Value::as_str)
        .unwrap_or("launch")
        .to_string();
    Some(LaunchConfig {
        name,
        kind,
        request,
        body: raw.clone(),
    })
}

/// launch.json が無いとき: 開いているファイルの言語のデバッガーが持つ構成。
pub(crate) fn defaults_for<'a>(
    debuggers: impl Iterator<Item = &'a DebuggerContribution>,
    language: Option<&str>,
) -> Vec<Value> {
    let mut out = Vec::new();
    for d in debuggers {
        if language.is_some_and(|l| d.languages.iter().any(|x| x == l)) {
            for c in &d.configurations {
                let mut c = c.clone();
                if let Some(o) = c.as_object_mut() {
                    o.entry("type").or_insert_with(|| Value::String(d.kind.clone()));
                }
                out.push(c);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_launch_json_and_substitutes_variables() {
        let text = r#"{
  // コメント
  "version": "0.2.0",
  "configurations": [
    { "type": "debugpy", "request": "launch", "name": "Run", "program": "${file}",
      "cwd": "${workspaceFolder}", "args": ["${fileBasenameNoExtension}", "${env:HOME_X}", "${nope}"], },
    { "type": "unknown", "name": "x" },
  ],
}"#;
        let raw = parse_launch_json(text).unwrap();
        assert_eq!(raw.len(), 2);
        let known = |k: &str| k == "debugpy";
        let configs: Vec<_> = raw.iter().filter_map(|r| to_config(r, &known)).collect();
        assert_eq!(configs.len(), 1);
        assert_eq!(
            (configs[0].name.as_str(), configs[0].request.as_str()),
            ("Run", "launch")
        );
        let root = Path::new("/p");
        let vars = variables(root, Some(Path::new("/p/src/main.py")));
        let env = |k: &str| (k == "HOME_X").then(|| "h".to_string());
        let body = substitute(&configs[0].body, &vars, &env);
        assert_eq!(body["program"], "/p/src/main.py");
        assert_eq!(body["cwd"], "/p");
        assert_eq!(body["args"], json!(["main", "h", "${nope}"]));
        assert_eq!(vars["relativeFile"], "src/main.py");
        assert_eq!(substitute_str("a ${file", &vars, &env), "a ${file");
    }

    #[test]
    fn falls_back_to_the_debugger_configurations_for_the_language() {
        let d: DebuggerContribution = serde_json::from_value(json!({
            "type": "debugpy", "label": "Python", "languages": ["python"], "command": "python3",
            "configurations": [{ "name": "Current File", "request": "launch", "program": "${file}" }]
        }))
        .unwrap();
        let got = defaults_for([&d].into_iter(), Some("python"));
        assert_eq!(got.len(), 1);
        assert_eq!(got[0]["type"], "debugpy");
        assert!(defaults_for([&d].into_iter(), Some("rust")).is_empty());
        assert!(defaults_for([&d].into_iter(), None).is_empty());
    }
}
