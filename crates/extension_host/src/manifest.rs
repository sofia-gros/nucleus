//! `extension.yaml`（docs/ARCHITECTURE.md §4）。Extension は1種類だけで、できることは権限で宣言する。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use theme::ExtTokenDecl;

/// Host が今サポートしている API の版。
pub const CORE_API: u32 = 1;
pub const UI_API: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// `<publisher>.<name>`（小文字・数字・`-`）。
    pub id: String,
    /// 表示名。`%key%` と書くと i18n キー。
    pub name: String,
    pub version: String,
    pub publisher: String,
    #[serde(default)]
    pub description: Option<String>,
    /// ソースのリポジトリ（例: GitHub の URL）。詳細のタブにリンクで出す。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default)]
    pub api: Api,
    #[serde(default)]
    pub depends: Vec<String>,
    /// 要る Nucleus の版（semver の条件。例 `>=1.2.0`）。合わない Nucleus は入れず、読み込まない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nucleus: Option<String>,
    #[serde(default)]
    pub permissions: BTreeMap<String, Vec<String>>,
    /// 独自の Token（`theme.tokens` 権限）。
    #[serde(default)]
    pub tokens: BTreeMap<String, ExtTokenDecl>,
    /// テーマファイル（`theme.colors` 権限）。マニフェストからの相対パス。
    #[serde(default)]
    pub themes: Vec<String>,
    /// アイコンテーマ（`theme.icons` 権限、Nucleus 1.2.0）。マニフェストからの相対パスの JSON（`icon_theme.rs`）。
    #[serde(default)]
    pub icon_themes: Vec<String>,
    /// syntax テーマ（`theme.syntax` 権限、Nucleus 1.2.0）。色分けの色だけの JSON（`theme::SyntaxTheme`）。
    #[serde(default)]
    pub syntax_themes: Vec<String>,
    /// 文言（`<lang>.ftl` を置くディレクトリ。`locale.messages` / `locale.pack` 権限）。
    #[serde(default)]
    pub l10n: Option<String>,
    /// 言語パック（`locale.pack` 権限）。
    #[serde(default)]
    pub locale: Option<LocalePack>,
    #[serde(default)]
    pub contributes: Contributes,
    /// WASM（P5）。データだけの Extension では省略する。
    #[serde(default)]
    pub main: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Api {
    #[serde(default)]
    pub core: Option<u32>,
    #[serde(default)]
    pub ui: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalePack {
    /// BCP 47 の言語タグ（例: `ja`, `es`）。
    pub language: String,
    /// 言語の表示名（その言語で書く。例: `日本語`）。
    pub label: String,
    /// 翻訳対象（`core` や Extension の ID）。
    #[serde(default)]
    pub translates: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contributes {
    #[serde(default)]
    pub commands: Vec<CommandContribution>,
    /// ファイルと言語の対応（`language` 権限）。
    #[serde(default)]
    pub languages: Vec<LanguageContribution>,
    /// 言語サーバーの起動方法（`language` 権限の `servers`）。
    #[serde(default)]
    pub language_servers: Vec<LanguageServerContribution>,
    /// 言語サーバー以外の整形（Prettier・Black など。`language: [formatters]` と `process: [<コマンド>]`）。
    #[serde(default)]
    pub formatters: Vec<FormatterContribution>,
    /// タスク（ビルド・テストなど。`task: [providers]` と `process: [<コマンド>]`）。コマンドパレットの
    /// 「タスクの実行」に `tasks.json` のものと並べて出す。
    #[serde(default)]
    pub tasks: Vec<TaskContribution>,
    /// タスクの出力から問題を読む決まり（`task: [matchers]`）。`tasks.json` や `tasks` から `$<名前>` で使う。
    #[serde(default)]
    pub problem_matchers: Vec<ProblemMatcher>,
    /// デバッグアダプターの起動方法と、最初の起動構成（`debug: [adapters]` と `process: [<コマンド>]`）。
    #[serde(default)]
    pub debuggers: Vec<DebuggerContribution>,
    /// AI のエージェントの起動方法（ACP。`ai: [agents]` と `process: [<コマンド>]`）。Zed の agent_servers と同じ。
    #[serde(default)]
    pub agent_servers: Vec<AgentServerContribution>,
    /// テストの探し方・動かし方・結果の読み方（`test: [runners]` と `process: [<コマンド>]`）。
    #[serde(default)]
    pub test_runners: Vec<TestRunnerContribution>,
    /// プレビュー（`editor: [preview]`、画面は Core）。
    #[serde(default)]
    pub previews: Vec<PreviewContribution>,
    /// 言語サーバーなしで作るアウトライン（`editor: [outline]`）。
    #[serde(default)]
    pub outlines: Vec<OutlineContribution>,
    /// スニペット（`language` 権限の `snippets`、VS Code と同じ形の JSON）。補完に出す。
    #[serde(default)]
    pub snippets: Vec<SnippetContribution>,
    /// ドックに置くビュー（ui@1、`ui: [panel.<場所>]` の権限）。
    #[serde(default)]
    pub views: Vec<ViewContribution>,
    /// 利用者が拡張機能の画面で変えられる設定（権限不要。値は `get-setting` で読む）。
    #[serde(default)]
    pub settings: Vec<SettingContribution>,
    /// 行番号の横の変更の印のための「元の内容」の取り方（`editor: [decorate]` と `process: [<コマンド>]`）。
    /// Nucleus がファイルを開いた・保存した・ウィンドウに戻ったときにこのコマンドを実行し、標準出力を元の内容にする。
    #[serde(default)]
    pub quick_diff: Option<QuickDiffContribution>,
    /// ファイルを、テキストのエディタではなくタブのビューで開く（1.5.0、`ui: [tab]`）。
    #[serde(default)]
    pub custom_editors: Vec<CustomEditorContribution>,
    /// 補完とホバー（1.6.0、`editor: [read]`）。合うファイルで `$complete`・`$hover` が届く。
    #[serde(default)]
    pub completions: Vec<CompletionContribution>,
    /// ようこその画面の「始める」に並べる項目（1.6.0）。押すとコマンドを実行する。
    #[serde(default)]
    pub welcome: Vec<WelcomeContribution>,
    /// インデントの色（Rainbow Indent。`editor: [decorate]`）。値は `settings` の設定から読む。
    #[serde(default)]
    pub indent_colors: Option<IndentColorsContribution>,
    /// 括弧の深さごとの色（Rainbow Brackets。`editor: [decorate]`）。
    #[serde(default)]
    pub bracket_colors: Option<BracketColorsContribution>,
}

/// インデントの色。WASM は要らない（Nucleus が設定の値を読んで描く）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndentColorsContribution {
    /// 塗り方を選ぶ設定（`enum`、値は `line`＝縦線だけ・`fill`＝インデント全体）。無ければ `line`。
    #[serde(default)]
    pub style: Option<String>,
    /// 深さごとの色の設定（`color`）。深さ 1 から順に使い、足りなければ最初に戻る。
    pub colors: Vec<String>,
    /// `fill` のときの濃さの設定（`number`、0〜1）。色の透明度に掛ける。無ければ 0.15。
    #[serde(default)]
    pub fill_opacity: Option<String>,
}

/// 括弧の深さごとの色。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BracketColorsContribution {
    /// 深さごとの色の設定（`color`）。
    pub colors: Vec<String>,
}

