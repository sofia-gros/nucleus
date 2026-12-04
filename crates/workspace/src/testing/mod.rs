//! テスト（Test の画面の中身）。探し方・動かし方・結果の読み方は拡張機能の `contributes.test_runners`。
//! Core は、プロジェクトのファイルからテストを探し、コマンドを動かし、出力から結果を読んで画面に出すだけ。

pub(crate) mod panel;

use std::collections::{BTreeMap, HashMap};

use extension_host::manifest::TestRunnerContribution;
use gpui_kit::{Context, Window, component::WindowExt as _, component::notification::Notification};
use i18n::Translate as _;
use regex::Regex;
use remote::RemoteExt as _;

use crate::Workspace;
use panel::{Row, RowKind, Scope, Status, TestPanelEvent};

/// 出力パネルのチャンネル。
const CHANNEL: &str = "test";
/// 探すファイルの数の上限（大きなプロジェクトで止まらないように）。
const MAX_FILES: usize = 2000;
/// 1つのファイルの大きさの上限。
const MAX_FILE_SIZE: u64 = 1 << 20;

/// プロジェクトのテストをすべて動かす。
#[derive(Clone, PartialEq, Debug, Default, gpui_kit::Action)]
#[action(namespace = workspace, no_json)]
pub struct RunAllTests;

/// 開いているファイルのテストを動かす。
#[derive(Clone, PartialEq, Debug, Default, gpui_kit::Action)]
#[action(namespace = workspace, no_json)]
pub struct RunTestsInFile;

/// カーソルのあるテストを動かす。
#[derive(Clone, PartialEq, Debug, Default, gpui_kit::Action)]
#[action(namespace = workspace, no_json)]
pub struct RunTestAtCursor;

/// 見つけたテスト1つ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TestItem {
    pub name: String,
    /// 外側から順のまとまり（class・describe・mod）。
    pub suites: Vec<String>,
    /// 0 から数える。
    pub line: usize,
}

impl TestItem {
    pub fn id(&self) -> String {
        self.suites
            .iter()
            .chain(std::iter::once(&self.name))
            .cloned()
            .collect::<Vec<_>>()
            .join("::")
    }

