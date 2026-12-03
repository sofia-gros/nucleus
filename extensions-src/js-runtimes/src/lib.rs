//! 公式の Node.js / Bun / Deno の Extension。
//!
//! - タイトルバーの ▶ に、`package.json` の `scripts` と `deno.json` の `tasks` を並べる。
//!   ▶ を押すと新しいターミナルで `npm run <名前>`（pnpm・yarn・bun も）か `deno task <名前>` を実行する。
//!   パッケージマネージャーは `packageManager` の欄、なければロックファイルから決める。
//! - 「JS: Run Script…」で一覧から選んで実行する。
//! - Deno の言語サーバー（`deno lsp`）とスニペットは extension.yaml の宣言だけ（コードは要らない）。
//!
//! `build.sh` で WASM にして package/ に置く。

use std::cell::RefCell;

use nucleus_extension_api::{Extension, WorkspaceEvent, export_extension, host, ui::UiEvent};

/// 1 つの実行の構成。
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// `<ツール>:<名前>`。
    pub key: String,
    pub label: String,
    pub command: String,
    pub args: Vec<String>,
    /// 中身（`vite --port 3000` など）。
    pub detail: String,
}

/// プロジェクトのフォルダの頭のファイルを読む（無ければ None）。
pub trait Files {
    fn read(&self, name: &str) -> Option<String>;
    fn exists(&self, name: &str) -> bool {
        self.read(name).is_some()
    }
}

/// `package.json` の scripts を動かすパッケージマネージャー。
pub fn package_manager(package: &serde_json::Value, files: &impl Files) -> &'static str {
    if let Some(pm) = package["packageManager"].as_str() {
        for name in ["pnpm", "yarn", "bun", "npm"] {
            if pm.starts_with(&format!("{name}@")) || pm == name {
                return name;
            }
        }
    }
    for (lock, name) in [
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("package-lock.json", "npm"),
    ] {
        if files.exists(lock) {
            return name;
        }
    }
    "npm"
}

/// よく使う名前を先に（残りはファイルの順）。
const FIRST: [&str; 6] = ["dev", "start", "serve", "build", "test", "lint"];

fn ordered(names: Vec<(String, String)>) -> Vec<(String, String)> {
    let rank = |n: &str| FIRST.iter().position(|f| *f == n).unwrap_or(FIRST.len());
    let mut v: Vec<(usize, (String, String))> = names.into_iter().enumerate().collect();
    v.sort_by_key(|(i, (n, _))| (rank(n), *i));
    v.into_iter().map(|(_, x)| x).collect()
}

/// 開いているフォルダで選べる構成。
pub fn configs(files: &impl Files) -> Vec<Config> {
    let mut out = Vec::new();
    for name in ["deno.json", "deno.jsonc"] {
        let Some(text) = files.read(name) else { continue };
        let v: serde_json::Value = serde_json::from_str(&strip_comments(&text)).unwrap_or_default();
        let tasks = v["tasks"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, t)| {
                        // `"dev": "deno run -A main.ts"` か `"dev": { "command": "…" }`。
                        let cmd = t.as_str().or_else(|| t["command"].as_str()).unwrap_or_default();
                        (k.clone(), cmd.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (task, cmd) in ordered(tasks) {
            out.push(Config {
                key: format!("deno:{task}"),
                label: format!("deno: {task}"),
                command: "deno".into(),
                args: vec!["task".into(), task],
                detail: cmd,
            });
        }
        break;
    }
    if let Some(text) = files.read("package.json") {
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        let pm = package_manager(&v, files);
        let scripts = v["scripts"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, s)| (k.clone(), s.as_str().unwrap_or_default().to_string()))
                    .collect()
            })
            .unwrap_or_default();
        for (script, cmd) in ordered(scripts) {
            out.push(Config {
                key: format!("{pm}:{script}"),
                label: format!("{pm}: {script}"),
                command: pm.into(),
                args: vec!["run".into(), script],
                detail: cmd,
            });
        }
        out.push(Config {
            key: format!("{pm}:$install"),
            label: format!("{pm}: install"),
            command: pm.into(),
            args: vec!["install".into()],
            detail: "Install the dependencies in package.json".into(),
        });
    }
    out
}

/// `//`・`/* */` のコメントを外す（deno.jsonc。文字列の中はそのまま）。
fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = ' ';
                for c in chars.by_ref() {
                    if prev == '*' && c == '/' {
                        break;
                    }
                    prev = c;
                }
            }
            c => out.push(c),
        }
    }
    // 最後の `,`（`, }`）も許す。
    let mut clean = String::with_capacity(out.len());
    for c in out.chars() {
        if matches!(c, '}' | ']') {
            let t = clean.trim_end().len();
            if clean[..t].ends_with(',') {
                clean.truncate(t - 1);
            }
        }
        clean.push(c);
    }
    clean
}

struct Workspace;

impl Files for Workspace {
    fn read(&self, name: &str) -> Option<String> {
        host::read_file(name).ok()
    }
}

#[derive(Default)]
struct State {
    configs: Vec<Config>,
    selected: String,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

impl State {
    fn refresh(&mut self) {
        self.configs = configs(&Workspace);
        if !self.configs.iter().any(|c| c.key == self.selected) {
            self.selected = self.configs.first().map(|c| c.key.clone()).unwrap_or_default();
        }
        let items: Vec<host::Choice> = self.configs.iter().map(choice).collect();
        host::set_run_configs(&items, &self.selected);
    }

