//! PlutoLib（Horizon の Fabric API）。手で書いた一覧は持たず、リリースの `pluto-lib.hnmod` の中のソースを読む。
//!
//! - 使うと決めたとき（新しい Mod のフォームの「PlutoLib」、「Mod: Add PlutoLib Dependency」）: リリースページから
//!   条件に合う `pluto-lib.hnmod` を取り（GitHub の SHA-256 と照らす）、中の API のソースを `target/pluto-lib/` に
//!   展開し、`horizon-mixin.toml` の `[dependencies]` に版を書き、ランチャー（`horizon-launcher mods add-github`）で
//!   ゲームに入れる。
//! - 「対応した版」: 依存の条件（`pluto_lib = "^0.1"` など、書いてあれば）に合うもののうち、プロジェクトの
//!   `[compatibility] horizon_revision` と同じ Horizon で作られたもの。無ければ条件に合う一番新しいもの。
//! - 展開したソースから、`pluto_lib::` で使える名前（`exports.rs`）と、イベント
//!   （`impl X { pub const NAME: &'static Event<引数, 戻り値> }`）を読む。補完・ホバー・「Mod: Find PlutoLib Event…」に使う。

use std::collections::{BTreeMap, HashMap};

use nucleus_extension_api::{
    host,
    ui::{CompletionItem, CompletionKind, TextQuery, completion},
};

/// PlutoLib のリリースがあるリポジトリ。
pub const REPO: &str = "sofia-gros/horizon-mods";
/// 展開する場所（プロジェクトの中。`cargo clean` で消えたら取り直す）。
pub const CACHE: &str = "target/pluto-lib";
/// ▶ のビルドで、Mod を依存（PlutoLib）と並べるフォルダ。版ごとに分ける（古い版のファイルが混ざらない）。
pub const DEV: &str = "target/horizon-dev";
const ASSET: &str = "pluto-lib.hnmod";
const TAG_PREFIX: &str = "pluto-lib-v";
/// `.hnmod` の中の API のソース。
const SRC_IN_BUNDLE: &str = "mixins/pluto_lib/api/src/";

// ---------------------------------------------------------------------------------------------------------------
// リリースを選んで取る
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub tag: String,
    pub url: String,
    /// GitHub が出す `sha256:…` の 16 進（無いこともある）。
    pub sha256: Option<String>,
}

/// リリースの一覧（GitHub の API の JSON）から、PlutoLib の `.hnmod` があるものを新しい順に。
pub fn candidates(json: &str) -> Vec<Candidate> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut out: Vec<(String, Candidate)> = list
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            if !tag.starts_with(TAG_PREFIX) {
                return None;
            }
            let asset = r["assets"]
                .as_array()?
                .iter()
                .find(|a| a["name"].as_str() == Some(ASSET))?;
            let url = asset["browser_download_url"].as_str()?;
            if !url.starts_with("https://github.com/") {
                return None;
            }
            let when = r["published_at"].as_str().unwrap_or_default().to_string();
            Some((
                when,
                Candidate {
                    tag: tag.into(),
                    url: url.into(),
                    sha256: asset["digest"]
                        .as_str()
                        .and_then(|d| d.strip_prefix("sha256:"))
                        .map(str::to_ascii_lowercase),
                },
            ))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().map(|(_, c)| c).collect()
}

/// `.hnmod` を開いた中身。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bundle {
    pub version: String,
    pub horizon: String,
    /// `api/src/` からの相対パスと中身。
    pub sources: Vec<(String, String)>,
    /// `.hnmod` の全部（`horizon-native.json` と `mixins/pluto_lib/…`）。ビルドに使う。
    pub all: Vec<(String, String)>,
}

pub fn unpack(bytes: &[u8]) -> Result<Bundle, String> {
    use std::io::Read as _;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("{ASSET}: {e}"))?;
    let mut b = Bundle::default();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| format!("{ASSET}: {e}"))?;
        let name = f.name().replace('\\', "/");
        let safe = !name.split('/').any(|p| p.is_empty() || p == ".." || p == ".");
        if !safe || !f.is_file() || !(name == "horizon-native.json" || name.starts_with("mixins/pluto_lib/")) {
            continue;
        }
        total += f.size();
        if total > 64 << 20 {
            return Err(format!("{ASSET}: too large"));
        }
        let mut text = String::new();
        f.read_to_string(&mut text).map_err(|e| format!("{name}: {e}"))?;
        if name == "horizon-native.json" {
            let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))?;
            if v["id"].as_str() != Some("pluto_lib") {
                return Err(format!("{ASSET} is not PlutoLib"));
            }
            b.version = v["version"].as_str().unwrap_or_default().into();
            b.horizon = v["horizon"].as_str().unwrap_or_default().into();
        } else if name.starts_with(SRC_IN_BUNDLE) && name.ends_with(".rs") {
            b.sources.push((name[SRC_IN_BUNDLE.len()..].to_string(), text.clone()));
        }
        b.all.push((name, text));
    }
    if b.version.is_empty() || !b.sources.iter().any(|(p, _)| p == "lib.rs") {
        return Err(format!("{ASSET} has no PlutoLib API inside"));
    }
    Ok(b)
}

/// 依存の条件（Cargo の semver の書き方）に合う。条件が読めなければ合うことにする。
pub fn satisfies(version: &str, requirement: Option<&str>) -> bool {
    let Some(req) = requirement else { return true };
    let (Ok(v), Ok(r)) = (semver::Version::parse(version), semver::VersionReq::parse(req)) else {
        return true;
    };
    r.matches(&v)
}

/// 版から依存の条件を作る（`0.1.3` → `^0.1`、`1.2.0` → `^1`）。
pub fn requirement_for(version: &str) -> String {
    match semver::Version::parse(version) {
        Ok(v) if v.major == 0 => format!("^0.{}", v.minor),
        Ok(v) => format!("^{}", v.major),
        Err(_) => format!("={version}"),
    }
}

