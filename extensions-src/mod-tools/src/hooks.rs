//! Sunrise の hook の一覧を、プロジェクトの SDK（`.sunrise/sdk/`）から読む。手で書いた一覧は持たない。
//!
//! - 受け取る関数の形は、SDK の Rust のソース（`sunrise-mod-api` の `trait Hooks`）の `fn 名前(&self, host: …)` から取る。
//!   引数の host の型は hook ごとに違う（`&mut dyn ServerHost`・`&dyn ClientHost` など）ので、推し量らずに写す。
//! - 説明と NeoForge・Fabric・Paper での名前は `surface.json` の `hook:<名前>` の記録から足す（あれば）。

use std::collections::BTreeMap;

use nucleus_extension_api::host;

pub const SDK: &str = ".sunrise/sdk";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hook {
    pub name: String,
    /// `fn name(&self, host: &mut dyn ServerHost, event: &mut XEvent<'_>)`（本体なし）。
    pub signature: Option<String>,
    pub doc: String,
    /// NeoForge・Fabric・Paper での名前。
    pub counterparts: Vec<String>,
    pub side: Option<String>,
}

impl Hook {
    /// 入れる文字（`impl Hooks for …` の中に置く形）。
    pub fn snippet(&self, indent: &str) -> String {
        let sig = self
            .signature
            .clone()
            .unwrap_or_else(|| format!("fn {}(&self, host: &dyn mod_api::Host, event: &mut ())", self.name));
        format!("{sig} {{\n{indent}    \n{indent}}}")
    }

    pub fn summary(&self) -> String {
        self.doc.lines().next().unwrap_or_default().to_string()
    }
}

/// SDK を読む。SDK が無ければ空。
pub fn load() -> Vec<Hook> {
    let mut hooks: BTreeMap<String, Hook> = BTreeMap::new();
    for (name, sig, doc) in source_hooks() {
        hooks.insert(
            name.clone(),
            Hook {
                name,
                signature: Some(sig),
                doc,
                ..Default::default()
            },
        );
    }
    if let Ok(text) = host::read_file(&format!("{SDK}/surface.json"))
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(&text)
    {
        let mut found = Vec::new();
        surface_hooks(&json, &mut found);
        for (name, doc, counterparts, side) in found {
            let h = hooks.entry(name.clone()).or_insert_with(|| Hook {
                name,
                ..Default::default()
            });
            if h.doc.is_empty() {
                h.doc = doc;
            }
            h.counterparts = counterparts;
            h.side = side;
        }
    }
    hooks.into_values().collect()
}

/// surface.json の中の `hook:<名前>` の記録（形が変わっても読めるように、木を全部たどる）。
fn surface_hooks(v: &serde_json::Value, out: &mut Vec<(String, String, Vec<String>, Option<String>)>) {
    match v {
        serde_json::Value::Object(map) => {
            if let Some(id) = map.get("id").and_then(|v| v.as_str())
                && let Some(name) = id.strip_prefix("hook:")
                && !name.contains('.')
            {
                let doc = map.get("doc").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                let mut cp = Vec::new();
                if let Some(c) = map.get("counterparts") {
                    strings(c, &mut cp);
                }
                let side = map.get("side").and_then(|v| v.as_str()).map(str::to_string);
                out.push((name.to_string(), doc, cp, side));
            }
            for (k, child) in map {
                // id を鍵にした形（`{"hook:x": {...}}`）にも合わせる。
                if let Some(name) = k.strip_prefix("hook:")
                    && !name.contains('.')
                    && let serde_json::Value::Object(m) = child
                    && !m.contains_key("id")
                {
                    let doc = m.get("doc").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                    let mut cp = Vec::new();
                    if let Some(c) = m.get("counterparts") {
                        strings(c, &mut cp);
                    }
                    out.push((
                        name.to_string(),
                        doc,
                        cp,
                        m.get("side").and_then(|v| v.as_str()).map(str::to_string),
                    ));
                }
                surface_hooks(child, out);
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|i| surface_hooks(i, out)),
        _ => {}
    }
}

fn strings(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        serde_json::Value::Object(m) => {
            for (k, x) in m {
                let before = out.len();
                strings(x, out);
                for s in &mut out[before..] {
                    *s = format!("{k}: {s}");
                }
            }
        }
        _ => {}
    }
}

/// SDK のソースの `trait Hooks` から、hook の関数の形と説明を取る。
fn source_hooks() -> Vec<(String, String, String)> {
    let roots = [
        format!("{SDK}/api/crates/sunrise-mod-api/src"),
        format!("{SDK}/api/crates"),
        format!("{SDK}/api"),
    ];
    let Some(root) = roots.iter().find(|r| host::list_dir(r).is_ok()) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    collect_rs(root, &mut files, 0);
    let mut out = Vec::new();
    for f in files {
        let Ok(text) = host::read_file(&f) else { continue };
        if !text.contains("trait Hooks") {
            continue;
        }
        out.extend(parse_hooks_trait(&text));
    }
    out
}

