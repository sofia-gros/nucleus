//! 補完とホバー: マニフェスト（`sunrise-mod.toml`・`horizon-mod.toml`・`horizon-mixin.toml`）、データの JSON の ID、
//! Rust の hook の名前。API の一覧は手で持たず、ID はプロジェクトのファイル、hook は SDK から読む。

use std::collections::BTreeSet;

use nucleus_extension_api::{
    host,
    ui::{CompletionItem, CompletionKind, TextQuery, completion},
};

use crate::hooks::Hook;

/// マニフェストのキーの説明。
struct Key {
    table: &'static str,
    key: &'static str,
    doc: &'static str,
    /// 値の候補（TOML の書き方のまま）。
    values: &'static [&'static str],
}

const fn k(table: &'static str, key: &'static str, doc: &'static str) -> Key {
    Key {
        table,
        key,
        doc,
        values: &[],
    }
}

const fn kv(table: &'static str, key: &'static str, doc: &'static str, values: &'static [&'static str]) -> Key {
    Key {
        table,
        key,
        doc,
        values,
    }
}

const SIDES: &[&str] = &["\"client\"", "\"both\"", "\"server\""];

const SUNRISE: &[Key] = &[
    k(
        "",
        "id",
        "The mod ID: `[a-z0-9_]{1,64}`. It is the namespace of `assets/<id>/` and `data/<id>/`.",
    ),
    k("", "name", "The name players see."),
    k("", "version", "The version, in semver (`0.1.0`)."),
    k("", "description", "One or two sentences about the mod."),
    k("", "authors", "The people who made it: `[\"Name\"]`."),
    k(
        "",
        "license",
        "An SPDX license expression (`MIT`, `Apache-2.0 OR MIT`).",
    ),
    k(
        "",
        "license_url",
        "Where the license text is, when it is not an SPDX license.",
    ),
    k("", "credits", "Thanks to people and projects."),
    k("", "homepage", "The mod's web page."),
    k("", "issues", "Where to report problems."),
    kv(
        "",
        "side",
        "Where the mod runs: `client` (the default), `both` or `server`.",
        SIDES,
    ),
    k("", "namespaces", "More namespaces the mod's files use, besides its ID."),
    k("", "served_by", "A server mod that serves this mod's content."),
    kv("", "api", "The content API version. Only `\"0.2\"`.", &["\"0.2\""]),
    kv(
        "",
        "capabilities",
        "What the content mod may do. Only `[\"registries\"]`.",
        &["[\"registries\"]"],
    ),
    k("properties", "", "Key–value pairs the mod reads at run time."),
    k(
        "dependencies",
        "",
        "Other mods: `other = \"^1\"` or a table with `version`, `optional`, `side`, `order`, `reason`, `url`.",
    ),
    k("native", "game", "The game version the native mod is for."),
    k(
        "native",
        "sunrise",
        "The exact Sunrise build (40 hexadecimal characters). Move it with `cargo sunrise-mod pin`.",
    ),
    k("native", "mixins", "A pinned mixins revision."),
    kv(
        "native",
        "serves_content",
        "The native mod also serves content to clients.",
        &["true", "false"],
    ),
    k("runtime", "", "Settings for the mod's runtime."),
];

const HORIZON: &[Key] = &[
    k("", "id", "The mod ID: `[a-z0-9_]{1,64}` — settings key and log name."),
    k("", "name", "The name players see."),
    k("", "version", "The version, in semver."),
    k("", "description", "One or two sentences about the mod."),
    k("", "authors", "`[\"Name\"]`."),
    kv("", "api", "Content mods use `\"0.2\"`.", &["\"0.2\""]),
    kv("", "side", "`both`, `client` or `server`.", SIDES),
    kv(
        "",
        "capabilities",
        "A content mod needs `[\"registries\"]`.",
        &["[\"registries\"]"],
    ),
    k(
        "",
        "namespaces",
        "More namespaces the mod's files use (for Java mods that ship under other names).",
    ),
];

const MIXIN: &[Key] = &[
    k("mod", "id", "The trait mod's ID."),
    k("mod", "version", "Its version (semver); dependents check it."),
    k("mod", "priority", "Order among bundles."),
    k(
        "compatibility",
        "horizon_revision",
        "The Horizon commit the bundle is pinned to.",
    ),
    k(
        "api",
        "path",
        "The folder of the `[api]` package (exports `pub fn hooks()`).",
    ),
    kv(
        "dependencies",
        "pluto_lib",
        "PlutoLib — the Fabric API of Horizon. `use pluto_lib::ServerPlayConnectionEvents;`",
        &["\"^0.1\""],
    ),
    k("crate", "id", "The crate's ID."),
    k("crate", "path", "Its folder in the bundle."),
    k("crate", "dependent", "The game crate that depends on it."),
    k("module", "id", "The module's ID."),
    k("module", "file", "The game file it is added to."),
    k("module", "name", "The module name."),
    k("module", "source", "The source file in the bundle."),
    kv("module", "visibility", "`pub` or private.", &["\"pub\""]),
];

fn keys_for(file: &str) -> Option<&'static [Key]> {
    match file.rsplit('/').next()? {
        "sunrise-mod.toml" => Some(SUNRISE),
        "horizon-mod.toml" => Some(HORIZON),
        "horizon-mixin.toml" => Some(MIXIN),
        _ => None,
    }
}