/// 補完とホバーを出すファイル（1.6.0）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompletionContribution {
    /// ファイル名のパターン（`*.rs`、`sunrise-mod.toml`）。大文字と小文字は区別しない。
    pub patterns: Vec<String>,
    /// 打つと補完を出す文字（英数字と `_` はいつも出す）。
    #[serde(default)]
    pub triggers: Vec<String>,
    /// `$hover` も送る。
    #[serde(default)]
    pub hover: bool,
}

impl CompletionContribution {
    pub fn matches(&self, file_name: &str) -> bool {
        let name = file_name.to_ascii_lowercase();
        self.patterns.iter().any(|p| glob(&p.to_ascii_lowercase(), &name))
    }
}

/// ようこその画面の項目（1.6.0）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WelcomeContribution {
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Lucide のアイコン名。
    #[serde(default)]
    pub icon: Option<String>,
    /// `contributes.commands` のコマンド。
    pub command: String,
}

/// ファイルをビューで開く（VS Code の Custom Editor）。`render` には `<view>@<ワークスペースからの相対パス>` が渡る。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomEditorContribution {
    /// `location: tab` のビューの id。
    pub view: String,
    /// ファイル名のパターン（`*.png`、`*.screen.json`、`icon.png`）。大文字と小文字は区別しない。
    pub patterns: Vec<String>,
    /// `default` ならいつもこれで開く。`option` なら「別の方法で開く」からだけ。
    #[serde(default)]
    pub priority: CustomEditorPriority,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CustomEditorPriority {
    #[default]
    Default,
    Option,
}

impl CustomEditorContribution {
    /// ファイル名がパターンに合うか（`*` は何文字でも）。
    pub fn matches(&self, file_name: &str) -> bool {
        let name = file_name.to_ascii_lowercase();
        self.patterns.iter().any(|p| glob(&p.to_ascii_lowercase(), &name))
    }
}