fn collect_rs(dir: &str, out: &mut Vec<String>, depth: u32) {
    if depth > 8 || out.len() > 2000 {
        return;
    }
    let Ok(entries) = host::list_dir(dir) else { return };
    for e in entries {
        if e.name.starts_with('.') || e.name == "target" || e.name == "tests" {
            continue;
        }
        let path = format!("{dir}/{}", e.name);
        if e.is_dir {
            collect_rs(&path, out, depth + 1);
        } else if e.name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// `pub trait Hooks … { … }` の中の `fn 名前(&self, …)` を、前の `///` の説明と一緒に取る。
pub fn parse_hooks_trait(text: &str) -> Vec<(String, String, String)> {
    let Some(start) = text.find("trait Hooks") else {
        return Vec::new();
    };
    let Some(open) = text[start..].find('{').map(|i| start + i) else {
        return Vec::new();
    };
    // 対応する `}` まで。
    let mut depth = 0i32;
    let mut end = text.len();
    for (i, c) in text[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = open + i;
                    break;
                }
            }
            _ => {}
        }
    }
    let body = &text[open + 1..end];
    let mut out = Vec::new();
    let mut doc: Vec<String> = Vec::new();
    let mut depth = 0i32;
    let mut lines = body.lines().peekable();
    while let Some(line) = lines.next() {
        let t = line.trim();
        if depth == 0 {
            if let Some(d) = t.strip_prefix("///") {
                doc.push(d.strip_prefix(' ').unwrap_or(d).to_string());
                continue;
            }
            if t.starts_with("#[") {
                continue;
            }
            if t.starts_with("fn ") {
                // 引数が何行にも分かれていれば、`{` か `;` まで続ける。
                let mut sig = t.to_string();
                while !sig.contains('{') && !sig.ends_with(';') {
                    let Some(next) = lines.next() else { break };
                    let n = next.trim();
                    if !sig.ends_with('(') && !n.starts_with(')') {
                        sig.push(' ');
                    }
                    sig.push_str(n);
                }
                let opens = sig.matches('{').count() as i32 - sig.matches('}').count() as i32;
                let head = sig
                    .split('{')
                    .next()
                    .unwrap_or(&sig)
                    .trim()
                    .trim_end_matches(';')
                    .trim();
                let head = head.replace(", )", ")").replace(",)", ")");
                let name = head[3..]
                    .split(['(', '<'])
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if head.contains("self") && !name.is_empty() {
                    out.push((name, head.to_string(), doc.join("\n")));
                }
                doc.clear();
                depth += opens;
                continue;
            }
            if !t.is_empty() {
                doc.clear();
            }
        }
        depth += t.matches('{').count() as i32 - t.matches('}').count() as i32;
        depth = depth.max(0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_trait() {
        let src = r#"
/// The game's moments.
pub trait Hooks: Send + Sync {
    /// A player joined.
    ///
    /// More text.
    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        let _ = (host, event);
    }

    #[doc(hidden)]
    fn screen_init_post(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenInitPostEvent<'_>,
    ) {}

    fn tick(&self, host: HostSide<'_>);
}
fn outside(&self) {}
"#;
        let h = parse_hooks_trait(src);
        assert_eq!(h.len(), 3);
        assert_eq!(h[0].0, "player_logged_in");
        assert_eq!(
            h[0].1,
            "fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>)"
        );
        assert_eq!(h[0].2, "A player joined.\n\nMore text.");
        assert_eq!(
            h[1].1,
            "fn screen_init_post(&self, host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>)"
        );
        assert_eq!(h[2].1, "fn tick(&self, host: HostSide<'_>)");
    }

    #[test]
    fn reads_surface_records() {
        let j: serde_json::Value = serde_json::from_str(
            r#"{"schema":1,"records":[{"id":"hook:player_logged_in","doc":"Joined.","side":"server",
            "counterparts":{"neoforge":"PlayerLoggedInEvent","fabric":"ServerPlayConnectionEvents.JOIN"}},
            {"id":"hook:player_logged_in.player","doc":"x"}]}"#,
        )
        .unwrap();
        let mut out = Vec::new();
        surface_hooks(&j, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0, "player_logged_in");
        assert_eq!(
            out[0].2,
            [
                "neoforge: PlayerLoggedInEvent",
                "fabric: ServerPlayConnectionEvents.JOIN"
            ]
        );
    }
}