/// カーソルのある行の表（`[native]`・`[[native.module]]` → `native`）。
fn current_table(q: &TextQuery) -> String {
    for line in q
        .text
        .lines()
        .take(q.line as usize + 1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let t = line.trim();
        if t.starts_with('[') {
            let name = t.trim_start_matches('[').split(']').next().unwrap_or_default().trim();
            return name.split('.').next().unwrap_or(name).to_string();
        }
    }
    String::new()
}

fn manifest(file: &str, q: &TextQuery) -> Vec<CompletionItem> {
    let Some(keys) = keys_for(file) else { return Vec::new() };
    let before = q.before_cursor();
    let table = current_table(q);
    let t = before.trim_start();
    if t.starts_with('[') {
        // 表の名前。
        let mut seen = BTreeSet::new();
        return keys
            .iter()
            .filter(|k| !k.table.is_empty() && seen.insert(k.table))
            .map(|k| {
                let mut c = completion(k.table, CompletionKind::Module);
                c.detail = Some("table".into());
                c
            })
            .collect();
    }
    if let Some((key, _)) = t.split_once('=') {
        // 値。
        let key = key.trim();
        return keys
            .iter()
            .filter(|k| k.table == table && k.key == key)
            .flat_map(|k| k.values.iter())
            .map(|v| {
                let mut c = completion(*v, CompletionKind::Value);
                c.insert_text = Some(v.trim_matches('"').to_string());
                c.label = v.to_string();
                c
            })
            .collect();
    }
    let present: BTreeSet<&str> = q
        .text
        .lines()
        .filter_map(|l| l.split_once('=').map(|(k, _)| k.trim()))
        .collect();
    keys.iter()
        .filter(|k| k.table == table && !k.key.is_empty() && !present.contains(k.key))
        .map(|k| {
            let mut c = completion(k.key, CompletionKind::Property);
            c.documentation = Some(k.doc.into());
            c.insert_text = Some(format!("{} = ", k.key));
            c
        })
        .collect()
}

fn manifest_hover(file: &str, q: &TextQuery) -> Option<String> {
    let keys = keys_for(file)?;
    let line = q.line_text();
    let key = line.split_once('=')?.0.trim();
    let table = current_table(q);
    keys.iter()
        .find(|k| k.key == key && k.table == table)
        .map(|k| format!("**{}**\n\n{}", k.key, k.doc))
}