/// `horizon-mixin.toml` の `pluto_lib` の条件と、`horizon_revision`。
pub fn manifest_facts(text: &str) -> (Option<String>, Option<String>) {
    let t: toml::Table = text.parse().unwrap_or_default();
    let req = t.get("dependencies").and_then(|d| d.get("pluto_lib")).and_then(|v| {
        v.as_str()
            .map(str::to_string)
            .or_else(|| v.get("version")?.as_str().map(str::to_string))
    });
    let rev = t
        .get("compatibility")
        .and_then(|c| c.get("horizon_revision"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    (req, rev)
}

/// `[dependencies]` の `pluto_lib` を書く（あれば置き換える）。
pub fn set_dependency(text: &str, requirement: &str) -> String {
    let kept: Vec<&str> = {
        let mut in_deps = false;
        text.lines()
            .filter(|l| {
                let t = l.trim_start();
                if t.starts_with('[') {
                    in_deps = t.trim_end() == "[dependencies]";
                }
                !(in_deps && t.split(['=', ' ']).next() == Some("pluto_lib"))
            })
            .collect()
    };
    let mut joined = kept.join("\n");
    joined.push('\n');
    crate::newmod::add_dependency(&joined, "pluto_lib", &format!("\"{requirement}\""))
}

/// 取って入れる流れ（1 つずつ。答えは `$fetch` で届く）。
#[derive(Clone, Debug, Default)]
pub struct Setup {
    /// プロジェクトのフォルダ（`""` は開いているフォルダ、ほかは `/` で終わる絶対パス）。
    pub base: String,
    /// 使う人が書いた条件（新しく使うときは無い）。
    pub requirement: Option<String>,
    pub horizon: Option<String>,
    /// ランチャーでゲームに入れる（使うと決めたときだけ）。
    pub install: bool,
    pub candidates: Vec<Candidate>,
    pub next: usize,
    /// 条件に合うが Horizon が違うもの（ほかに無ければ使う）。
    pub fallback: Option<(Candidate, Bundle)>,
}

pub const FETCH_RELEASES: &str = "pluto-releases";
pub const FETCH_BUNDLE: &str = "pluto-bundle";
pub const INSTALL_TASK: &str = "pluto-install";

impl Setup {
    /// `.hnmod` を一時的に置く場所。
    pub fn download_path(&self) -> String {
        format!("{}{CACHE}/download.hnmod", self.base)
    }

    pub fn start(&self) {
        host::fetch(
            FETCH_RELEASES,
            &format!("https://api.github.com/repos/{REPO}/releases?per_page=100"),
            None,
        );
    }

    /// 次の候補を取る。もう無ければ false。
    pub fn fetch_next(&mut self) -> bool {
        let Some(c) = self.candidates.get(self.next) else {
            return false;
        };
        self.next += 1;
        host::fetch(FETCH_BUNDLE, &c.url, Some(&self.download_path()));
        true
    }

    /// 取った `.hnmod`（`sha256` はホストが数えたもの）を見る。使うなら `Some`。
    pub fn consider(&mut self, bytes: &[u8], sha256: &str) -> Result<Option<(Candidate, Bundle)>, String> {
        let c = self.candidates[self.next - 1].clone();
        if let Some(want) = &c.sha256
            && !sha256.eq_ignore_ascii_case(want)
        {
            return Err(format!("{} ({}) does not match GitHub's SHA-256", ASSET, c.tag));
        }
        let b = unpack(bytes)?;
        if !satisfies(&b.version, self.requirement.as_deref()) {
            return Ok(None);
        }
        if self.horizon.as_deref().is_none_or(|h| h == b.horizon) {
            return Ok(Some((c, b)));
        }
        if self.fallback.is_none() {
            self.fallback = Some((c, b));
        }
        Ok(None)
    }

    /// 選んだものを展開し、依存を書き、（使うと決めたときは）ゲームに入れる。
    pub fn finish(&self, c: &Candidate, b: &Bundle) -> Result<String, String> {
        let dir = format!("{}{CACHE}", self.base);
        for (rel, text) in &b.sources {
            host::write_file(&format!("{dir}/api/src/{rel}"), text)?;
        }
        // ▶ のビルド用に、`.hnmod` を展開した Mod（`native-build` はフォルダの中の Mod をまとめてビルドする）。
        let dev = format!("{}{DEV}/{}/pluto_lib", self.base, c.tag);
        for (rel, text) in &b.all {
            host::write_file(&format!("{dev}/{rel}"), text)?;
        }
        let info = serde_json::json!({ "tag": c.tag, "version": b.version, "horizon": b.horizon });
        host::write_file(
            &format!("{dir}/release.json"),
            &serde_json::to_string_pretty(&info).unwrap_or_default(),
        )?;
        let manifest = format!("{}horizon-mixin.toml", self.base);
        if let Ok(text) = host::read_file(&manifest) {
            let next = match &self.requirement {
                Some(_) => {
                    crate::newmod::add_dependency(&text, "pluto_lib", &format!("\"{}\"", requirement_for(&b.version)))
                }
                None => set_dependency(&text, &requirement_for(&b.version)),
            };
            if next != text {
                host::write_file(&manifest, &next)?;
            }
        }
        if self.install {
            let cwd = (!self.base.is_empty()).then(|| self.base.trim_end_matches('/').to_string());
            host::spawn_task(
                INSTALL_TASK,
                &format!("Install PlutoLib {}", b.version),
                "horizon-launcher",
                &[
                    "mods".into(),
                    "add-github".into(),
                    format!("https://github.com/{REPO}/releases/tag/{}", c.tag),
                    "--mod".into(),
                    "pluto_lib".into(),
                    "--trust-native-code".into(),
                ],
                cwd.as_deref(),
            )?;
        }
        Ok(format!("PlutoLib {} ({})", b.version, c.tag))
    }
}

/// ▶ でビルドするフォルダ: 依存が無ければ `.`、PlutoLib を使うなら、展開した PlutoLib と並べるフォルダ。
pub fn dev_folder(uses_pluto: bool) -> Result<String, String> {
    if !uses_pluto {
        return Ok(".".into());
    }
    let missing = || "PlutoLib isn't downloaded yet. Wait for it, or run \"Mod: Add PlutoLib Dependency\".".to_string();
    let info: serde_json::Value = host::read_file(&format!("{CACHE}/release.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(missing)?;
    let tag = info["tag"]
        .as_str()
        .filter(|t| !t.is_empty() && !t.contains(['/', '\\']) && !t.contains(".."))
        .ok_or_else(missing)?;
    let dir = format!("{DEV}/{tag}");
    host::read_file(&format!("{dir}/pluto_lib/horizon-native.json")).map_err(|_| missing())?;
    Ok(dir)
}

/// Mod の中で `.hnmod` に入るもの（Horizon の決まりと同じ: Rust・TOML・`data/`・README など）。
pub fn bundled(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    rel.ends_with(".rs")
        || rel.ends_with(".toml")
        || rel.split('/').take(2).any(|p| p == "data")
        || ["README", "LICENSE", "LICENCE", "COPYING", "NOTICE"]
            .iter()
            .any(|p| name.starts_with(p))
}

/// 開いている Mod を `dir/<id>/` に写す（変わったファイルだけ書く。Cargo はファイルの時刻を見る）。写した数。
pub fn stage(dir: &str, id: &str) -> Result<usize, String> {
    let mut files = Vec::new();
    walk("", &mut files);
    if files.len() > 4000 {
        return Err("The mod has too many files to stage.".into());
    }
    let mut written = 0;
    for rel in files {
        let Ok(text) = host::read_file(&rel) else { continue };
        let to = format!("{dir}/{id}/{rel}");
        if host::read_file(&to).ok().as_deref() != Some(text.as_str()) {
            host::write_file(&to, &text)?;
            written += 1;
        }
    }
    Ok(written)
}

fn walk(rel: &str, out: &mut Vec<String>) {
    let Ok(entries) = host::list_dir(if rel.is_empty() { "." } else { rel }) else {
        return;
    };
    for e in entries {
        if e.name.starts_with('.') || e.name == "target" {
            continue;
        }
        let r = if rel.is_empty() {
            e.name.clone()
        } else {
            format!("{rel}/{}", e.name)
        };
        if e.is_dir {
            if out.len() < 5000 {
                walk(&r, out);
            }
        } else if bundled(&r) {
            out.push(r);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// ソースを読む
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// `Event<引数, 戻り値>`。
    Event {
        arg: String,
        ret: String,
    },
    /// `struct`・`enum`・`trait`・`type`。
    Type(&'static str),
    Function,
    Const,
    Method,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    /// `impl Owner { … }` の中のもの。
    pub owner: Option<String>,
    pub kind: Kind,
    /// 定義のあるモジュール（`pure::networking_api_v1`）。
    pub module: String,
    pub doc: String,
    /// 本体を除いた宣言。
    pub signature: String,
}

impl Item {
    pub fn path(&self) -> String {
        match &self.owner {
            Some(o) => format!("{o}::{}", self.name),
            None => self.name.clone(),
        }
    }

    pub fn summary(&self) -> String {
        self.doc.lines().next().unwrap_or_default().to_string()
    }

    pub fn is_event(&self) -> bool {
        matches!(self.kind, Kind::Event { .. })
    }

    fn completion_kind(&self) -> CompletionKind {
        match self.kind {
            Kind::Event { .. } => CompletionKind::Event,
            Kind::Type("enum") => CompletionKind::Enum,
            Kind::Type(_) => CompletionKind::Type,
            Kind::Function => CompletionKind::Function,
            Kind::Const => CompletionKind::Constant,
            Kind::Method => CompletionKind::Method,
        }
    }

    /// イベントに登録する形（`register(|引数| { … })`）。
    pub fn register_call(&self, indent: &str) -> Option<String> {
        let Kind::Event { arg, ret } = &self.kind else {
            return None;
        };
        let param = param_name(arg);
        let body = match ret.as_str() {
            "()" => String::new(),
            "bool" => "true".into(),
            "ActionResult" => "pluto_lib::ActionResult::Pass".into(),
            r if r.starts_with("Option<") => "None".into(),
            _ => "todo!()".into(),
        };
        Some(format!(
            "{}.register(|{param}| {{\n{indent}    {body}\n{indent}}});",
            self.name
        ))
    }

    /// カーソルに入れる文（`pluto_lib::Owner::EVENT.register(…)`、`use` が要らない形）。
    pub fn snippet(&self, indent: &str) -> String {
        let call = self.register_call(indent).unwrap_or_else(|| self.name.clone());
        match &self.owner {
            Some(o) => format!("pluto_lib::{o}::{call}"),
            None => format!("pluto_lib::{call}"),
        }
    }

    pub fn markdown(&self) -> String {
        let mut md = format!("```rust\n{}\n```\n\n", self.signature);
        if !self.doc.is_empty() {
            md.push_str(&self.doc);
            md.push_str("\n\n");
        }
        md.push_str(&format!("PlutoLib · `{}`", self.module));
        md
    }
}

/// 引数の型から、閉包の引数の名前（`PlayerConnection` → `player_connection`）。
fn param_name(arg: &str) -> String {
    let t = arg.trim().trim_start_matches('&').trim();
    if t == "()" {
        return "_".into();
    }
    if t.starts_with('(') {
        return "args".into();
    }
    let base = t.split('<').next().unwrap_or(t);
    let base = base.rsplit("::").next().unwrap_or(base);
    let mut out = String::new();
    for (i, c) in base.chars().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else if c.is_alphanumeric() || c == '_' {
            out.push(c);
        }
    }
    if out.ends_with("_context") || out == "context" {
        return "ctx".into();
    }
    const KEYWORDS: &[&str] = &[
        "break", "move", "type", "ref", "box", "match", "use", "loop", "impl", "fn", "mod", "self",
    ];
    if out.is_empty() || KEYWORDS.contains(&out.as_str()) {
        "e".into()
    } else {
        out
    }
}

/// 行ごとの、行の頭の `{` の深さ（コメント・文字列・文字の中の括弧は数えない）。
fn depths(text: &str) -> Vec<i32> {
    #[derive(PartialEq)]
    enum S {
        Code,
        Str,
        Raw(usize),
        Block(u32),
    }
    let mut s = S::Code;
    let mut depth = 0i32;
    let mut out = Vec::new();
    for line in text.lines() {
        out.push(depth);
        let c: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < c.len() {
            match s {
                S::Code => match c[i] {
                    '/' if c.get(i + 1) == Some(&'/') => break,
                    '/' if c.get(i + 1) == Some(&'*') => {
                        s = S::Block(1);
                        i += 1;
                    }
                    '"' => s = S::Str,
                    'r' if (i == 0 || !(c[i - 1].is_alphanumeric() || c[i - 1] == '_'))
                        && matches!(c.get(i + 1), Some('"') | Some('#')) =>
                    {
                        let hashes = c[i + 1..].iter().take_while(|&&x| x == '#').count();
                        if c.get(i + 1 + hashes) == Some(&'"') {
                            s = S::Raw(hashes);
                            i += 1 + hashes;
                        }
                    }
                    '\'' => {
                        // 文字（'x'・'\n'・'\u{..}'）なら飛ばす。ライフタイムはそのまま。
                        if c.get(i + 1) == Some(&'\\') {
                            if let Some(end) = c[i + 2..].iter().position(|&x| x == '\'') {
                                i += 2 + end;
                            }
                        } else if c.get(i + 2) == Some(&'\'') {
                            i += 2;
                        }
                    }
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                },
                S::Str => match c[i] {
                    '\\' => i += 1,
                    '"' => s = S::Code,
                    _ => {}
                },
                S::Raw(n) => {
                    if c[i] == '"' && c[i + 1..].iter().take(n).filter(|&&x| x == '#').count() == n {
                        s = S::Code;
                        i += n;
                    }
                }
                S::Block(n) => {
                    if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                        s = if n == 1 { S::Code } else { S::Block(n - 1) };
                        i += 1;
                    } else if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                        s = S::Block(n + 1);
                        i += 1;
                    }
                }
            }
            i += 1;
        }
    }
    out
}

fn ident(s: &str) -> Option<String> {
    let id: String = s.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    (!id.is_empty()).then_some(id)
}

/// `Event<A, R>` の A と R（入れ子の `<>` と `()` を考える）。
fn event_types(ty: &str) -> Option<(String, String)> {
    let start = ty.find("Event<")? + "Event<".len();
    let mut depth = 0;
    let mut split = None;
    for (i, ch) in ty[start..].char_indices() {
        match ch {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' if depth > 0 => depth -= 1,
            ',' if depth == 0 && split.is_none() => split = Some(start + i),
            '>' if depth == 0 => {
                let s = split?;
                return Some((ty[start..s].trim().to_string(), ty[s + 1..start + i].trim().to_string()));
            }
            _ => {}
        }
    }
    None
}

/// 1 つのファイルの中身。
#[derive(Debug, Default)]
struct Parsed {
    items: Vec<Item>,
    /// `pub use` で出している名前 → (元のモジュール, 元の名前)。`*` は名前 `*`。
    uses: Vec<(String, String, String)>,
}

/// `pub use` の文の行き先を、モジュールのパスに直す。
fn resolve_use(path: &str, current: &str) -> Option<String> {
    let mut segs: Vec<&str> = Vec::new();
    let mut parts = path.split("::").filter(|s| !s.is_empty()).peekable();
    match parts.peek().copied() {
        Some("crate") => {
            parts.next();
        }
        Some("self") => {
            parts.next();
            segs.extend(current.split("::").filter(|s| !s.is_empty()));
        }
        Some("super") => {
            segs.extend(current.split("::").filter(|s| !s.is_empty()));
            while parts.peek() == Some(&"super") {
                parts.next();
                segs.pop();
            }
        }
        // 外の crate（`pluto_movement_api` など）は読まない。
        Some(first) if first.contains(|c: char| c.is_uppercase()) => return None,
        Some(_) => {
            segs.extend(current.split("::").filter(|s| !s.is_empty()));
        }
        None => return None,
    }
    segs.extend(parts);
    Some(segs.join("::"))
}

fn parse_uses(text: &str, module: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let code: String = text
        .lines()
        .map(|l| l.split("//").next().unwrap_or_default())
        .collect::<Vec<_>>()
        .join(" ");
    for stmt in code.split(';') {
        let Some(rest) = stmt.trim().strip_prefix("pub use ") else {
            continue;
        };
        let rest = rest.trim();
        if let Some((path, list)) = rest.split_once("::{") {
            let Some(target) = resolve_use(path.trim(), module) else {
                continue;
            };
            for name in list.trim_end_matches('}').split(',') {
                let name = name.trim();
                if name.is_empty() || name == "self" || name.contains('{') {
                    continue;
                }
                let (orig, alias) = match name.split_once(" as ") {
                    Some((o, a)) => (o.trim(), a.trim()),
                    None => (name, name),
                };
                // `event::{A, B}` の中の `sub::C` も。
                let (sub, orig) = match orig.rsplit_once("::") {
                    Some((s, o)) => (format!("{target}::{s}"), o),
                    None => (target.clone(), orig),
                };
                out.push((alias.to_string(), sub, orig.to_string()));
            }
        } else {
            let (path, alias) = match rest.split_once(" as ") {
                Some((p, a)) => (p.trim(), Some(a.trim())),
                None => (rest, None),
            };
            let Some((m, name)) = path.rsplit_once("::") else {
                continue;
            };
            let Some(target) = resolve_use(m, module) else { continue };
            out.push((alias.unwrap_or(name).to_string(), target, name.to_string()));
        }
    }
    out
}

fn parse_file(text: &str, module: &str) -> Parsed {
    let lines: Vec<&str> = text.lines().collect();
    let depth = depths(text);
    let mut p = Parsed {
        uses: parse_uses(text, module),
        ..Default::default()
    };
    let mut doc: Vec<String> = Vec::new();
    let mut owner: Option<String> = None;
    // `#[cfg(test)]` の次のもの（テストの mod）は飛ばす。
    let mut skip_until_depth: Option<i32> = None;
    let mut test_attr = false;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let d = depth[i];
        let t = line.trim();
        i += 1;
        if let Some(sd) = skip_until_depth {
            // 閉じる `}` の行も、行の頭では 1 つ深い。
            if d > sd {
                continue;
            }
            skip_until_depth = None;
        }
        if let Some(rest) = t.strip_prefix("///") {
            doc.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
            continue;
        }
        if t.starts_with("#[") {
            if t.starts_with("#[cfg(test)]") {
                test_attr = true;
            }
            continue;
        }
        if t.is_empty() || t.starts_with("//") {
            if t.is_empty() {
                doc.clear();
            }
            continue;
        }
        let text_doc = doc.join("\n").trim().to_string();
        doc.clear();
        if test_attr {
            test_attr = false;
            if t.ends_with('{') {
                skip_until_depth = Some(d);
                continue;
            }
        }
        if d == 0 {
            owner = None;
            if t.starts_with("impl") && t.ends_with('{') && !t.contains(" for ") {
                // `impl<T> Name<T> {` → Name。
                let mut rest = t.trim_start_matches("impl").trim_start();
                if rest.starts_with('<') {
                    let mut n = 0;
                    let mut cut = 0;
                    for (j, ch) in rest.char_indices() {
                        match ch {
                            '<' => n += 1,
                            '>' => {
                                n -= 1;
                                if n == 0 {
                                    cut = j + 1;
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    rest = rest[cut..].trim_start();
                }
                owner = ident(rest);
                continue;
            }
            let Some(decl) = t.strip_prefix("pub ") else { continue };
            for (kw, kind) in [
                ("struct ", Kind::Type("struct")),
                ("enum ", Kind::Type("enum")),
                ("trait ", Kind::Type("trait")),
                ("type ", Kind::Type("type")),
            ] {
                if let Some(name) = decl.strip_prefix(kw).and_then(ident) {
                    let sig = t.trim_end_matches('{').trim_end().trim_end_matches(';').to_string();
                    p.items.push(Item {
                        name,
                        owner: None,
                        kind,
                        module: module.into(),
                        doc: text_doc.clone(),
                        signature: sig,
                    });
                }
            }
            if let Some(name) = fn_name(decl) {
                p.items.push(Item {
                    name,
                    owner: None,
                    kind: Kind::Function,
                    module: module.into(),
                    doc: text_doc,
                    signature: fn_signature(&lines, i - 1),
                });
            } else if let Some((name, ty)) = const_decl(decl) {
                p.items.push(Item {
                    name,
                    owner: None,
                    kind: Kind::Const,
                    module: module.into(),
                    doc: text_doc,
                    signature: format!("pub const {}: {ty}", decl_name(decl)),
                });
            }
        } else if d == 1
            && let Some(o) = &owner
            && let Some(decl) = t.strip_prefix("pub ")
        {
            if let Some((name, ty)) = const_decl(decl) {
                let kind = match event_types(&ty) {
                    Some((arg, ret)) => Kind::Event { arg, ret },
                    None => Kind::Const,
                };
                p.items.push(Item {
                    signature: format!("{o}::{name}: {ty}"),
                    name,
                    owner: Some(o.clone()),
                    kind,
                    module: module.into(),
                    doc: text_doc,
                });
            } else if let Some(name) = fn_name(decl) {
                p.items.push(Item {
                    name,
                    owner: Some(o.clone()),
                    kind: Kind::Method,
                    module: module.into(),
                    doc: text_doc,
                    signature: fn_signature(&lines, i - 1),
                });
            }
        }
    }
    p
}

fn fn_name(decl: &str) -> Option<String> {
    let rest = decl
        .trim_start_matches("const ")
        .trim_start_matches("unsafe ")
        .trim_start_matches("extern \"C\" ");
    rest.strip_prefix("fn ").and_then(ident)
}

fn decl_name(decl: &str) -> String {
    decl.trim_start_matches("const ")
        .trim_start_matches("static ")
        .split(':')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// `const NAME: Type = …;`・`static NAME: Type = …;` の名前と型。
fn const_decl(decl: &str) -> Option<(String, String)> {
    let rest = decl.strip_prefix("const ").or_else(|| decl.strip_prefix("static "))?;
    if rest.starts_with("fn ") {
        return None;
    }
    let (name, ty) = rest.split_once(':')?;
    let name = ident(name.trim())?;
    if !name.chars().next()?.is_uppercase() {
        return None;
    }
    let ty = ty.split(" = ").next().unwrap_or(ty).trim().trim_end_matches(';').trim();
    Some((name, ty.to_string()))
}

/// 複数行の `fn` の宣言を 1 行に（本体の `{` まで）。
fn fn_signature(lines: &[&str], start: usize) -> String {
    let mut sig = String::new();
    for l in lines.iter().skip(start).take(12) {
        let t = l.trim();
        if let Some(pos) = body_start(t) {
            sig.push_str(t[..pos].trim_end());
            break;
        }
        if t.ends_with(';') {
            sig.push_str(t.trim_end_matches(';'));
            break;
        }
        sig.push_str(t);
        if !t.ends_with('(') {
            sig.push(' ');
        }
    }
    sig.replace(", )", ")").replace(",)", ")").trim().to_string()
}

/// 行の中の、本体の `{` の位置（`<`・`(` の中は数えない）。
fn body_start(t: &str) -> Option<usize> {
    let mut depth = 0;
    for (i, ch) in t.char_indices() {
        match ch {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => depth -= 1,
            '{' if depth <= 0 => return Some(i),
            _ => {}
        }
    }
    None
}

/// PlutoLib の API（`pluto_lib::` で見えるもの）。
#[derive(Clone, Debug, Default)]
pub struct Api {
    /// `pluto_lib::名前` → もの。
    pub top: BTreeMap<String, Item>,
    /// `Owner` → その中のもの（イベント・定数・関数）。
    pub members: BTreeMap<String, Vec<Item>>,
    pub version: String,
    pub tag: String,
}

impl Api {
    /// ファイル（`api/src/` からの相対パスと中身）から作る。
    pub fn build(files: &[(String, String)]) -> Api {
        let mut parsed: HashMap<String, Parsed> = HashMap::new();
        for (rel, text) in files {
            let m = module_of(rel);
            let p = parse_file(text, &m);
            let e = parsed.entry(m).or_default();
            e.items.extend(p.items);
            e.uses.extend(p.uses);
        }
        let mut api = Api::default();
        // `lib.rs` の `pub use crate::exports::*` は、exports の `pub use` を見る。
        let mut roots: Vec<(String, String, String)> = Vec::new();
        for m in ["", "exports"] {
            if let Some(p) = parsed.get(m) {
                roots.extend(p.uses.iter().filter(|(a, _, _)| a != "*").cloned());
            }
        }
        for (alias, module, name) in roots {
            if let Some(item) = find(&parsed, &module, &name, 0) {
                if let Some(owner_module) = Some(item.module.clone())
                    && matches!(item.kind, Kind::Type(_))
                {
                    let members: Vec<Item> = parsed
                        .get(&owner_module)
                        .map(|p| {
                            p.items
                                .iter()
                                .filter(|i| i.owner.as_deref() == Some(item.name.as_str()))
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default();
                    if !members.is_empty() {
                        api.members.insert(alias.clone(), members);
                    }
                }
                let mut item = item;
                item.name = alias.clone();
                api.top.insert(alias, item);
            }
        }
        api
    }

    pub fn events(&self) -> impl Iterator<Item = &Item> {
        self.members.values().flatten().filter(|i| i.is_event())
    }

    pub fn find_path(&self, path: &str) -> Option<&Item> {
        match path.rsplit_once("::") {
            Some((o, n)) => self.members.get(o)?.iter().find(|i| i.name == n),
            None => self.top.get(path),
        }
    }

    /// プロジェクトの `target/pluto-lib/` から読む。無ければ None。
    pub fn load(base: &str) -> Option<Api> {
        let dir = format!("{base}{CACHE}");
        let info: serde_json::Value =
            serde_json::from_str(&host::read_file(&format!("{dir}/release.json")).ok()?).ok()?;
        let mut files = Vec::new();
        collect(&format!("{dir}/api/src"), "", &mut files);
        if files.is_empty() {
            return None;
        }
        let mut api = Api::build(&files);
        api.version = info["version"].as_str().unwrap_or_default().into();
        api.tag = info["tag"].as_str().unwrap_or_default().into();
        Some(api)
    }
}

fn collect(dir: &str, rel: &str, out: &mut Vec<(String, String)>) {
    let Ok(entries) = host::list_dir(dir) else { return };
    for e in entries {
        let path = format!("{dir}/{}", e.name);
        let r = if rel.is_empty() {
            e.name.clone()
        } else {
            format!("{rel}/{}", e.name)
        };
        if e.is_dir {
            if out.len() < 2000 {
                collect(&path, &r, out);
            }
        } else if e.name.ends_with(".rs")
            && let Ok(text) = host::read_file(&path)
        {
            out.push((r, text));
        }
    }
}

/// `pure/base/mod.rs` → `pure::base`、`lib.rs` → ``、`pure/x.rs` → `pure::x`。
fn module_of(rel: &str) -> String {
    let rel = rel.trim_end_matches(".rs");
    let rel = rel.strip_suffix("/mod").unwrap_or(rel);
    if rel == "lib" {
        String::new()
    } else {
        rel.replace('/', "::")
    }
}

/// モジュールの中の名前を、`pub use` をたどって探す。
fn find(parsed: &HashMap<String, Parsed>, module: &str, name: &str, hops: u32) -> Option<Item> {
    let p = parsed.get(module)?;
    if let Some(i) = p.items.iter().find(|i| i.owner.is_none() && i.name == name) {
        return Some(i.clone());
    }
    if hops > 6 {
        return None;
    }
    p.uses
        .iter()
        .filter(|(alias, _, _)| alias == name)
        .find_map(|(_, m, n)| find(parsed, m, n, hops + 1))
}

// ---------------------------------------------------------------------------------------------------------------
// 補完とホバー
// ---------------------------------------------------------------------------------------------------------------

/// カーソルの前の `a::b::c` の形の語（最後は書きかけ）。
fn path_before(before: &str) -> Vec<String> {
    let chars: Vec<char> = before.chars().collect();
    let mut start = chars.len();
    while start > 0 {
        let c = chars[start - 1];
        if c.is_alphanumeric() || c == '_' || c == ':' {
            start -= 1;
        } else {
            break;
        }
    }
    let s: String = chars[start..].iter().collect();
    s.split("::").map(str::to_string).collect()
}

/// `insert` はカーソルの前の語（`a::b::書きかけ`）を全部置き換えるので、前の部分 `prefix` も付ける。
fn item_completion(i: &Item, prefix: &str, insert: Option<String>) -> CompletionItem {
    let mut c = completion(i.name.clone(), i.completion_kind());
    c.detail = Some(match &i.kind {
        Kind::Event { arg, ret } => format!("Event<{arg}, {ret}>"),
        _ => i.signature.clone(),
    });
    c.documentation = Some(i.markdown());
    c.insert_text = Some(format!("{prefix}{}", insert.unwrap_or_else(|| i.name.clone())));
    c
}

pub fn complete(q: &TextQuery, api: &Api) -> Vec<CompletionItem> {
    let before = q.before_cursor();
    let indent: String = before.chars().take_while(|c| c.is_whitespace()).collect();
    // `use pluto_lib::{A, B` の中。
    if let Some(pos) = before.find("pluto_lib::{")
        && !before[pos..].contains('}')
    {
        return api.top.values().map(|i| item_completion(i, "", None)).collect();
    }
    let path = path_before(before);
    let prefix = path[..path.len() - 1]
        .iter()
        .map(|s| format!("{s}::"))
        .collect::<String>();
    match path.as_slice() {
        [lib, _] if lib == "pluto_lib" => api.top.values().map(|i| item_completion(i, &prefix, None)).collect(),
        [.., owner, _] if api.members.contains_key(owner) => {
            // `pluto_lib::` が付いていなくても、その名前を `use` していれば。
            if path.len() == 2 && !uses_name(&q.text, owner) {
                return Vec::new();
            }
            api.members[owner]
                .iter()
                .map(|i| item_completion(i, &prefix, i.register_call(&indent)))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// `use pluto_lib::…Name…;` がある。
fn uses_name(text: &str, name: &str) -> bool {
    text.split(';').any(|stmt| {
        let s = stmt.trim();
        s.contains("use pluto_lib::") && s.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == name)
    })
}

pub fn hover(q: &TextQuery, api: &Api) -> Option<String> {
    let chars: Vec<char> = q.line_text().chars().collect();
    let col = (q.column as usize).min(chars.len());
    let is = |c: &char| c.is_alphanumeric() || *c == '_' || *c == ':';
    let start = chars[..col].iter().rposition(|c| !is(c)).map_or(0, |i| i + 1);
    let end = chars[col..]
        .iter()
        .position(|c| !is(c))
        .map_or(chars.len(), |i| col + i);
    let full: String = chars[start..end].iter().collect();
    // カーソルのある語まで。
    let upto: String = chars[start..col].iter().collect();
    let tail_len = chars[col..end].iter().take_while(|c| **c != ':').count();
    let mut path: Vec<&str> = full[..upto.len() + tail_len].split("::").collect();
    if path.first() == Some(&"pluto_lib") {
        path.remove(0);
    } else if (path.len() == 1 && !uses_name(&q.text, path[0])) || (path.len() > 1 && !api.top.contains_key(path[0])) {
        // `pluto_lib::` が無いときは、`use` した名前だけ。
        return None;
    }
    let item = match path.as_slice() {
        [name] => api.top.get(*name),
        [.., owner, name] => api.members.get(*owner)?.iter().find(|i| i.name == *name),
        [] => None,
    }?;
    Some(item.markdown())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(text: &str) -> TextQuery {
        let line = text.lines().count().saturating_sub(1) as u32;
        let column = text.lines().last().unwrap_or_default().chars().count() as u32;
        TextQuery {
            line,
            column,
            text: text.into(),
            trigger: None,
        }
    }

    const NET: &str = r#"
use crate::pure::base::Event;

/// What a connection callback receives.
#[derive(Clone, Debug)]
pub struct PlayerConnection {
    pub name: String,
}

/// Fabric: `ServerPlayConnectionEvents`.
pub struct ServerPlayConnectionEvents;

static JOIN: Event<PlayerConnection, ()> = Event::void();

impl ServerPlayConnectionEvents {
    /// Fabric: `ServerPlayConnectionEvents.JOIN`: a player has joined the server.
    pub const JOIN: &'static Event<PlayerConnection, ()> = &JOIN;
    /// Whether to allow it ('{' is not a brace).
    pub const ALLOW: &'static Event<(u32, Option<String>), bool> = &ALLOW;
}

pub(crate) fn player_joined() {
    let s = "}";
}

/// Sends a payload.
pub fn send(
    player: &PlayerConnection,
    bytes: &[u8],
) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    pub fn not_api() {}
}
"#;

    fn files() -> Vec<(String, String)> {
        vec![
            (
                "lib.rs".into(),
                "mod exports;\npub mod pure;\npub use crate::exports::*;\npub use pluto_movement_api as movement;\n".into(),
            ),
            (
                "exports.rs".into(),
                "pub use crate::pure::base::{Event, ActionResult};\npub use crate::pure::networking_api_v1::{\n    self, PlayerConnection, ServerPlayConnectionEvents, send,\n};\n"
                    .into(),
            ),
            (
                "pure/base/mod.rs".into(),
                "pub mod event;\npub use event::Event;\npub use action_result::ActionResult;\n".into(),
            ),
            (
                "pure/base/event.rs".into(),
                "/// An event.\npub struct Event<A: 'static, R: 'static> {\n    x: (A, R),\n}\nimpl<A: 'static, R: 'static> Event<A, R> {\n    /// Adds a callback.\n    pub fn register(&self, callback: impl Fn(&A) -> R) {}\n}\n".into(),
            ),
            ("pure/base/action_result.rs".into(), "/// The outcome.\npub enum ActionResult { Pass }\n".into()),
            ("pure/networking_api_v1.rs".into(), NET.into()),
        ]
    }

    #[test]
    fn reads_events_and_exports() {
        let api = Api::build(&files());
        assert!(api.top.contains_key("ServerPlayConnectionEvents"));
        assert!(api.top.contains_key("Event"));
        assert_eq!(api.top["ActionResult"].kind, Kind::Type("enum"));
        assert!(!api.top.contains_key("player_joined"));
        assert!(!api.top.contains_key("not_api"));
        assert_eq!(
            api.top["send"].signature,
            "pub fn send(player: &PlayerConnection, bytes: &[u8]) -> Result<(), String>"
        );
        let events: Vec<String> = api.events().map(Item::path).collect();
        assert_eq!(
            events,
            ["ServerPlayConnectionEvents::JOIN", "ServerPlayConnectionEvents::ALLOW"]
        );
        let join = api.find_path("ServerPlayConnectionEvents::JOIN").unwrap();
        assert_eq!(
            join.kind,
            Kind::Event {
                arg: "PlayerConnection".into(),
                ret: "()".into()
            }
        );
        assert!(join.doc.contains("has joined"));
        assert_eq!(
            join.snippet("    "),
            "pluto_lib::ServerPlayConnectionEvents::JOIN.register(|player_connection| {\n        \n    });"
        );
        let allow = api.find_path("ServerPlayConnectionEvents::ALLOW").unwrap();
        assert_eq!(
            allow.register_call("").unwrap(),
            "ALLOW.register(|args| {\n    true\n});"
        );
        assert!(api.members["Event"].iter().any(|i| i.name == "register"));
    }

    #[test]
    fn completes_and_hovers() {
        let api = Api::build(&files());
        let items = complete(&q("fn x() {\n    pluto_lib::Ser"), &api);
        assert!(items.iter().any(|c| c.label == "ServerPlayConnectionEvents"));
        let items = complete(&q("    pluto_lib::ServerPlayConnectionEvents::J"), &api);
        let join = items.iter().find(|c| c.label == "JOIN").unwrap();
        assert!(
            join.insert_text
                .as_deref()
                .unwrap()
                .starts_with("pluto_lib::ServerPlayConnectionEvents::JOIN.register(|player_connection| {")
        );
        // `use` していないと、名前だけでは出さない。
        assert!(complete(&q("    ServerPlayConnectionEvents::J"), &api).is_empty());
        let text = "use pluto_lib::{ServerPlayConnectionEvents, send};\n    ServerPlayConnectionEvents::J";
        assert!(!complete(&q(text), &api).is_empty());
        assert!(
            complete(&q("use pluto_lib::{Ser"), &api)
                .iter()
                .any(|c| c.label == "send")
        );
        let mut h = q("    pluto_lib::ServerPlayConnectionEvents::JOIN.register(|p| {});");
        h.column = 45;
        assert!(hover(&h, &api).unwrap().contains("has joined"));
        h.column = 20;
        assert!(
            hover(&h, &api)
                .unwrap()
                .contains("pub struct ServerPlayConnectionEvents")
        );
    }

    #[test]
    fn picks_releases_and_versions() {
        let json = r#"[
          {"tag_name": "tconstruct-v1.0.0", "draft": false, "published_at": "2026-12-01T00:00:00Z",
           "assets": [{"name": "pluto-lib.hnmod", "browser_download_url": "https://github.com/x/y/releases/download/t/pluto-lib.hnmod"}]},
          {"tag_name": "pluto-lib-v0.1.0", "draft": false, "published_at": "2026-11-01T00:00:00Z",
           "assets": [{"name": "pluto-lib.hnmod", "digest": "sha256:ABC", "browser_download_url": "https://github.com/x/y/releases/download/pluto-lib-v0.1.0/pluto-lib.hnmod"}]},
          {"tag_name": "pluto-lib-v1.0.0-beta", "draft": false, "published_at": "2026-11-20T00:00:00Z",
           "assets": [{"name": "pluto-lib.hnmod", "browser_download_url": "https://github.com/x/y/releases/download/pluto-lib-v1.0.0-beta/pluto-lib.hnmod"}]},
          {"tag_name": "pluto-lib-v2.0.0", "draft": true, "published_at": "2026-11-30T00:00:00Z", "assets": []}
        ]"#;
        let c = candidates(json);
        assert_eq!(
            c.iter().map(|c| c.tag.as_str()).collect::<Vec<_>>(),
            ["pluto-lib-v1.0.0-beta", "pluto-lib-v0.1.0"]
        );
        assert_eq!(c[1].sha256.as_deref(), Some("abc"));
        assert!(satisfies("0.1.3", Some("^0.1")));
        assert!(!satisfies("0.2.0", Some("^0.1")));
        assert!(satisfies("1.0.0", None));
        assert_eq!(requirement_for("0.1.3"), "^0.1");
        assert_eq!(requirement_for("1.4.0"), "^1");
        let toml = "[mod]\nid = \"m\"\n\n[compatibility]\nhorizon_revision = \"abc\"\n\n[dependencies]\npluto_lib = \"^0.1\"\nother = \"1\"\n";
        assert_eq!(manifest_facts(toml), (Some("^0.1".into()), Some("abc".into())));
        assert_eq!(
            set_dependency(toml, "^1"),
            "[mod]\nid = \"m\"\n\n[compatibility]\nhorizon_revision = \"abc\"\n\n[dependencies]\nother = \"1\"\npluto_lib = \"^1\"\n"
        );
    }

    #[test]
    fn unpacks_the_bundle() {
        use std::io::Write as _;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("horizon-native.json", o).unwrap();
            z.write_all(br#"{"schema":1,"id":"pluto_lib","version":"0.1.0","horizon":"441f"}"#)
                .unwrap();
            z.start_file("mixins/pluto_lib/api/src/lib.rs", o).unwrap();
            z.write_all(b"pub use crate::exports::*;").unwrap();
            z.start_file("mixins/pluto_lib/api/src/../../evil.rs", o).unwrap();
            z.write_all(b"x").unwrap();
            z.start_file("mixins/pluto_lib/pluto-creative.rs", o).unwrap();
            z.write_all(b"x").unwrap();
            z.finish().unwrap();
        }
        let b = unpack(buf.get_ref()).unwrap();
        assert_eq!((b.version.as_str(), b.horizon.as_str()), ("0.1.0", "441f"));
        assert_eq!(b.sources.len(), 1);
        assert_eq!(b.sources[0].0, "lib.rs");
        assert_eq!(
            b.all.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(),
            [
                "horizon-native.json",
                "mixins/pluto_lib/api/src/lib.rs",
                "mixins/pluto_lib/pluto-creative.rs"
            ]
        );
        assert!(bundled("api/src/lib.rs") && bundled("data/x/recipe/a.json") && bundled("README.md"));
        assert!(!bundled("Cargo.lock") && !bundled("notes.txt"));
    }

    #[test]
    fn braces_in_strings_and_chars_do_not_count() {
        let d = depths("fn a() {\n    let s = \"{\";\n    let c = '{';\n    let r = r#\"}\"#;\n}\nstruct B;");
        assert_eq!(d, [0, 1, 1, 1, 1, 0]);
    }
}

#[cfg(test)]
mod real {
    /// `PLUTO_HNMOD=<パス> cargo test real_bundle -- --nocapture` で本物を読む。
    #[test]
    fn real_bundle() {
        let Ok(path) = std::env::var("PLUTO_HNMOD") else { return };
        let b = super::unpack(&std::fs::read(path).unwrap()).unwrap();
        let api = super::Api::build(&b.sources);
        let events: Vec<String> = api.events().map(super::Item::path).collect();
        println!(
            "version {} · {} names · {} events",
            b.version,
            api.top.len(),
            events.len()
        );
        for e in events.iter().take(400) {
            println!(
                "  {e}  {}",
                api.find_path(e)
                    .unwrap()
                    .register_call("")
                    .unwrap()
                    .lines()
                    .next()
                    .unwrap()
            );
        }
        assert!(events.iter().any(|e| e == "ServerPlayConnectionEvents::JOIN"));
    }
}
