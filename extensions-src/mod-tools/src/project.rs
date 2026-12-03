//! 開いているフォルダが、どの Mod のプロジェクトかを見分ける。
//!
//! - `sunrise-mod.toml`: Sunrise の Mod。`[native]` があればコードの Mod。
//! - `horizon-mod.toml`: Horizon のデータの Mod。
//! - `horizon-mixin.toml`: Horizon のコードの Mod（native のバンドル）。`[mod] id`。

use nucleus_extension_api::host;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Sunrise,
    Horizon,
}

impl Platform {
    pub fn name(self) -> &'static str {
        match self {
            Platform::Sunrise => "Sunrise",
            Platform::Horizon => "Horizon",
        }
    }

    /// `cargo <tool>` の名前。
    pub fn tool(self) -> &'static str {
        match self {
            Platform::Sunrise => "sunrise-mod",
            Platform::Horizon => "horizon-mod",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub platform: Platform,
    /// コード（Rust）の Mod。
    pub native: bool,
    pub id: String,
    pub name: String,
    /// マニフェストのファイル名。
    pub manifest: &'static str,
    /// PlutoLib を使っている（Horizon のコードの Mod だけ）。
    pub pluto: bool,
}

fn table(text: &str) -> toml::Table {
    text.parse::<toml::Table>().unwrap_or_default()
}

fn string(t: &toml::Table, key: &str) -> String {
    t.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string()
}

/// ワークスペースの根のマニフェストから見分ける。
pub fn detect() -> Option<Project> {
    if let Ok(text) = host::read_file("sunrise-mod.toml") {
        let t = table(&text);
        return Some(Project {
            platform: Platform::Sunrise,
            native: t.contains_key("native"),
            id: string(&t, "id"),
            name: string(&t, "name"),
            manifest: "sunrise-mod.toml",
            pluto: false,
        });
    }
    if let Ok(text) = host::read_file("horizon-mod.toml") {
        let t = table(&text);
        return Some(Project {
            platform: Platform::Horizon,
            native: false,
            id: string(&t, "id"),
            name: string(&t, "name"),
            manifest: "horizon-mod.toml",
            pluto: false,
        });
    }
    if let Ok(text) = host::read_file("horizon-mixin.toml") {
        let t = table(&text);
        let m = t.get("mod").and_then(|v| v.as_table()).cloned().unwrap_or_default();
        let pluto = t
            .get("dependencies")
            .and_then(|v| v.as_table())
            .is_some_and(|d| d.contains_key("pluto_lib"));
        return Some(Project {
            platform: Platform::Horizon,
            native: true,
            id: string(&m, "id"),
            name: string(&m, "id"),
            manifest: "horizon-mixin.toml",
            pluto,
        });
    }
    None
}

/// 表示名から Mod ID を作る（`[a-z0-9_]`、64 文字まで）。道具がフォルダの名前から作るのと同じ考え。
pub fn id_from_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    let mut out = out.trim_end_matches('_').to_string();
    out.truncate(64);
    out
}

/// Mod ID を確かめる。良ければ None。
pub fn check_id(id: &str) -> Option<&'static str> {
    if id.is_empty() {
        Some("The mod ID is empty.")
    } else if id.len() > 64 {
        Some("The mod ID is longer than 64 characters.")
    } else if !id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        Some("Use only a–z, 0–9 and _ in the mod ID.")
    } else if id == "minecraft" || id == "c" || id == "sunrise" || id == "horizon" {
        Some("This ID belongs to the game or the loader.")
    } else {
        None
    }
}

/// フォルダの名前（道具に渡すパスの最後）。ID の `_` を `-` にする（`glowing_blocks` → `glowing-blocks`）。
pub fn folder_from_id(id: &str) -> String {
    id.replace('_', "-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert_eq!(id_from_name("Glowing Blocks!"), "glowing_blocks");
        assert_eq!(id_from_name("  My  Mod 2 "), "my_mod_2");
        assert_eq!(id_from_name("日本語"), "");
        assert!(check_id("glowing_blocks").is_none());
        assert!(check_id("Bad-Id").is_some());
        assert!(check_id("minecraft").is_some());
        assert_eq!(folder_from_id("glowing_blocks"), "glowing-blocks");
    }
}