/// プロジェクトの中の名前（assets と data を読んで作る）。
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Index {
    pub textures: BTreeSet<String>,
    pub models: BTreeSet<String>,
    pub blocks: BTreeSet<String>,
    pub items: BTreeSet<String>,
    pub tags: BTreeSet<String>,
    pub lang: BTreeSet<String>,
    pub sounds: BTreeSet<String>,
}

impl Index {
    pub fn build() -> Index {
        let mut ix = Index::default();
        for ns in names("assets") {
            let base = format!("assets/{ns}");
            walk(&format!("{base}/textures"), "", &mut |rel| {
                if let Some(p) = rel.strip_suffix(".png") {
                    ix.textures.insert(format!("{ns}:{p}"));
                }
            });
            walk(&format!("{base}/models"), "", &mut |rel| {
                if let Some(p) = rel.strip_suffix(".json") {
                    ix.models.insert(format!("{ns}:{p}"));
                }
            });
            if let Ok(text) = host::read_file(&format!("{base}/lang/en_us.json"))
                && let Ok(serde_json::Value::Object(m)) = serde_json::from_str::<serde_json::Value>(&text)
            {
                ix.lang.extend(m.keys().cloned());
            }
            if let Ok(text) = host::read_file(&format!("{base}/sounds.json"))
                && let Ok(serde_json::Value::Object(m)) = serde_json::from_str::<serde_json::Value>(&text)
            {
                ix.sounds.extend(m.keys().map(|k| format!("{ns}:{k}")));
            }
        }
        for ns in names("data") {
            for loader in ["sunrise", "horizon"] {
                for (dir, set) in [("block", &mut ix.blocks), ("item", &mut ix.items)] {
                    walk(&format!("data/{ns}/{loader}/{dir}"), "", &mut |rel| {
                        if let Some(p) = rel.strip_suffix(".json") {
                            set.insert(format!("{ns}:{p}"));
                        }
                    });
                }
            }
            if let Ok(kinds) = host::list_dir(&format!("data/{ns}/tags")) {
                for kind in kinds.into_iter().filter(|k| k.is_dir) {
                    walk(&format!("data/{ns}/tags/{}", kind.name), "", &mut |rel| {
                        if let Some(p) = rel.strip_suffix(".json") {
                            ix.tags.insert(format!("#{ns}:{p}"));
                        }
                    });
                }
            }
        }
        // ブロックはアイテムにもなる。
        let blocks = ix.blocks.clone();
        ix.items.extend(blocks);
        ix
    }
}

fn names(dir: &str) -> Vec<String> {
    host::list_dir(dir)
        .map(|v| v.into_iter().filter(|e| e.is_dir).map(|e| e.name).collect())
        .unwrap_or_default()
}

fn walk(dir: &str, prefix: &str, f: &mut dyn FnMut(&str)) {
    let Ok(entries) = host::list_dir(dir) else { return };
    for e in entries {
        let rel = if prefix.is_empty() {
            e.name.clone()
        } else {
            format!("{prefix}/{}", e.name)
        };
        if e.is_dir {
            if rel.matches('/').count() < 6 {
                walk(&format!("{dir}/{}", e.name), &rel, f);
            }
        } else {
            f(&rel);
        }
    }
}

/// よく使うバニラのモデル（親）。
const VANILLA_MODELS: &[&str] = &[
    "minecraft:block/cube_all",
    "minecraft:block/cube",
    "minecraft:block/cube_column",
    "minecraft:block/cube_bottom_top",
    "minecraft:block/orientable",
    "minecraft:block/cross",
    "minecraft:block/slab",
    "minecraft:block/stairs",
    "minecraft:item/generated",
    "minecraft:item/handheld",
];