    fn run(&self, key: &str) -> Result<(), String> {
        let c = self
            .configs
            .iter()
            .find(|c| c.key == key)
            .ok_or("Open a folder with package.json or deno.json first.")?;
        host::run_in_terminal(&c.label, &c.command, &c.args, None)
    }
}

fn choice(c: &Config) -> host::Choice {
    let icon = if c.args.first().is_some_and(|a| a == "install") {
        "download"
    } else if c.key.ends_with(":test") {
        "flask-conical"
    } else if c.key.ends_with(":build") {
        "hammer"
    } else {
        "play"
    };
    host::Choice {
        key: c.key.clone(),
        label: c.label.clone(),
        detail: Some(if c.detail.is_empty() {
            format!("{} {}", c.command, c.args.join(" "))
        } else {
            c.detail.clone()
        }),
        icon: Some(icon.into()),
    }
}

struct JsRuntimes;

impl Extension for JsRuntimes {
    fn activate() -> Result<(), String> {
        with(State::refresh);
        Ok(())
    }

    fn run_command(id: String) -> Result<(), String> {
        with(|s| match id.as_str() {
            "js-runtimes.run" => {
                s.refresh();
                let key = s.selected.clone();
                s.run(&key)
            }
            "js-runtimes.pick" => {
                s.refresh();
                if s.configs.is_empty() {
                    return Err("No package.json scripts or deno.json tasks in this folder.".into());
                }
                let items: Vec<host::Choice> = s.configs.iter().map(choice).collect();
                host::quick_pick("pick", "Run a script or task…", &items);
                Ok(())
            }
            _ => Err(format!("unknown command `{id}`")),
        })
    }

    fn on_event(event: WorkspaceEvent) {
        let refresh = match &event {
            WorkspaceEvent::RootChanged(_) | WorkspaceEvent::WindowFocused => true,
            WorkspaceEvent::FileSaved(path) => {
                matches!(path.as_str(), "package.json" | "deno.json" | "deno.jsonc")
            }
        };
        if refresh {
            with(State::refresh);
        }
    }

    fn handle_ui_event(view: String, key: String, event: UiEvent) -> Result<(), String> {
        with(|s| match (view.as_str(), event) {
            ("$run", UiEvent::Change(k)) => {
                s.selected = k;
                Ok(())
            }
            ("$run", _) => s.run(&key),
            ("$quickpick", UiEvent::Submit(k)) => {
                s.selected = k.clone();
                let items: Vec<host::Choice> = s.configs.iter().map(choice).collect();
                host::set_run_configs(&items, &s.selected);
                s.run(&k)
            }
            _ => Ok(()),
        })
    }
}

export_extension!(JsRuntimes);

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    struct Fake(HashMap<&'static str, &'static str>);

    impl Files for Fake {
        fn read(&self, name: &str) -> Option<String> {
            self.0.get(name).map(|s| s.to_string())
        }
    }

    fn keys(f: &Fake) -> Vec<String> {
        configs(f).into_iter().map(|c| c.key).collect()
    }

    #[test]
    fn lists_scripts_with_the_projects_package_manager() {
        let pkg =
            r#"{ "scripts": { "lint": "eslint .", "preview": "vite preview", "dev": "vite", "build": "vite build" } }"#;
        let f = Fake(HashMap::from([("package.json", pkg)]));
        assert_eq!(
            keys(&f),
            ["npm:dev", "npm:build", "npm:lint", "npm:preview", "npm:$install"]
        );
        let dev = &configs(&f)[0];
        assert_eq!(
            (dev.command.as_str(), dev.args.clone()),
            ("npm", vec!["run".to_string(), "dev".to_string()])
        );
        assert_eq!(dev.detail, "vite");

        let f = Fake(HashMap::from([("package.json", pkg), ("bun.lock", "")]));
        assert_eq!(configs(&f)[0].command, "bun");
        let f = Fake(HashMap::from([("package.json", pkg), ("yarn.lock", "")]));
        assert_eq!(configs(&f)[0].command, "yarn");
        let with_field = r#"{ "packageManager": "pnpm@9.1.0", "scripts": { "start": "node ." } }"#;
        let f = Fake(HashMap::from([("package.json", with_field), ("package-lock.json", "")]));
        assert_eq!(keys(&f), ["pnpm:start", "pnpm:$install"]);
    }

    #[test]
    fn lists_deno_tasks_from_jsonc() {
        let deno = r#"{
  // コメント
  "tasks": {
    "test": "deno test",
    "dev": { "command": "deno run -A --watch main.ts", "description": "…" }, /* 後ろ */
  },
}"#;
        let f = Fake(HashMap::from([("deno.jsonc", deno)]));
        let c = configs(&f);
        assert_eq!(
            c.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(),
            ["deno:dev", "deno:test"]
        );
        assert_eq!(c[0].args, ["task", "dev"]);
        assert_eq!(c[0].detail, "deno run -A --watch main.ts");
        assert!(configs(&Fake(HashMap::new())).is_empty());
    }
}