fn glob(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((head, rest)) => {
            let Some(tail) = name.strip_prefix(head) else {
                return false;
            };
            if rest.is_empty() {
                return true;
            }
            (0..=tail.len())
                .filter(|i| tail.is_char_boundary(*i))
                .any(|i| glob(rest, &tail[i..]))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuickDiffContribution {
    pub command: String,
    /// `${path}` はワークスペースからの相対パス（`/` 区切り）に置き換える。
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingKind {
    /// `options` の中から1つ選ぶ。
    Enum,
    Boolean,
    /// 数（小数も可）。`min` / `max` で範囲を決められる。
    Number,
    /// 色（`#rrggbb` か `#rrggbbaa` の文字列）。
    Color,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingContribution {
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub kind: SettingKind,
    #[serde(default)]
    pub options: Vec<SettingOption>,
    /// `number` の下限と上限。
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    pub default: serde_json::Value,
}

impl SettingContribution {
    /// この設定の値として正しいか。
    pub fn accepts(&self, v: &serde_json::Value) -> bool {
        match self.kind {
            SettingKind::Boolean => v.is_boolean(),
            SettingKind::Enum => v.as_str().is_some_and(|s| self.options.iter().any(|o| o.value == s)),
            SettingKind::Number => v
                .as_f64()
                .is_some_and(|n| n.is_finite() && self.min.is_none_or(|m| n >= m) && self.max.is_none_or(|m| n <= m)),
            SettingKind::Color => v.as_str().and_then(theme::Color::parse_hex).is_some(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewLocation {
    Left,
    Right,
    Bottom,
    /// それぞれのエディタの右側（MiniMap など）。
    Editor,
    /// エディタのタブ（1.5.0）。`host.open-tab` か `custom_editors` で開く。
    Tab,
}

impl ViewLocation {
    pub fn permission(self) -> &'static str {
        match self {
            ViewLocation::Left => "panel.left",
            ViewLocation::Right => "panel.right",
            ViewLocation::Bottom => "panel.bottom",
            ViewLocation::Editor => "editor.side",
            ViewLocation::Tab => "tab",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewContribution {
    pub id: String,
    pub title: String,
    /// Lucide のアイコン名（kebab-case）。
    #[serde(default)]
    pub icon: Option<String>,
    pub location: ViewLocation,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandContribution {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageContribution {
    /// エディタの言語名。例: `rust`
    pub name: String,
    /// 画面に出す名前（省くと `name` の先頭を大文字にしたもの）。例: `C++`
    #[serde(default)]
    pub title: Option<String>,
    /// 拡張子（`.` なし。`d.ts` のように `.` を含むものも書ける）。
    #[serde(default)]
    pub extensions: Vec<String>,
    /// ファイル名そのもの（例: `Dockerfile`）。
    #[serde(default)]
    pub file_names: Vec<String>,
    /// 言語サーバーに渡す languageId（省くと `name`）。例: `jsx` の `javascriptreact`
    #[serde(default)]
    pub lsp_id: Option<String>,
    /// 行コメントの印（「行をコメントにする」で使う）。例: `//`
    #[serde(default)]
    pub line_comment: Option<String>,
    /// ブロックコメントの始めと終わり。例: `["/*", "*/"]`
    #[serde(default)]
    pub block_comment: Option<[String; 2]>,
    /// 色分けの文法（tree-sitter の文法を WASM にしたもの、Nucleus 1.2.0）。
    /// ファイル名の `<名前>.wasm` の名前が文法の名前（`tree_sitter_<名前>` を出しているもの）。
    #[serde(default)]
    pub grammar: Option<String>,
    /// 文法の問い合わせのフォルダ（`highlights.scm`・`injections.scm`・`locals.scm`。無いものは空）。
    #[serde(default)]
    pub queries: Option<String>,
    /// `injections.scm` が埋め込む言語（例: HTML の `javascript`・`css`）。
    #[serde(default)]
    pub injection_languages: Vec<String>,
}

impl Manifest {
    /// 拡張機能の種類（ストアの絞り込みに使う）。宣言している中身から決める。
    pub fn categories(&self) -> Vec<&'static str> {
        let c = &self.contributes;
        let mut out = Vec::new();
        if !c.languages.is_empty() {
            out.push("language");
        }
        if !c.language_servers.is_empty() {
            out.push("language-server");
        }
        if !c.formatters.is_empty() {
            out.push("formatter");
        }
        if !c.tasks.is_empty() || !c.problem_matchers.is_empty() {
            out.push("task");
        }
        if !c.snippets.is_empty() {
            out.push("snippets");
        }
        if !c.debuggers.is_empty() {
            out.push("debugger");
        }
        if !c.agent_servers.is_empty() {
            out.push("ai");
        }
        if !c.test_runners.is_empty() {
            out.push("testing");
        }
        if !self.themes.is_empty() || !self.syntax_themes.is_empty() {
            out.push("theme");
        }
        if !self.icon_themes.is_empty() {
            out.push("icons");
        }
        if self.locale.is_some() {
            out.push("locale");
        }
        out
    }
}

impl LanguageContribution {
    /// 画面に出す名前。
    pub fn title(&self) -> String {
        if let Some(t) = &self.title {
            return t.clone();
        }
        let mut c = self.name.chars();
        c.next()
            .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
            .unwrap_or_default()
    }

    /// 言語サーバーに渡す languageId。
    pub fn lsp_id(&self) -> &str {
        self.lsp_id.as_deref().unwrap_or(&self.name)
    }

    /// 文法の名前（`grammars/tsx.wasm` なら `tsx`）。
    pub fn grammar_name(&self) -> Option<&str> {
        let file = self.grammar.as_deref()?.rsplit('/').next()?;
        file.strip_suffix(".wasm")
    }
}

/// スニペットのファイル。`{ "名前": { "prefix": "fn", "body": ["fn ${1:name}() {", "\t$0", "}"], "description": "…" } }`。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnippetContribution {
    /// 言語名（エディタの言語。`rust`・`yaml` など）。
    pub language: String,
    /// マニフェストからの相対パス。
    pub path: String,
}

/// デバッガー（DAP のアダプター）。`.nucleus/launch.json`（または `.vscode/launch.json`）の
/// 起動構成の `type` がこの `type` のとき、このアダプターを使う。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebuggerContribution {
    /// 起動構成の `type`（例: `debugpy`）。
    #[serde(rename = "type")]
    pub kind: String,
    /// 画面に出す名前（例: `Python (debugpy)`）。
    pub label: String,
    /// 対象の言語名（launch.json が無いとき、開いているファイルの言語で選ぶ）。
    #[serde(default)]
    pub languages: Vec<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// launch.json が無いときに使う起動構成（`name`・`request` と、アダプターへそのまま渡す欄）。
    /// `${file}`・`${workspaceFolder}` などは Nucleus が置き換える。
    #[serde(default)]
    pub configurations: Vec<serde_json::Value>,
}

/// AI のエージェント（ACP: Agent Client Protocol で話すプログラム。例: Claude Code・Gemini CLI・Codex）。
/// 画面（AI パネル）と ACP のクライアントは Core。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentServerContribution {
    /// 拡張機能の中で一意の名前（例: `claude`）。
    pub id: String,
    /// 画面に出す名前（例: `Claude Code`）。
    pub label: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// エージェントに足す環境変数。
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
    /// 見つからないときに利用者に見せる入れ方（コマンドか URL）。
    #[serde(default)]
    pub install: Option<String>,
    /// ログインが要るときに見せる、ターミナルで動かすログインのコマンド（例: `claude /login`）。
    #[serde(default)]
    pub login: Option<String>,
}

/// プレビュー（画面は Core）。言語のファイルを、隣のタブに描いて見せる。編集すると描き直す。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewContribution {
    /// プレビューする言語（`contributes.languages` の `name`）。
    pub languages: Vec<String>,
    /// 描き方。Core が描けるのは `markdown` と `html`。
    pub format: String,
}

/// Core が描けるプレビューの形。
pub const PREVIEW_FORMATS: &[&str] = &["markdown", "html"];

/// 言語サーバーが無いときのアウトライン（記号の一覧）を、1 行ずつ正規表現で作る。WASM は要らない。
///
/// `name` の組が記号の名前。`level` の組があれば、その文字数で深さを決める（`###` なら 3 段目）。
/// 無ければすべて 1 段目。`fences` の文字で始まる行は囲み（コードなど）の始まりと終わりで、中は数えない。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineContribution {
    pub languages: Vec<String>,
    pub patterns: Vec<String>,
    #[serde(default)]
    pub fences: Vec<String>,
}

/// アウトラインの 1 つの記号（行は 0 から、深さも 0 から）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineItem {
    pub name: String,
    pub depth: usize,
    pub line: usize,
}

impl OutlineContribution {
    fn regexes(&self) -> Vec<Result<regex::Regex, String>> {
        self.patterns
            .iter()
            .map(|p| match regex::Regex::new(p) {
                Ok(r) if r.capture_names().any(|n| n == Some("name")) => Ok(r),
                Ok(_) => Err(format!("アウトラインの `{p}` に `(?P<name>…)` が無い")),
                Err(e) => Err(format!("アウトラインの `{p}` が読めない: {e}")),
            })
            .collect()
    }

    /// 文章からアウトラインを作る。
    pub fn items(&self, text: &str) -> Vec<OutlineItem> {
        let regexes: Vec<_> = self.regexes().into_iter().flatten().collect();
        let mut out = Vec::new();
        let mut fenced = false;
        for (line, l) in text.lines().enumerate() {
            let t = l.trim_start();
            if self.fences.iter().any(|f| t.starts_with(f.as_str())) {
                fenced = !fenced;
                continue;
            }
            if fenced {
                continue;
            }
            for r in &regexes {
                let Some(c) = r.captures(l) else { continue };
                let Some(name) = c.name("name").map(|m| m.as_str().trim()).filter(|n| !n.is_empty()) else {
                    continue;
                };
                let depth = c
                    .name("level")
                    .map_or(0, |m| m.as_str().chars().count().saturating_sub(1));
                out.push(OutlineItem {
                    name: name.to_string(),
                    depth,
                    line,
                });
                break;
            }
        }
        out
    }
}

/// テストの探し方と動かし方（Test の画面は Core）。WASM は要らない。
///
/// テストはファイルの中身を正規表現で探す（`name` の組が名前）。`suites`（class・describe・mod など）に
/// 当たった行よりインデントが深いテストは、そのまとまりの中。動かすときの引数では、`${file}`（プロジェクトからの
/// 相対パス、`/` 区切り）・`${name}`・`${id}`（まとまりと名前を `::` でつないだもの）・`${fullName}`（空白で
/// つないだもの）・`${dir}`（ファイルのあるフォルダ、頭なら `.`）・`${workspaceFolder}` を置き換える。結果は出力（標準出力と標準エラー）を行ごとに `results` の
/// 正規表現で読む。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestRunnerContribution {
    pub id: String,
    /// 画面に出す名前（例: `pytest`）。
    pub label: String,
    /// テストのファイル名のパターン（`test_*.py`・`*.test.js`）。`/` を含むならプロジェクトからの相対パスと比べる。
    pub patterns: Vec<String>,
    /// テストを見つける正規表現。複数行にまたがってよい（`#\[test\]\s*fn (?P<name>\w+)`）。
    pub tests: Vec<String>,
    #[serde(default)]
    pub suites: Vec<String>,
    pub command: String,
    /// すべてのテストを動かす引数。
    pub run_all: Vec<String>,
    /// 1つのファイルのテストを動かす引数。
    pub run_file: Vec<String>,
    /// 1つのテストを動かす引数（無ければファイルごと動かす）。
    #[serde(default)]
    pub run_test: Option<Vec<String>>,
    pub results: TestResultPatterns,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestResultPatterns {
    /// 通ったテストの行（`name` の組がテストの名前か `${id}` の形）。
    pub passed: String,
    pub failed: String,
    #[serde(default)]
    pub skipped: Option<String>,
}

impl TestRunnerContribution {
    /// プロジェクトからの相対パス（`/` 区切り）が、テストのファイルか。
    pub fn matches(&self, rel: &str) -> bool {
        let rel = rel.to_ascii_lowercase();
        let name = rel.rsplit('/').next().unwrap_or(&rel);
        self.patterns.iter().any(|p| {
            let p = p.to_ascii_lowercase();
            if p.contains('/') {
                glob(&p, &rel)
            } else {
                glob(&p, name)
            }
        })
    }

    /// 正規表現の誤り（`name` の組が無いものも）。
    fn regex_errors(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut check = |what: &str, src: &str| match regex::Regex::new(src) {
            Ok(r) if r.capture_names().any(|n| n == Some("name")) => {}
            Ok(_) => out.push(format!(
                "テストの `{}` の {what} `{src}` に `(?P<name>…)` が無い",
                self.id
            )),
            Err(e) => out.push(format!("テストの `{}` の {what} `{src}` が読めない: {e}", self.id)),
        };
        for t in &self.tests {
            check("tests", t);
        }
        for t in &self.suites {
            check("suites", t);
        }
        check("results.passed", &self.results.passed);
        check("results.failed", &self.results.failed);
        if let Some(sk) = &self.results.skipped {
            check("results.skipped", sk);
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageServerContribution {
    /// 対象の言語名（`languages` の `name`）。
    pub language: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub initialization_options: Option<serde_json::Value>,
    /// どれかがプロジェクトのフォルダの頭にあるときだけ使う（例: Deno の `deno.json`）。空なら条件なし。
    #[serde(default)]
    pub when_root_has: Vec<String>,
    /// どれかがプロジェクトのフォルダの頭にあれば使わない（例: Deno のプロジェクトでは Node の言語サーバーを使わない）。
    #[serde(default)]
    pub unless_root_has: Vec<String>,
    /// サーバーが見つからないときに利用者に見せる入れ方（コマンドか URL。1.2.1 から）。
    #[serde(default)]
    pub install: Option<String>,
}

/// 整形のコマンド。ファイルの中身を標準入力に渡し、標準出力を整形した中身として受け取る。
/// `args` の `${path}` はファイルの絶対パス、`${relative_path}` はプロジェクトのフォルダからのパスになる。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormatterContribution {
    /// 設定 `editor.default_formatter` で選ぶ名前（例: `prettier`）。
    pub name: String,
    /// 対象の言語名（`languages` の `name`）。
    pub languages: Vec<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// どれかがプロジェクトのフォルダの頭にあるときだけ使う（例: `.prettierrc`）。空なら条件なし。
    #[serde(default)]
    pub when_root_has: Vec<String>,
}

/// 拡張機能のタスク。`args`・`cwd` では `${workspaceFolder}`・`${file}` などが使える（`tasks.json` と同じ）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskContribution {
    /// コマンドパレットに出す名前。
    pub label: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// 名前の横に出す説明。
    #[serde(default)]
    pub detail: Option<String>,
    /// `build` か `test`（「ビルドタスクの実行」などで選ぶ）。
    #[serde(default)]
    pub group: Option<String>,
    /// 出力から問題を読む決まりの名前（`$rustc` など）。
    #[serde(default)]
    pub problem_matcher: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    /// どれかがプロジェクトのフォルダの頭にあるときだけ出す（例: `Cargo.toml`）。空なら条件なし。
    #[serde(default)]
    pub when_root_has: Vec<String>,
}

impl TaskContribution {
    pub fn applies(&self, has: impl Fn(&str) -> bool) -> bool {
        self.when_root_has.is_empty() || self.when_root_has.iter().any(|f| has(f))
    }
}

/// タスクの出力から問題を読む決まり（VS Code の problemMatcher と同じ形）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProblemMatcher {
    /// `$<名前>` で使う名前（拡張機能の宣言だけ）。
    #[serde(default)]
    pub name: String,
    /// 問題の一覧に出す出どころ（VS Code の `source`。無ければ `owner`）。
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    /// ファイルのパスの読み方: `"relative"`（既定、プロジェクトのフォルダから）・`"absolute"`・
    /// `"autodetect"`・`["relative", "<フォルダ>"]`。
    #[serde(default, alias = "fileLocation")]
    pub file_location: Option<serde_json::Value>,
    /// 重さが読めないときの重さ（`error`・`warning`・`info`）。
    #[serde(default)]
    pub severity: Option<String>,
    /// 1 行か、続く何行かの決まり。
    pub pattern: Patterns,
}

/// 1 つか、続く行ごとの決まりの並び。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Patterns {
    One(ProblemPattern),
    Many(Vec<ProblemPattern>),
}

impl Default for Patterns {
    fn default() -> Self {
        Patterns::Many(Vec::new())
    }
}

impl Patterns {
    pub fn list(&self) -> Vec<ProblemPattern> {
        match self {
            Patterns::One(p) => vec![p.clone()],
            Patterns::Many(v) => v.clone(),
        }
    }
}

/// 1 行の決まり。数は正規表現の何番目の組か（VS Code と同じ）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProblemPattern {
    pub regexp: String,
    #[serde(default)]
    pub file: Option<usize>,
    /// `file:line:col` のような場所をまとめて読む組。
    #[serde(default)]
    pub location: Option<usize>,
    #[serde(default)]
    pub line: Option<usize>,
    #[serde(default)]
    pub column: Option<usize>,
    #[serde(default, alias = "endLine")]
    pub end_line: Option<usize>,
    #[serde(default, alias = "endColumn")]
    pub end_column: Option<usize>,
    #[serde(default)]
    pub severity: Option<usize>,
    #[serde(default)]
    pub code: Option<usize>,
    #[serde(default)]
    pub message: Option<usize>,
}

impl FormatterContribution {
    pub fn applies(&self, has: impl Fn(&str) -> bool) -> bool {
        self.when_root_has.is_empty() || self.when_root_has.iter().any(|f| has(f))
    }
}

impl LanguageServerContribution {
    /// このプロジェクトで使うか。`has`: プロジェクトのフォルダの頭にそのファイルがあるか。
    pub fn applies(&self, has: impl Fn(&str) -> bool) -> bool {
        (self.when_root_has.is_empty() || self.when_root_has.iter().any(|f| has(f)))
            && !self.unless_root_has.iter().any(|f| has(f))
    }
}

/// この Nucleus の版（Cargo.toml の版。リリースのタグと同じ）。
pub const NUCLEUS_VERSION: &str = env!("CARGO_PKG_VERSION");

/// `nucleus` の条件にこの Nucleus が合うか。合わなければ利用者に見せる理由。
pub fn check_nucleus(requirement: Option<&str>) -> Result<(), String> {
    let Some(req) = requirement.map(str::trim).filter(|r| !r.is_empty()) else {
        return Ok(());
    };
    let parsed = semver::VersionReq::parse(req).map_err(|e| format!("nucleus `{req}` が読めない: {e}"))?;
    let mut current = semver::Version::parse(NUCLEUS_VERSION).map_err(|e| e.to_string())?;
    // 開発版・ベータ版（1.2.0-beta.1）も 1.2.0 として比べる。
    current.pre = semver::Prerelease::EMPTY;
    if parsed.matches(&current) {
        Ok(())
    } else {
        Err(format!(
            "Nucleus {req} が必要（この Nucleus は {NUCLEUS_VERSION}）。Nucleus を更新してください"
        ))
    }
}

/// 権限の一覧（docs/ARCHITECTURE.md §4.2）。`(カテゴリ, 値, 強い権限か)`。
/// `network` と `process` の値はホスト名・コマンド名なので自由。
const KNOWN: &[(&str, &str, bool)] = &[
    ("theme", "colors", false),
    ("theme", "tokens", false),
    ("theme", "icons", false),
    ("theme", "syntax", false),
    ("locale", "messages", false),
    ("locale", "pack", false),
    ("language", "grammars", false),
    ("language", "servers", true),
    ("language", "formatters", false),
    ("language", "snippets", false),
    ("task", "providers", false),
    ("task", "matchers", false),
    ("debug", "adapters", true),
    ("ai", "agents", true),
    ("test", "runners", false),
    ("editor", "preview", false),
    ("editor", "outline", false),
    ("editor", "read", false),
    ("editor", "edit", true),
    ("editor", "decorate", false),
    ("workspace", "fs.read", false),
    ("workspace", "fs.write", true),
    ("ui", "panel.left", false),
    ("ui", "panel.right", false),
    ("ui", "panel.bottom", false),
    ("ui", "editor.side", false),
    ("ui", "tree.decorate", false),
    ("ui", "tab", false),
    ("ui", "overlay", false),
    ("ui", "statusbar", false),
    ("ui", "titlebar", false),
    ("ui", "menu", false),
    ("ui", "dialog", false),
    ("editor", "diagnostics", false),
];

/// 1つの権限（表示用）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permission {
    pub category: String,
    pub value: String,
    pub strong: bool,
}

impl Manifest {
    pub fn from_yaml(src: &str) -> Result<Manifest, String> {
        serde_yaml_ng::from_str(src).map_err(|e| e.to_string())
    }

    pub fn has(&self, category: &str, value: &str) -> bool {
        self.permissions
            .get(category)
            .is_some_and(|v| v.iter().any(|x| x == value))
    }

    /// 宣言された権限（強い権限の印つき）。
    pub fn permission_list(&self) -> Vec<Permission> {
        let mut out = Vec::new();
        for (cat, values) in &self.permissions {
            for v in values {
                let strong = match cat.as_str() {
                    "network" | "process" => true,
                    "ui" if v.starts_with("replace.") => true,
                    _ => KNOWN.iter().any(|(c, k, s)| c == cat && k == v && *s),
                };
                out.push(Permission {
                    category: cat.clone(),
                    value: v.clone(),
                    strong,
                });
            }
        }
        out
    }

    pub fn uses_ui(&self) -> bool {
        self.permissions.contains_key("ui")
    }

    /// 検証する。エラーがあれば読み込まない。
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        let id_ok = |s: &str| {
            let parts: Vec<&str> = s.split('.').collect();
            parts.len() >= 2
                && parts.iter().all(|p| {
                    !p.is_empty()
                        && p.chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                })
        };
        if !id_ok(&self.id) {
            errors.push(format!(
                "id `{}` は `<publisher>.<name>`（小文字・数字・-）で書く",
                self.id
            ));
        }
        if !self.id.starts_with(&format!("{}.", self.publisher)) {
            errors.push(format!("id `{}` は publisher `{}` で始める", self.id, self.publisher));
        }
        for (cat, values) in &self.permissions {
            match cat.as_str() {
                "network" | "process" => {
                    if values.iter().any(|v| v.is_empty() || v.contains('*')) {
                        errors.push(format!("`{cat}` には具体的な名前を書く（ワイルドカード不可）"));
                    }
                }
                "ui" => {
                    for v in values {
                        let known = v.starts_with("replace.") || KNOWN.iter().any(|(c, k, _)| *c == "ui" && k == v);
                        if !known {
                            errors.push(format!("未知の権限 `ui.{v}`"));
                        }
                    }
                }
                _ => {
                    if !KNOWN.iter().any(|(c, _, _)| c == cat) {
                        errors.push(format!("未知の権限カテゴリ `{cat}`"));
                        continue;
                    }
                    for v in values {
                        if !KNOWN.iter().any(|(c, k, _)| c == cat && k == v) {
                            errors.push(format!("未知の権限 `{cat}.{v}`"));
                        }
                    }
                }
            }
        }
        // API の版
        match self.api.core {
            Some(v) if v > CORE_API => {
                errors.push(format!("api.core {v} はこの Nucleus では使えない（{CORE_API} まで）"))
            }
            _ => {}
        }
        if self.main.is_some() && self.api.core.is_none() {
            errors.push("main（WASM）を使うときは api.core を書く".into());
        }
        if !self.contributes.commands.is_empty() && self.main.is_none() {
            errors.push("contributes.commands を実行するには main（WASM）が必要".into());
        }
        for c in &self.contributes.commands {
            if !c
                .id
                .starts_with(&format!("{}.", self.id.split_once('.').map_or("", |(_, n)| n)))
            {
                errors.push(format!(
                    "コマンド `{}` は `{}.` で始める",
                    c.id,
                    self.id.split_once('.').map_or("", |(_, n)| n)
                ));
            }
        }
        if let Some(q) = &self.contributes.quick_diff {
            if !self.has("editor", "decorate") {
                errors.push("contributes.quick_diff には `editor: [decorate]` の権限が必要".into());
            }
            if !self.has("process", &q.command) {
                errors.push(format!(
                    "contributes.quick_diff には `process: [{}]` の権限が必要",
                    q.command
                ));
            }
        }
        let mut keys = std::collections::HashSet::new();
        for s in &self.contributes.settings {
            if !keys.insert(&s.key) {
                errors.push(format!("設定 `{}` が2回ある", s.key));
            }
            if s.kind == SettingKind::Enum && s.options.is_empty() {
                errors.push(format!("設定 `{}` には options が必要", s.key));
            }
            if !s.accepts(&s.default) {
                errors.push(format!("設定 `{}` の default が正しくない", s.key));
            }
        }
        for v in &self.contributes.views {
            if !self.has("ui", v.location.permission()) {
                errors.push(format!(
                    "ビュー `{}` を置くには `ui: [{}]` の権限が必要",
                    v.id,
                    v.location.permission()
                ));
            }
            if self.main.is_none() {
                errors.push(format!("ビュー `{}` を描くには main（WASM）が必要", v.id));
            }
        }
        for c in &self.contributes.custom_editors {
            let ok = self
                .contributes
                .views
                .iter()
                .any(|v| v.id == c.view && v.location == ViewLocation::Tab);
            if !ok {
                errors.push(format!(
                    "custom_editors の `{}` は、`location: tab` のビューでない",
                    c.view
                ));
            }
            if c.patterns.is_empty() {
                errors.push(format!("custom_editors の `{}` に patterns がない", c.view));
            }
        }
        if !self.contributes.completions.is_empty() {
            if !self.has("editor", "read") {
                errors.push("contributes.completions には `editor: [read]` の権限が必要".into());
            }
            if self.main.is_none() {
                errors.push("contributes.completions には main（WASM）が必要".into());
            }
        }
        let color_keys = |what: &str, keys: &[String], errors: &mut Vec<String>| {
            if keys.is_empty() {
                errors.push(format!("{what} の colors が空"));
            }
            for k in keys {
                let ok = self
                    .contributes
                    .settings
                    .iter()
                    .any(|s| &s.key == k && s.kind == SettingKind::Color);
                if !ok {
                    errors.push(format!("{what} の `{k}` は `type: color` の設定でない"));
                }
            }
        };
        if let Some(c) = &self.contributes.indent_colors {
            color_keys("contributes.indent_colors", &c.colors, &mut errors);
            if let Some(k) = &c.style {
                let ok = self.contributes.settings.iter().any(|s| {
                    &s.key == k
                        && s.kind == SettingKind::Enum
                        && s.options.iter().all(|o| o.value == "line" || o.value == "fill")
                });
                if !ok {
                    errors.push(format!(
                        "contributes.indent_colors の style `{k}` は、値が line か fill の `type: enum` の設定でない"
                    ));
                }
            }
            if let Some(k) = &c.fill_opacity {
                let ok = self.contributes.settings.iter().any(|s| {
                    &s.key == k
                        && s.kind == SettingKind::Number
                        && s.min.is_some_and(|m| m >= 0.0)
                        && s.max.is_some_and(|m| m <= 1.0)
                });
                if !ok {
                    errors.push(format!(
                        "contributes.indent_colors の fill_opacity `{k}` は、min・max が 0〜1 の `type: number` の設定でない"
                    ));
                }
            }
        }
        if let Some(c) = &self.contributes.bracket_colors {
            color_keys("contributes.bracket_colors", &c.colors, &mut errors);
        }
        if (self.contributes.indent_colors.is_some() || self.contributes.bracket_colors.is_some())
            && !self.has("editor", "decorate")
        {
            errors.push("contributes.indent_colors・bracket_colors には `editor: [decorate]` の権限が必要".into());
        }
        for w in &self.contributes.welcome {
            if !self.contributes.commands.iter().any(|c| c.id == w.command) {
                errors.push(format!("welcome の `{}` は contributes.commands にない", w.command));
            }
        }
        if self.uses_ui() && self.api.ui.is_none() {
            errors.push("ui 権限を使うときは api.ui を書く".into());
        }
        if let Some(req) = &self.nucleus
            && let Err(e) = semver::VersionReq::parse(req)
        {
            errors.push(format!("nucleus `{req}` が読めない: {e}"));
        }
        // 宣言と権限の対応
        let need = |cond: bool, cat: &str, v: &str, what: &str, errors: &mut Vec<String>| {
            if cond && !self.has(cat, v) {
                errors.push(format!("{what} には `{cat}: [{v}]` の権限が必要"));
            }
        };
        need(!self.tokens.is_empty(), "theme", "tokens", "tokens", &mut errors);
        need(!self.themes.is_empty(), "theme", "colors", "themes", &mut errors);
        need(
            !self.icon_themes.is_empty(),
            "theme",
            "icons",
            "icon_themes",
            &mut errors,
        );
        need(
            !self.syntax_themes.is_empty(),
            "theme",
            "syntax",
            "syntax_themes",
            &mut errors,
        );
        need(self.locale.is_some(), "locale", "pack", "locale", &mut errors);
        if self.l10n.is_some() && !self.has("locale", "messages") && !self.has("locale", "pack") {
            errors.push("l10n には `locale: [messages]` か `locale: [pack]` の権限が必要".into());
        }
        need(
            !self.contributes.languages.is_empty(),
            "language",
            "grammars",
            "contributes.languages",
            &mut errors,
        );
        for l in &self.contributes.languages {
            if l.grammar.is_some() && l.grammar_name().is_none_or(str::is_empty) {
                errors.push(format!("言語 `{}` の grammar は `.wasm` のファイル", l.name));
            }
            if l.grammar.is_some() && l.queries.is_none() {
                errors.push(format!(
                    "言語 `{}` の grammar には queries（highlights.scm のフォルダ）も要る",
                    l.name
                ));
            }
        }
        need(
            !self.contributes.language_servers.is_empty(),
            "language",
            "servers",
            "contributes.language_servers",
            &mut errors,
        );
        need(
            !self.contributes.formatters.is_empty(),
            "language",
            "formatters",
            "contributes.formatters",
            &mut errors,
        );
        need(
            !self.contributes.tasks.is_empty(),
            "task",
            "providers",
            "contributes.tasks",
            &mut errors,
        );
        need(
            !self.contributes.problem_matchers.is_empty(),
            "task",
            "matchers",
            "contributes.problem_matchers",
            &mut errors,
        );
        need(
            !self.contributes.snippets.is_empty(),
            "language",
            "snippets",
            "contributes.snippets",
            &mut errors,
        );
        for key in self.tokens.keys() {
            if !key.starts_with(&format!("{}.", self.id)) {
                errors.push(format!("Token `{key}` は `{}.` で始める", self.id));
            }
        }
        need(
            !self.contributes.debuggers.is_empty(),
            "debug",
            "adapters",
            "contributes.debuggers",
            &mut errors,
        );
        need(
            !self.contributes.agent_servers.is_empty(),
            "ai",
            "agents",
            "contributes.agent_servers",
            &mut errors,
        );
        if self.has("ai", "agents") {
            let mut seen = std::collections::HashSet::new();
            for a in &self.contributes.agent_servers {
                if !self.has("process", &a.command) {
                    errors.push(format!(
                        "AI `{}` を起動するには `process: [{}]` の権限が必要",
                        a.id, a.command
                    ));
                }
                if a.id.is_empty() || !seen.insert(a.id.as_str()) {
                    errors.push(format!("AI の id `{}` が空か、重なっている", a.id));
                }
            }
        }
        need(
            !self.contributes.test_runners.is_empty(),
            "test",
            "runners",
            "contributes.test_runners",
            &mut errors,
        );
        need(
            !self.contributes.previews.is_empty(),
            "editor",
            "preview",
            "contributes.previews",
            &mut errors,
        );
        for p in &self.contributes.previews {
            if !PREVIEW_FORMATS.contains(&p.format.as_str()) {
                errors.push(format!(
                    "プレビューの format `{}` は描けない（{} のどれか）",
                    p.format,
                    PREVIEW_FORMATS.join("・")
                ));
            }
            if p.languages.is_empty() {
                errors.push("プレビューには languages が必要".to_string());
            }
        }
        need(
            !self.contributes.outlines.is_empty(),
            "editor",
            "outline",
            "contributes.outlines",
            &mut errors,
        );
        for o in &self.contributes.outlines {
            if o.languages.is_empty() || o.patterns.is_empty() {
                errors.push("アウトラインには languages と patterns が必要".to_string());
            }
            errors.extend(o.regexes().into_iter().filter_map(Result::err));
        }
        for t in &self.contributes.test_runners {
            if !self.has("process", &t.command) {
                errors.push(format!(
                    "テストの `{}` を動かすには `process: [{}]` の権限が必要",
                    t.id, t.command
                ));
            }
            if t.patterns.is_empty() || t.tests.is_empty() {
                errors.push(format!("テストの `{}` には patterns と tests が必要", t.id));
            }
            errors.extend(t.regex_errors());
        }
        if self.has("debug", "adapters") {
            for d in &self.contributes.debuggers {
                if !self.has("process", &d.command) {
                    errors.push(format!(
                        "デバッグアダプター `{}` を起動するには `process: [{}]` の権限が必要",
                        d.command, d.command
                    ));
                }
            }
        }
        for t in &self.contributes.tasks {
            if !self.has("process", &t.command) {
                errors.push(format!(
                    "タスクのコマンド `{}` を動かすには `process: [{}]` の権限が必要",
                    t.command, t.command
                ));
            }
        }
        for m in &self.contributes.problem_matchers {
            if m.name.is_empty() || m.name.starts_with('$') {
                errors.push("problem_matchers の `name` は `$` を付けない名前にする".into());
            }
            for p in m.pattern.list() {
                if let Err(e) = regex::Regex::new(&p.regexp) {
                    errors.push(format!("problem_matchers `{}` の regexp が読めない: {e}", m.name));
                }
            }
        }
        for f in &self.contributes.formatters {
            if !self.has("process", &f.command) {
                errors.push(format!(
                    "整形のコマンド `{}` を動かすには `process: [{}]` の権限が必要",
                    f.command, f.command
                ));
            }
        }
        if self.has("language", "servers") {
            for s in &self.contributes.language_servers {
                if !self.has("process", &s.command) {
                    errors.push(format!(
                        "言語サーバー `{}` を起動するには `process: [{}]` の権限が必要",
                        s.command, s.command
                    ));
                }
            }
        }
        errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: &str = r##"
id: anthropic.claude
name: Claude
version: 1.2.0
publisher: anthropic
api: { core: 1, ui: 1 }
permissions:
  ui: [panel.right, tab, statusbar]
  editor: [read, edit]
  network: [api.anthropic.com]
  theme: [tokens]
tokens:
  anthropic.claude.brand: { dark: "#d97757", light: "#c96442", kind: brand }
contributes:
  commands:
    - { id: claude.ask, title: "%cmd.ask%", key: "ctrl-alt-c" }
main: claude.wasm
"##;

    #[test]
    fn agent_servers_need_the_ai_and_process_permissions() {
        let yaml = "id: a.claude\nname: Claude\nversion: 1.0.0\npublisher: a\n\
                    contributes:\n  agent_servers:\n    - id: claude\n      label: Claude Code\n\
                    \x20     command: npx\n      args: [-y, x]\n      env: { A: b }\n";
        let m = Manifest::from_yaml(yaml).unwrap();
        let errors = m.validate();
        assert!(errors.iter().any(|e| e.contains("ai")), "{errors:?}");
        let ok = format!("{yaml}permissions:\n  ai: [agents]\n  process: [npx]\n");
        let m = Manifest::from_yaml(&ok).unwrap();
        assert!(m.validate().is_empty(), "{:?}", m.validate());
        let a = &m.contributes.agent_servers[0];
        assert_eq!((a.label.as_str(), a.env["A"].as_str()), ("Claude Code", "b"));
        assert!(m.categories().contains(&"ai"));
    }

    #[test]
    fn debuggers_need_the_debug_and_process_permissions() {
        let yaml = |perms: &str| {
            format!(
                "id: a.py\nname: n\nversion: 1.0.0\npublisher: a\npermissions: {{ {perms} }}\n\
                 contributes:\n  debuggers:\n    - type: debugpy\n      label: Python\n      languages: [python]\n\
                 \x20     command: python3\n      args: [-m, debugpy.adapter]\n\
                 \x20     configurations: [{{ name: Current File, request: launch, program: \"${{file}}\" }}]\n"
            )
        };
        let m = Manifest::from_yaml(&yaml("debug: [adapters], process: [python3]")).unwrap();
        assert!(m.validate().is_empty(), "{:?}", m.validate());
        let d = &m.contributes.debuggers[0];
        assert_eq!((d.kind.as_str(), d.command.as_str()), ("debugpy", "python3"));
        assert_eq!(d.configurations[0]["program"], "${file}");
        assert!(m.categories().contains(&"debugger"));
        let e = Manifest::from_yaml(&yaml("debug: [adapters]")).unwrap().validate();
        assert!(e.iter().any(|e| e.contains("process: [python3]")), "{e:?}");
        let e = Manifest::from_yaml(&yaml("process: [python3]")).unwrap().validate();
        assert!(e.iter().any(|e| e.contains("debug: [adapters]")), "{e:?}");
    }

    #[test]
    fn test_runners_need_permissions_and_named_patterns() {
        let yaml = |perms: &str, test: &str| {
            format!(
                "id: a.py\nname: n\nversion: 1.0.0\npublisher: a\npermissions: {{ {perms} }}\n\
                 contributes:\n  test_runners:\n    - id: pytest\n      label: pytest\n\
                 \x20     patterns: [test_*.py, \"tests/**/*_check.py\"]\n      tests: ['{test}']\n\
                 \x20     suites: ['^\\s*class (?P<name>Test\\w+)']\n      command: python3\n\
                 \x20     run_all: [-m, pytest]\n      run_file: [-m, pytest, \"${{file}}\"]\n\
                 \x20     results: {{ passed: '(?P<name>\\S+) PASSED', failed: '(?P<name>\\S+) FAILED' }}\n"
            )
        };
        let ok = "^\\s*def (?P<name>test_\\w+)";
        let m = Manifest::from_yaml(&yaml("test: [runners], process: [python3]", ok)).unwrap();
        assert!(m.validate().is_empty(), "{:?}", m.validate());
        let t = &m.contributes.test_runners[0];
        assert!(t.matches("pkg/test_math.py") && t.matches("tests/a/b_check.py") && !t.matches("math.py"));
        assert!(m.categories().contains(&"testing"));
        let e = Manifest::from_yaml(&yaml("test: [runners]", ok)).unwrap().validate();
        assert!(e.iter().any(|e| e.contains("process: [python3]")), "{e:?}");
        let e = Manifest::from_yaml(&yaml("process: [python3]", ok)).unwrap().validate();
        assert!(e.iter().any(|e| e.contains("test: [runners]")), "{e:?}");
        let e = Manifest::from_yaml(&yaml("test: [runners], process: [python3]", "def (test_\\w+)"))
            .unwrap()
            .validate();
        assert!(e.iter().any(|e| e.contains("(?P<name>")), "{e:?}");
    }

    #[test]
    fn previews_and_outlines_are_declared() {
        let yaml = |perms: &str, format: &str, pattern: &str| {
            format!(
                "id: a.md\nname: n\nversion: 1.0.0\npublisher: a\npermissions: {{ {perms} }}\n\
                 contributes:\n  previews:\n    - {{ languages: [markdown], format: {format} }}\n\
                 \x20 outlines:\n    - languages: [markdown]\n      patterns: ['{pattern}']\n\
                 \x20     fences: [\"```\", \"~~~\"]\n"
            )
        };
        let heading = "^\\s*(?P<level>#{1,6})\\s+(?P<name>.+?)(\\s+#+)?\\s*$";
        let m = Manifest::from_yaml(&yaml("editor: [preview, outline]", "markdown", heading)).unwrap();
        assert!(m.validate().is_empty(), "{:?}", m.validate());
        let items = m.contributes.outlines[0].items("# A\ntext\n## B\n```\n# not a heading\n```\n### C ###\n#no");
        let got: Vec<_> = items.iter().map(|i| (i.name.as_str(), i.depth, i.line)).collect();
        assert_eq!(got, [("A", 0, 0), ("B", 1, 2), ("C", 2, 6)]);
        let e = Manifest::from_yaml(&yaml("editor: [outline]", "markdown", heading))
            .unwrap()
            .validate();
        assert!(e.iter().any(|e| e.contains("editor: [preview]")), "{e:?}");
        let e = Manifest::from_yaml(&yaml("editor: [preview, outline]", "pdf", "^(x)"))
            .unwrap()
            .validate();
        assert!(
            e.iter().any(|e| e.contains("pdf")) && e.iter().any(|e| e.contains("(?P<name>")),
            "{e:?}"
        );
    }

    #[test]
    fn rainbow_colors_come_from_color_settings() {
        let yaml = |perms: &str, style_opts: &str| {
            format!(
                "id: a.rainbow\nname: n\nversion: 1.0.0\npublisher: a\npermissions: {{ {perms} }}\n\
                 contributes:\n  settings:\n\
                 \x20   - {{ key: style, title: s, type: enum, options: [{style_opts}], default: line }}\n\
                 \x20   - {{ key: c1, title: c, type: color, default: \"#ff000080\" }}\n\
                 \x20 indent_colors: {{ style: style, colors: [c1] }}\n\
                 \x20 bracket_colors: {{ colors: [c1] }}\n"
            )
        };
        let lf = "{ value: line, label: L }, { value: fill, label: F }";
        let m = Manifest::from_yaml(&yaml("editor: [decorate]", lf)).unwrap();
        assert!(m.validate().is_empty(), "{:?}", m.validate());
        let c = &m.contributes.settings[1];
        assert!(c.accepts(&"#00ff00".into()) && !c.accepts(&"green".into()) && !c.accepts(&"#0f0".into()));
        let e = Manifest::from_yaml(&yaml("", lf)).unwrap().validate();
        assert!(e.iter().any(|e| e.contains("editor: [decorate]")), "{e:?}");
        let e = Manifest::from_yaml(&yaml("editor: [decorate]", "{ value: dots, label: D }"))
            .unwrap()
            .validate();
        assert!(e.iter().any(|e| e.contains("style `style`")), "{e:?}");
        let bad = yaml("editor: [decorate]", lf).replace("colors: [c1] }\n", "colors: [style] }\n");
        let e = Manifest::from_yaml(&bad).unwrap().validate();
        assert!(e.iter().any(|e| e.contains("`style` は `type: color`")), "{e:?}");
    }

    #[test]
    fn servers_can_depend_on_the_project() {
        let m = Manifest::from_yaml(
            "id: a.b\nname: n\nversion: 1.0.0\npublisher: a\npermissions: { language: [servers], process: [deno, tsls] }\n\
             contributes:\n  language_servers:\n\
             \x20   - { language: typescript, command: deno, args: [lsp], when_root_has: [deno.json, deno.jsonc] }\n\
             \x20   - { language: typescript, command: tsls, unless_root_has: [deno.json, deno.jsonc] }\n",
        )
        .unwrap();
        let pick = |files: &[&str]| {
            m.contributes
                .language_servers
                .iter()
                .find(|s| s.applies(|f| files.contains(&f)))
                .map(|s| s.command.clone())
        };
        assert_eq!(pick(&["deno.jsonc"]).as_deref(), Some("deno"));
        assert_eq!(pick(&["package.json"]).as_deref(), Some("tsls"));
        assert_eq!(pick(&[]).as_deref(), Some("tsls"));
    }

    #[test]
    fn checks_the_nucleus_version() {
        assert!(check_nucleus(None).is_ok());
        assert!(check_nucleus(Some(&format!(">={NUCLEUS_VERSION}"))).is_ok());
        assert!(check_nucleus(Some(">=99.0.0")).unwrap_err().contains("99.0.0"));
        assert!(check_nucleus(Some("not a version")).is_err());
        let mut m = Manifest::from_yaml(CLAUDE).unwrap();
        m.nucleus = Some("one".into());
        assert!(m.validate().iter().any(|e| e.contains("nucleus")));
        m.contributes.snippets.push(SnippetContribution {
            language: "rust".into(),
            path: "s.json".into(),
        });
        assert!(m.validate().iter().any(|e| e.contains("snippets")));
    }

    #[test]
    fn parses_and_validates_the_architecture_example() {
        let m = Manifest::from_yaml(CLAUDE).unwrap();
        assert!(m.validate().is_empty(), "{:?}", m.validate());
        let strong: Vec<_> = m
            .permission_list()
            .into_iter()
            .filter(|p| p.strong)
            .map(|p| p.value)
            .collect();
        assert_eq!(strong, vec!["edit", "api.anthropic.com"]);
        assert!(m.uses_ui());
    }

    #[test]
    fn rejects_undeclared_features_and_unknown_permissions() {
        let m = Manifest::from_yaml(
            r##"
id: someone.thing
name: T
version: 0.1.0
publisher: someone
permissions: { theme: [colorz], magic: [x], network: ["*"] }
tokens: { other.thing.c: { dark: "#000000", light: "#ffffff" } }
themes: [a.json]
"##,
        )
        .unwrap();
        let e = m.validate().join("\n");
        assert!(e.contains("theme.colorz"));
        assert!(e.contains("magic"));
        assert!(e.contains("ワイルドカード"));
        assert!(e.contains("themes には `theme: [colors]`"));
        assert!(e.contains("Token `other.thing.c`"));
    }

    #[test]
    fn ui_needs_an_api_version_and_servers_need_process_permission() {
        let m = Manifest::from_yaml(
            r#"
id: x.y
name: Y
version: 1.0.0
publisher: x
permissions: { ui: [tab], language: [servers] }
contributes:
  language_servers: [{ language: rust, command: rust-analyzer }]
"#,
        )
        .unwrap();
        let e = m.validate().join("\n");
        assert!(e.contains("api.ui"));
        assert!(e.contains("process: [rust-analyzer]"));
    }

    #[test]
    fn unknown_fields_are_errors() {
        assert!(Manifest::from_yaml("id: a.b\nname: n\nversion: 1\npublisher: a\nmian: x.wasm\n").is_err());
    }
}