/// JSON の中で、カーソルのある文字列の値のキー（`"parent": "|"` → `parent`）。文字列の中でなければ None。
fn json_key(before: &str) -> Option<(String, bool)> {
    let quotes = before.chars().filter(|&c| c == '"').count() - before.matches("\\\"").count();
    if quotes.is_multiple_of(2) {
        return None;
    }
    let open = before.rfind('"')?;
    let head = before[..open].trim_end();
    if let Some(h) = head.strip_suffix(':') {
        let h = h.trim_end().strip_suffix('"')?;
        let start = h.rfind('"')?;
        return Some((h[start + 1..].to_string(), false));
    }
    // 配列の中や、キーそのもの。
    Some((String::new(), head.ends_with('[') || head.ends_with(',')))
}

/// JSON のファイルの、カーソルの文字列に合う ID の候補。
fn json(file: &str, q: &TextQuery, ix: &Index) -> Vec<CompletionItem> {
    let Some((key, _in_list)) = json_key(q.before_cursor()) else {
        return Vec::new();
    };
    let in_textures = file.contains("/models/")
        && q.text
            .lines()
            .take(q.line as usize + 1)
            .any(|l| l.contains("\"textures\""))
        && !matches!(key.as_str(), "parent" | "loader");
    let mut out: Vec<(String, CompletionKind, &str)> = Vec::new();
    let mut add = |set: &BTreeSet<String>, kind, detail| {
        for s in set {
            out.push((s.clone(), kind, detail));
        }
    };
    match key.as_str() {
        "parent" => {
            add(&ix.models, CompletionKind::File, "model");
            for m in VANILLA_MODELS {
                out.push((m.to_string(), CompletionKind::File, "vanilla model"));
            }
        }
        "model" => add(&ix.models, CompletionKind::File, "model"),
        "item" | "result" | "id" | "base" | "addition" | "template" => {
            add(&ix.items, CompletionKind::Value, "item");
            if key == "item" || key == "id" {
                add(&ix.tags, CompletionKind::Constant, "tag");
            }
        }
        "block" | "name" if file.contains("/loot_table/") => add(&ix.blocks, CompletionKind::Value, "block"),
        "block" => add(&ix.blocks, CompletionKind::Value, "block"),
        "tag" => add(&ix.tags, CompletionKind::Constant, "tag"),
        "translate" | "translation_key" | "translation" => add(&ix.lang, CompletionKind::Text, "translation key"),
        "sound" | "sound_event" => add(&ix.sounds, CompletionKind::Event, "sound"),
        _ if in_textures => add(&ix.textures, CompletionKind::File, "texture"),
        _ if file.contains("/tags/") => {
            add(&ix.items, CompletionKind::Value, "item");
            add(&ix.tags, CompletionKind::Constant, "tag");
        }
        _ => return Vec::new(),
    }
    out.into_iter()
        .take(2000)
        .map(|(label, kind, detail)| {
            let mut c = completion(label, kind);
            c.detail = Some(detail.into());
            c
        })
        .collect()
}

/// Rust: `fn ` の後ろで hook の名前を補う（`impl Hooks for …` の中）。
fn rust(q: &TextQuery, hooks: &[Hook]) -> Vec<CompletionItem> {
    let before = q.before_cursor();
    let t = before.trim_start();
    let Some(word) = t.strip_prefix("fn ") else {
        return Vec::new();
    };
    if !word.chars().all(|c| c.is_alphanumeric() || c == '_') || !in_hooks_impl(q) {
        return Vec::new();
    }
    let indent: String = before.chars().take_while(|c| c.is_whitespace()).collect();
    hooks
        .iter()
        .map(|h| {
            let mut c = completion(h.name.clone(), CompletionKind::Method);
            c.detail = Some(h.signature.clone().unwrap_or_else(|| "hook".into()));
            c.documentation = Some(hook_markdown(h));
            let snippet = h.snippet(&indent);
            c.insert_text = Some(snippet.strip_prefix("fn ").unwrap_or(&snippet).to_string());
            c
        })
        .collect()
}