    fn full_name(&self) -> String {
        self.suites
            .iter()
            .chain(std::iter::once(&self.name))
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// まとまりの見出し（画面に出す）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SuiteItem {
    pub path: Vec<String>,
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TestFile {
    /// `contributes.test_runners` の `id`。
    pub runner: String,
    pub suites: Vec<SuiteItem>,
    pub tests: Vec<TestItem>,
}

#[derive(Default)]
pub(crate) struct Testing {
    /// プロジェクトからの相対パス（`/` 区切り）ごと。
    pub files: BTreeMap<String, TestFile>,
    /// (相対パス, `id`) ごとの結果。
    pub status: HashMap<(String, String), Status>,
    pub discovering: bool,
    /// 動いているコマンドの数。
    pub running: usize,
    generation: u64,
}

/// 正規表現が当たった位置の行と、その行のインデントの幅（タブは 4）。
fn line_info(text: &str, offset: usize) -> (usize, usize) {
    let line = text[..offset].matches('\n').count();
    let start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let indent = text[start..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum();
    (line, indent)
}

/// ファイルの中身からテストを探す。
pub(crate) fn discover(runner: &TestRunnerContribution, text: &str) -> TestFile {
    // (行, インデント, まとまりか, 名前)
    let mut found: Vec<(usize, usize, bool, String)> = Vec::new();
    let mut scan = |sources: &[String], suite: bool| {
        for src in sources {
            let Ok(re) = Regex::new(src) else { continue };
            for c in re.captures_iter(text) {
                let Some(m) = c.name("name") else { continue };
                let (line, indent) = line_info(text, m.start());
                found.push((line, indent, suite, m.as_str().to_string()));
            }
        }
    };
    scan(&runner.suites, true);
    scan(&runner.tests, false);
    // 同じ行では、まとまりを先に（その行のテストはまとまりの中ではない）。
    found.sort_by_key(|a| (a.0, !a.2));
    found.dedup_by(|a, b| a.0 == b.0 && a.2 == b.2);

    let mut file = TestFile {
        runner: runner.id.clone(),
        ..TestFile::default()
    };
    let mut stack: Vec<(usize, String)> = Vec::new();
    for (line, indent, suite, name) in found {
        while stack.last().is_some_and(|(i, _)| *i >= indent) {
            stack.pop();
        }
        let path: Vec<String> = stack.iter().map(|(_, n)| n.clone()).collect();
        if suite {
            let mut p = path;
            p.push(name.clone());
            file.suites.push(SuiteItem { path: p, line });
            stack.push((indent, name));
        } else {
            file.tests.push(TestItem {
                name,
                suites: path,
                line,
            });
        }
    }
    file
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Passed,
    Failed,
    Skipped,
}

/// 出力から結果を読む（行ごと。失敗 → 飛ばした → 通った の順に当てる）。
pub(crate) fn parse_results(runner: &TestRunnerContribution, output: &str) -> Vec<(String, Outcome)> {
    let r = &runner.results;
    let patterns: Vec<(Regex, Outcome)> = [
        (Some(&r.failed), Outcome::Failed),
        (r.skipped.as_ref(), Outcome::Skipped),
        (Some(&r.passed), Outcome::Passed),
    ]
    .into_iter()
    .filter_map(|(src, o)| Some((Regex::new(src?).ok()?, o)))
    .collect();
    let mut out = Vec::new();
    for line in output.lines() {
        for (re, outcome) in &patterns {
            if let Some(name) = re.captures(line).and_then(|c| c.name("name")) {
                out.push((name.as_str().trim().to_string(), *outcome));
                break;
            }
        }
    }
    out
}

/// 出力の名前が、このファイルのこのテストのものか。
/// `id` と同じか、`…::<id>`（pytest の `path::Class::test`）、名前だけ、空白でつないだ名前でもよい。
/// `test_x[1]` のような引数つきの名前は、`[` の前で比べる。
pub(crate) fn result_matches(result: &str, rel: &str, item: &TestItem) -> bool {
    let r = match result.find('[') {
        Some(i) if result.ends_with(']') => &result[..i],
        _ => result,
    };
    // `tests/test_a.py::test_x` のように頭がファイルなら、そのファイルのものだけ。
    if let Some((head, _)) = r.split_once("::")
        && head.contains('.')
        && !(rel.ends_with(head) || head.ends_with(rel))
    {
        return false;
    }
    let id = item.id();
    r == id || r.ends_with(&format!("::{id}")) || r == item.name || r == item.full_name()
}

/// 引数の `${…}` を置き換える。
pub(crate) fn expand(args: &[String], vars: &[(&str, String)]) -> Vec<String> {
    args.iter()
        .map(|a| {
            let mut a = a.clone();
            for (k, v) in vars {
                a = a.replace(&format!("${{{k}}}"), v);
            }
            a
        })
        .collect()
}

/// ファイルのあるフォルダ（プロジェクトからの相対パス。頭なら `.`）。
fn dir_of(rel: &str) -> String {
    rel.rsplit_once('/').map_or(".".to_string(), |(d, _)| d.to_string())
}

/// 有効な拡張機能のテストの宣言。
fn runners(cx: &gpui_kit::App) -> Vec<TestRunnerContribution> {
    extension_host::ExtensionStore::get(cx)
        .map(|s| {
            s.enabled()
                .flat_map(|e| e.manifest.contributes.test_runners.iter().cloned())
                .collect()
        })
        .unwrap_or_default()
}

/// 1回のコマンド。
struct Run {
    runner: TestRunnerContribution,
    args: Vec<String>,
    /// 結果を待つテスト（相対パス, テスト）。
    targets: Vec<(String, TestItem)>,
}

impl Workspace {
    /// プロジェクトのテストを探し直す。
    pub(crate) fn discover_tests(&mut self, cx: &mut Context<Self>) {
        let runners = runners(cx);
        self.testing.generation += 1;
        let generation = self.testing.generation;
        let root = self.project.read(cx).root();
        let (Some(root), false) = (root, runners.is_empty()) else {
            self.testing.files.clear();
            self.testing.discovering = false;
            self.refresh_test_panel(cx);
            return;
        };
        self.testing.discovering = true;
        self.refresh_test_panel(cx);
        let client = cx.remote();
        let list = client.list_files(&root);
        let excludes = project::Excludes::new(&settings::ActiveSettings::get(cx).files.exclude);
        cx.spawn(async move |this, cx| {
            let files = list.await.unwrap_or_default();
            let mut found = BTreeMap::new();
            let candidates = files
                .into_iter()
                .filter(|f| !excludes.is_excluded(f))
                .filter_map(|f| Some((runners.iter().find(|r| r.matches(&f))?, f)))
                .take(MAX_FILES);
            for (runner, rel) in candidates {
                let Ok(bytes) = client.read_file(&root.join(&rel), MAX_FILE_SIZE).await else {
                    continue;
                };
                let file = discover(runner, &String::from_utf8_lossy(&bytes));
                if !file.tests.is_empty() {
                    found.insert(rel, file);
                }
            }
            this.update(cx, |this, cx| {
                if this.testing.generation != generation {
                    return;
                }
                this.testing.files = found;
                this.testing.discovering = false;
                this.refresh_test_panel(cx);
            })
            .ok();
        })
        .detach();
    }

    /// 保存したファイルがテストのファイルなら、そのファイルだけ探し直す。
    pub(crate) fn test_file_saved(&mut self, path: &std::path::Path, text: &str, cx: &mut Context<Self>) {
        let Some(rel) = self.relative_path(path, cx) else {
            return;
        };
        let Some(runner) = runners(cx).into_iter().find(|r| r.matches(&rel)) else {
            return;
        };
        let file = discover(&runner, text);
        if file.tests.is_empty() {
            self.testing.files.remove(&rel);
        } else {
            self.testing.files.insert(rel, file);
        }
        self.refresh_test_panel(cx);
    }

    fn relative_path(&self, path: &std::path::Path, cx: &gpui_kit::App) -> Option<String> {
        let root = self.project.read(cx).root()?;
        let rel = path.strip_prefix(&root).ok()?;
        Some(rel.to_string_lossy().replace('\\', "/"))
    }

    /// 画面の行を作り直して渡す。
    pub(crate) fn refresh_test_panel(&mut self, cx: &mut Context<Self>) {
        let t = &self.testing;
        let status = |rel: &str, id: &str| t.status.get(&(rel.to_string(), id.to_string())).copied();
        let mut rows = Vec::new();
        let (mut passed, mut failed) = (0, 0);
        for (rel, file) in &t.files {
            let all: Vec<Status> = file
                .tests
                .iter()
                .map(|i| status(rel, &i.id()).unwrap_or(Status::Idle))
                .collect();
            passed += all.iter().filter(|s| **s == Status::Passed).count();
            failed += all.iter().filter(|s| **s == Status::Failed).count();
            rows.push(Row {
                kind: RowKind::File,
                depth: 0,
                label: rel.clone(),
                status: Status::combine(&all),
                scope: Scope::File(rel.clone()),
                rel: rel.clone(),
                line: 0,
            });
            // まとまりの見出しと、テストを行の順に並べる。
            let mut items: Vec<(usize, Row)> = Vec::new();
            for s in &file.suites {
                let inner: Vec<Status> = file
                    .tests
                    .iter()
                    .filter(|i| i.suites.starts_with(&s.path))
                    .map(|i| status(rel, &i.id()).unwrap_or(Status::Idle))
                    .collect();
                if inner.is_empty() {
                    continue;
                }
                items.push((
                    s.line,
                    Row {
                        kind: RowKind::Suite,
                        depth: s.path.len(),
                        label: s.path.last().cloned().unwrap_or_default(),
                        status: Status::combine(&inner),
                        scope: Scope::File(rel.clone()),
                        rel: rel.clone(),
                        line: s.line,
                    },
                ));
            }
            for i in &file.tests {
                items.push((
                    i.line,
                    Row {
                        kind: RowKind::Test,
                        depth: i.suites.len() + 1,
                        label: i.name.clone(),
                        status: status(rel, &i.id()).unwrap_or(Status::Idle),
                        scope: Scope::Test(rel.clone(), i.id()),
                        rel: rel.clone(),
                        line: i.line,
                    },
                ));
            }
            items.sort_by_key(|(l, r)| (*l, r.kind != RowKind::Suite));
            rows.extend(items.into_iter().map(|(_, r)| r));
        }
        let available = !runners(cx).is_empty();
        let (discovering, running) = (t.discovering, t.running > 0);
        self.test_panel.update(cx, |p, cx| {
            p.rows = rows;
            p.available = available;
            p.discovering = discovering;
            p.running = running;
            p.summary = (passed, failed);
            cx.notify();
        });
    }

    pub(crate) fn on_test_panel_event(&mut self, e: &TestPanelEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            TestPanelEvent::Run(scope) => self.run_tests(scope.clone(), window, cx),
            TestPanelEvent::Refresh => self.discover_tests(cx),
            TestPanelEvent::Open(rel, line) => {
                if let Some(root) = self.project.read(cx).root() {
                    let pos = lsp_types::Position::new(*line as u32, 0);
                    self.open_file_at(root.join(rel), Some(pos), window, cx);
                }
            }
        }
    }

    /// 開いているファイルの（`at_cursor` ならカーソルのある）テストを動かす。
    pub(crate) fn run_tests_in_active(&mut self, at_cursor: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor(cx) else { return };
        let (path, cursor) = {
            let e = editor.read(cx);
            (e.path().to_path_buf(), e.cursor(cx).line as usize)
        };
        let Some(rel) = self.relative_path(&path, cx) else {
            return;
        };
        let Some(file) = self.testing.files.get(&rel) else {
            window.push_notification(Notification::info(cx.t("core.test.no-tests-in-file")), cx);
            return;
        };
        let scope = if at_cursor {
            // カーソルより上で、いちばん近いテスト。
            match file.tests.iter().filter(|i| i.line <= cursor).max_by_key(|i| i.line) {
                Some(i) => Scope::Test(rel, i.id()),
                None => Scope::File(rel),
            }
        } else {
            Scope::File(rel)
        };
        self.run_tests(scope, window, cx);
    }

    pub(crate) fn run_tests(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.project.read(cx).root() else {
            return;
        };
        let all_runners = runners(cx);
        let runner_of = |id: &str| all_runners.iter().find(|r| r.id == id).cloned();
        let folder = root.to_string_lossy().into_owned();
        let files = &self.testing.files;
        let targets_of = |rel: &str, f: &TestFile| -> Vec<(String, TestItem)> {
            f.tests.iter().map(|i| (rel.to_string(), i.clone())).collect()
        };
        let mut runs = Vec::new();
        match &scope {
            Scope::All => {
                let mut by_runner: BTreeMap<String, Vec<(String, TestItem)>> = BTreeMap::new();
                for (rel, f) in files {
                    by_runner
                        .entry(f.runner.clone())
                        .or_default()
                        .extend(targets_of(rel, f));
                }
                for (id, targets) in by_runner {
                    let Some(runner) = runner_of(&id) else { continue };
                    let args = expand(&runner.run_all, &[("workspaceFolder", folder.clone())]);
                    runs.push(Run { runner, args, targets });
                }
            }
            Scope::File(rel) => {
                if let Some(f) = files.get(rel)
                    && let Some(runner) = runner_of(&f.runner)
                {
                    let vars = [
                        ("file", rel.clone()),
                        ("dir", dir_of(rel)),
                        ("workspaceFolder", folder.clone()),
                    ];
                    let args = expand(&runner.run_file, &vars);
                    runs.push(Run {
                        runner,
                        args,
                        targets: targets_of(rel, f),
                    });
                }
            }
            Scope::Test(rel, id) => {
                if let Some(f) = files.get(rel)
                    && let Some(runner) = runner_of(&f.runner)
                    && let Some(item) = f.tests.iter().find(|i| &i.id() == id)
                {
                    let vars = [
                        ("file", rel.clone()),
                        ("dir", dir_of(rel)),
                        ("workspaceFolder", folder.clone()),
                        ("name", item.name.clone()),
                        ("id", item.id()),
                        ("fullName", item.full_name()),
                    ];
                    let (args, targets) = match &runner.run_test {
                        Some(a) => (expand(a, &vars), vec![(rel.clone(), item.clone())]),
                        None => (expand(&runner.run_file, &vars), targets_of(rel, f)),
                    };
                    runs.push(Run { runner, args, targets });
                }
            }
        }
        if runs.is_empty() {
            return;
        }
        let title = cx.t("core.test.output-title").to_string();
        self.output.update(cx, |o, cx| o.append(CHANNEL, &title, "", true, cx));
        for run in runs {
            for (rel, item) in &run.targets {
                self.testing.status.insert((rel.clone(), item.id()), Status::Running);
            }
            self.testing.running += 1;
            let line = format!("$ {} {}\n", run.runner.command, run.args.join(" "));
            self.output
                .update(cx, |o, cx| o.append(CHANNEL, &title, &line, false, cx));
            let task = cx.remote().run_process(remote::ProcessSpec {
                program: run.runner.command.clone(),
                args: run.args.clone(),
                cwd: Some(remote::wire(&root)),
                env: Vec::new(),
                stdin: None,
            });
            let title = title.clone();
            cx.spawn_in(window, async move |this, cx| {
                let result = task.await;
                this.update_in(cx, |this, window, cx| {
                    this.finish_test_run(run, result, &title, window, cx)
                })
                .ok();
            })
            .detach();
        }
        self.refresh_test_panel(cx);
    }

    fn finish_test_run(
        &mut self,
        run: Run,
        result: Result<remote::ProcessOutput, remote::RemoteError>,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.testing.running = self.testing.running.saturating_sub(1);
        let (text, success, code) = match &result {
            Ok(out) => {
                let mut t = String::from_utf8_lossy(&out.stdout).into_owned();
                t.push_str(&String::from_utf8_lossy(&out.stderr));
                (t, out.success(), out.code.unwrap_or(-1))
            }
            Err(e) => (format!("{}\n", e.message), false, -1),
        };
        let results = parse_results(&run.runner, &text);
        let mut failed = false;
        for (rel, item) in &run.targets {
            let mine: Vec<Outcome> = results
                .iter()
                .filter(|(name, _)| result_matches(name, rel, item))
                .map(|(_, o)| *o)
                .collect();
            let status = if mine.contains(&Outcome::Failed) {
                Status::Failed
            } else if mine.contains(&Outcome::Passed) {
                Status::Passed
            } else if mine.contains(&Outcome::Skipped) {
                Status::Skipped
            } else if success {
                // 結果の行が無くても、コマンドが通ればテストも通った。
                Status::Passed
            } else {
                Status::Unknown
            };
            failed |= matches!(status, Status::Failed | Status::Unknown);
            self.testing.status.insert((rel.clone(), item.id()), status);
        }
        self.output.update(cx, |o, cx| {
            o.append(CHANNEL, title, &text, false, cx);
            if self.testing.running == 0 {
                o.finish(CHANNEL, code, cx);
            }
        });
        // VS Code と同じく、失敗したら出力を見せる。
        if failed {
            self.show_output(window, cx);
        }
        self.refresh_test_panel(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runner(yaml: &str) -> TestRunnerContribution {
        serde_yaml_ng::from_str(yaml).unwrap()
    }

    fn pytest() -> TestRunnerContribution {
        runner(
            r#"
id: pytest
label: pytest
patterns: [test_*.py]
tests: ['(?m)^\s*(?:async\s+)?def (?P<name>test\w*)']
suites: ['(?m)^\s*class (?P<name>Test\w*)']
command: python3
run_all: [-m, pytest, -v]
run_file: [-m, pytest, -v, "${file}"]
run_test: [-m, pytest, -v, "${file}::${id}"]
results: { passed: '^(?P<name>\S+) PASSED', failed: '^(?P<name>\S+) FAILED', skipped: '^(?P<name>\S+) SKIPPED' }
"#,
        )
    }

    #[test]
    fn finds_tests_inside_and_outside_classes() {
        let src = "import x\n\ndef test_top():\n    pass\n\nclass TestMath:\n    def test_add(self):\n        pass\n\n    async def test_sub(self):\n        pass\n\ndef helper():\n    pass\n\ndef test_last():\n    pass\n";
        let f = discover(&pytest(), src);
        let ids: Vec<(String, usize)> = f.tests.iter().map(|t| (t.id(), t.line)).collect();
        assert_eq!(
            ids,
            [
                ("test_top".into(), 2),
                ("TestMath::test_add".into(), 6),
                ("TestMath::test_sub".into(), 9),
                ("test_last".into(), 15)
            ]
        );
        assert_eq!(
            f.suites,
            [SuiteItem {
                path: vec!["TestMath".into()],
                line: 5
            }]
        );
    }

    #[test]
    fn tests_can_span_lines_and_nest_in_describe() {
        let rust = runner(
            r#"
id: cargo
label: cargo test
patterns: ["*.rs"]
tests: ['#\[test\]\s*(?:#\[[^\]]*\]\s*)*fn (?P<name>\w+)']
suites: ['(?m)^\s*mod (?P<name>\w+)']
command: cargo
run_all: [test]
run_file: [test]
results: { passed: '^test (?P<name>\S+) \.\.\. ok', failed: '^test (?P<name>\S+) \.\.\. FAILED' }
"#,
        );
        let src = "fn a() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() {}\n    #[test]\n    #[ignore]\n    fn slow() {}\n}\n";
        let f = discover(&rust, src);
        let ids: Vec<(String, usize)> = f.tests.iter().map(|t| (t.id(), t.line)).collect();
        assert_eq!(ids, [("tests::adds".into(), 4), ("tests::slow".into(), 7)]);
        let out = "running 2 tests\ntest tests::adds ... ok\ntest tests::slow ... FAILED\n";
        let r = parse_results(&rust, out);
        assert_eq!(
            r,
            [
                ("tests::adds".into(), Outcome::Passed),
                ("tests::slow".into(), Outcome::Failed)
            ]
        );

        let js = runner(
            r#"
id: node
label: node --test
patterns: ["*.test.js"]
tests: ['(?m)^\s*(?:it|test)\(\s*[''"](?P<name>[^''"]+)']
suites: ['(?m)^\s*describe\(\s*[''"](?P<name>[^''"]+)']
command: node
run_all: [--test]
run_file: [--test, "${file}"]
results: { passed: '^\s*✔ (?P<name>.+?)(?: \(\d.*\))?$', failed: '^\s*✖ (?P<name>.+?)(?: \(\d.*\))?$' }
"#,
        );
        let src = "describe('math', () => {\n  it('adds numbers', () => {});\n});\ntest(\"top level\", () => {});\n";
        let f = discover(&js, src);
        let ids: Vec<String> = f.tests.iter().map(TestItem::id).collect();
        assert_eq!(ids, ["math::adds numbers", "top level"]);
        let r = parse_results(&js, "▶ math\n  ✔ adds numbers (0.4ms)\n✖ top level (1ms)\n");
        assert!(result_matches(&r[0].0, "a.test.js", &f.tests[0]));
        assert_eq!(r[1], ("top level".into(), Outcome::Failed));
    }

    #[test]
    fn results_match_by_id_path_or_name() {
        let item = TestItem {
            name: "test_add".into(),
            suites: vec!["TestMath".into()],
            line: 0,
        };
        let rel = "tests/test_math.py";
        assert!(result_matches("tests/test_math.py::TestMath::test_add", rel, &item));
        assert!(result_matches("TestMath::test_add", rel, &item));
        assert!(result_matches(
            "tests/test_math.py::TestMath::test_add[2-3]",
            rel,
            &item
        ));
        assert!(!result_matches("tests/test_other.py::TestMath::test_add", rel, &item));
        assert!(!result_matches("TestMath::test_add_more", rel, &item));
        let r = parse_results(
            &pytest(),
            "tests/test_math.py::TestMath::test_add PASSED [50%]\ntests/test_math.py::test_x FAILED\n",
        );
        assert_eq!(r[0].1, Outcome::Passed);
        assert_eq!(r[1], ("tests/test_math.py::test_x".into(), Outcome::Failed));
        assert_eq!(
            expand(&pytest().run_test.unwrap(), &[("file", rel.into()), ("id", item.id())]),
            ["-m", "pytest", "-v", "tests/test_math.py::TestMath::test_add"]
        );
    }
}