/// カーソルが `impl … Hooks for …` の中にある。
fn in_hooks_impl(q: &TextQuery) -> bool {
    let mut depth = 0i32;
    for line in q
        .text
        .lines()
        .take(q.line as usize)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        depth += line.matches('}').count() as i32 - line.matches('{').count() as i32;
        if depth < 0 {
            if line.contains("impl") && line.contains("Hooks for") {
                return true;
            }
            // 1 つ外の `{` が impl でなければ、もっと外も見る。
            depth = 0;
        }
    }
    false
}

pub fn hook_markdown(h: &Hook) -> String {
    let mut md = String::new();
    if let Some(s) = &h.signature {
        md.push_str(&format!("```rust\n{s}\n```\n\n"));
    }
    if !h.doc.is_empty() {
        md.push_str(&h.doc);
        md.push_str("\n\n");
    }
    if let Some(side) = &h.side {
        md.push_str(&format!("Side: `{side}`\n\n"));
    }
    if !h.counterparts.is_empty() {
        md.push_str("Elsewhere: ");
        md.push_str(
            &h.counterparts
                .iter()
                .map(|c| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(", "),
        );
        md.push('\n');
    }
    md
}

/// カーソルの下の語（英数字と `_`）。
fn word_at(q: &TextQuery) -> String {
    let chars: Vec<char> = q.line_text().chars().collect();
    let col = (q.column as usize).min(chars.len());
    let is = |c: &char| c.is_alphanumeric() || *c == '_';
    let start = chars[..col].iter().rposition(|c| !is(c)).map_or(0, |i| i + 1);
    let end = chars[col..]
        .iter()
        .position(|c| !is(c))
        .map_or(chars.len(), |i| col + i);
    chars[start..end].iter().collect()
}

pub fn complete(file: &str, q: &TextQuery, ix: &Index, hooks: &[Hook]) -> Vec<CompletionItem> {
    if file.ends_with(".toml") {
        manifest(file, q)
    } else if file.ends_with(".json") {
        if file.starts_with("assets/") || file.starts_with("data/") {
            json(file, q, ix)
        } else {
            Vec::new()
        }
    } else if file.ends_with(".rs") {
        rust(q, hooks)
    } else {
        Vec::new()
    }
}

pub fn hover(file: &str, q: &TextQuery, hooks: &[Hook]) -> Option<String> {
    if file.ends_with(".toml") {
        return manifest_hover(file, q);
    }
    if file.ends_with(".rs") {
        let w = word_at(q);
        if q.line_text().contains("fn ") {
            return hooks.iter().find(|h| h.name == w).map(hook_markdown);
        }
    }
    None
}

/// データの JSON の中の、自分の名前空間の参照で、無いもの（保存したときに出す）。
pub fn missing_refs(file: &str, text: &str, ix: &Index, own: &[String]) -> Vec<(u32, u32, u32, String)> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let mut refs: Vec<(String, &'static str)> = Vec::new();
    fn visit(v: &serde_json::Value, key: &str, in_tex: bool, out: &mut Vec<(String, &'static str)>) {
        match v {
            serde_json::Value::String(s) => {
                let kind = match key {
                    "parent" | "model" => Some("model"),
                    _ if in_tex => Some("texture"),
                    _ => None,
                };
                if let Some(k) = kind
                    && !s.starts_with('#')
                {
                    out.push((s.clone(), k));
                }
            }
            serde_json::Value::Object(m) => {
                for (k, x) in m {
                    visit(x, k, in_tex || key == "textures", out);
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| visit(x, key, in_tex, out)),
            _ => {}
        }
    }
    if !file.starts_with("assets/") {
        return Vec::new();
    }
    visit(&json, "", false, &mut refs);
    let mut out = Vec::new();
    for (r, kind) in refs {
        let Some((ns, _)) = r.split_once(':') else { continue };
        if !own.iter().any(|o| o == ns) {
            continue;
        }
        let set = if kind == "model" { &ix.models } else { &ix.textures };
        if set.contains(&r) {
            continue;
        }
        let needle = format!("\"{r}\"");
        let (line, col) = text
            .lines()
            .enumerate()
            .find_map(|(i, l)| l.find(&needle).map(|c| (i as u32, l[..c].chars().count() as u32 + 1)))
            .unwrap_or((0, 0));
        let len = r.chars().count() as u32;
        let what = if kind == "model" {
            format!("assets/{}/models/{}.json", ns, r.split_once(':').map_or("", |x| x.1))
        } else {
            format!("assets/{}/textures/{}.png", ns, r.split_once(':').map_or("", |x| x.1))
        };
        out.push((line, col, col + len, format!("No {kind} `{r}` ({what} is missing)")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(text: &str) -> TextQuery {
        let line = text.lines().count().saturating_sub(1) as u32;
        let column = text.lines().last().unwrap_or("").chars().count() as u32;
        TextQuery {
            line,
            column,
            text: text.to_string(),
            trigger: None,
        }
    }

    #[test]
    fn manifest_keys_and_values() {
        let items = manifest("sunrise-mod.toml", &q("id = \"x\"\nsi"));
        assert!(items.iter().any(|c| c.label == "side"));
        assert!(!items.iter().any(|c| c.label == "id"));
        let items = manifest("sunrise-mod.toml", &q("side = \"b"));
        assert!(items.iter().any(|c| c.label == "\"both\""));
        let items = manifest("horizon-mixin.toml", &q("[mod]\nid = \"x\"\n[dependencies]\npl"));
        assert_eq!(items[0].label, "pluto_lib");
        assert!(
            manifest_hover("sunrise-mod.toml", &q("[native]\nsunrise = \"abc"))
                .unwrap()
                .contains("pin")
        );
    }

    #[test]
    fn json_context() {
        assert_eq!(json_key("  \"parent\": \"minecraft:bl"), Some(("parent".into(), false)));
        assert_eq!(json_key("  \"parent\": \"x\","), None);
        let mut ix = Index::default();
        ix.textures.insert("my:block/a".into());
        ix.models.insert("my:block/a".into());
        let text = "{\n  \"parent\": \"minecraft:block/cube_all\",\n  \"textures\": {\n    \"all\": \"my:bl";
        let items = json("assets/my/models/block/a.json", &q(text), &ix);
        assert_eq!(items[0].label, "my:block/a");
        assert_eq!(items[0].detail.as_deref(), Some("texture"));
        let text = "{\n  \"parent\": \"";
        assert!(
            json("assets/my/models/block/a.json", &q(text), &ix)
                .iter()
                .any(|c| c.label == "minecraft:block/cube_all")
        );
    }

    #[test]
    fn finds_missing_textures() {
        let mut ix = Index::default();
        ix.textures.insert("my:block/a".into());
        let text = "{\n  \"parent\": \"minecraft:block/cube_all\",\n  \"textures\": { \"all\": \"my:block/b\" }\n}";
        let m = missing_refs("assets/my/models/block/a.json", text, &ix, &["my".into()]);
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].0, m[0].1), (2, 24));
        assert!(m[0].3.contains("assets/my/textures/block/b.png"));
    }

    #[test]
    fn rust_hooks_in_impl() {
        let hooks = vec![Hook {
            name: "player_logged_in".into(),
            signature: Some("fn player_logged_in(&self, host: &mut dyn ServerHost)".into()),
            ..Default::default()
        }];
        let text = "#[mod_api::sunrise_mod]\nimpl Hooks for Greeter {\n    fn pla";
        let items = rust(&q(text), &hooks);
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].insert_text.as_deref(),
            Some("player_logged_in(&self, host: &mut dyn ServerHost) {\n        \n    }")
        );
        assert!(rust(&q("fn main() {\n    fn pla"), &hooks).is_empty());
    }
}
