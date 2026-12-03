//! アイコンテーマ（`icon_themes`、`theme: [icons]` の権限）。ファイルとフォルダの名前からアイコン（SVG）を選ぶ。
//!
//! ```json
//! {
//!   "name": "Material Icons",
//!   "icons": { "file": "icons/file.svg", "rust": "icons/rust.svg", "folder": "icons/folder.svg" },
//!   "light_icons": { "rust": "icons/rust_light.svg" },
//!   "file": "file", "folder": "folder", "folder_open": "folder-open",
//!   "file_names": { "cargo.toml": "rust" },
//!   "extensions": { "rs": "rust", "d.ts": "typescript-def" },
//!   "folder_names": { "src": "folder-src" },
//!   "folder_names_open": { "src": "folder-src-open" }
//! }
//! ```
//!
//! `icons` はアイコンの名前 → SVG のファイル（拡張機能のフォルダからの相対パス）。ほかの欄はアイコンの名前を指す。
//! `light_icons` は明るいテーマのときだけ差し替える。名前は小文字で比べる。

use std::{collections::HashMap, sync::Arc};

use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct IconThemeFile {
    pub name: String,
    pub icons: HashMap<String, String>,
    pub light_icons: HashMap<String, String>,
    pub file: Option<String>,
    pub folder: Option<String>,
    pub folder_open: Option<String>,
    pub file_names: HashMap<String, String>,
    pub extensions: HashMap<String, String>,
    pub folder_names: HashMap<String, String>,
    pub folder_names_open: HashMap<String, String>,
}

/// 読み込んだアイコンテーマ（SVG の中身も持つ。画面側へもそのまま送れる）。
#[derive(Clone, Debug)]
pub struct IconTheme {
    pub name: String,
    def: IconThemeFile,
    /// SVG のファイル（相対パス）→ 中身。
    svgs: HashMap<String, Arc<[u8]>>,
}

/// 選んだアイコン: キャッシュの鍵（テーマとファイル）と SVG の中身。
#[derive(Clone, Debug)]
pub struct IconRef<'a> {
    pub key: String,
    pub svg: &'a Arc<[u8]>,
}

impl IconTheme {
    /// `read`: 拡張機能のフォルダの相対パスを読む。読めない SVG は警告にして飛ばす。
    pub fn load(
        json: &str,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, String>,
    ) -> Result<(IconTheme, Vec<String>), String> {
        let def: IconThemeFile = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if def.name.trim().is_empty() {
            return Err("name が無い".into());
        }
        let lower = |m: HashMap<String, String>| m.into_iter().map(|(k, v)| (k.to_lowercase(), v)).collect();
        let def = IconThemeFile {
            file_names: lower(def.file_names),
            extensions: lower(def.extensions),
            folder_names: lower(def.folder_names),
            folder_names_open: lower(def.folder_names_open),
            ..def
        };
        let mut warnings = Vec::new();
        let mut svgs = HashMap::new();
        for path in def.icons.values().chain(def.light_icons.values()) {
            if svgs.contains_key(path) {
                continue;
            }
            if !path.to_ascii_lowercase().ends_with(".svg") {
                warnings.push(format!("`{path}`: SVG だけを使える"));
                continue;
            }
            match read(path) {
                Ok(b) => {
                    svgs.insert(path.clone(), Arc::from(b));
                }
                Err(e) => warnings.push(e),
            }
        }
        Ok((
            IconTheme {
                name: def.name.clone(),
                def,
                svgs,
            },
            warnings,
        ))
    }

    /// テーマが使う SVG のファイル（画面へ送るもの）。
    pub fn files(def_json: &str) -> Vec<String> {
        let def: IconThemeFile = serde_json::from_str(def_json).unwrap_or_default();
        let mut v: Vec<String> = def.icons.into_values().chain(def.light_icons.into_values()).collect();
        v.sort();
        v.dedup();
        v
    }

    fn icon(&self, id: &str, light: bool) -> Option<IconRef<'_>> {
        let path = light
            .then(|| self.def.light_icons.get(id))
            .flatten()
            .or_else(|| self.def.icons.get(id))?;
        let svg = self.svgs.get(path)?;
        Some(IconRef {
            key: format!("{}\u{0}{path}", self.name),
            svg,
        })
    }

    /// ファイルのアイコン（名前 → いちばん長い拡張子 → 既定）。
    pub fn file(&self, name: &str, light: bool) -> Option<IconRef<'_>> {
        let lower = name.to_lowercase();
        if let Some(id) = self.def.file_names.get(&lower)
            && let Some(i) = self.icon(id, light)
        {
            return Some(i);
        }
        // `a.d.ts` は `d.ts`、次に `ts`。
        let mut rest = lower.as_str();
        while let Some((_, ext)) = rest.split_once('.') {
            if let Some(id) = self.def.extensions.get(ext)
                && let Some(i) = self.icon(id, light)
            {
                return Some(i);
            }
            rest = ext;
        }
        self.icon(self.def.file.as_deref()?, light)
    }

    /// フォルダのアイコン（名前 → 既定）。
    pub fn folder(&self, name: &str, open: bool, light: bool) -> Option<IconRef<'_>> {
        let lower = name.to_lowercase();
        let named = if open {
            self.def
                .folder_names_open
                .get(&lower)
                .or_else(|| self.def.folder_names.get(&lower))
        } else {
            self.def.folder_names.get(&lower)
        };
        if let Some(id) = named
            && let Some(i) = self.icon(id, light)
        {
            return Some(i);
        }
        let default = if open {
            self.def.folder_open.as_deref().or(self.def.folder.as_deref())
        } else {
            self.def.folder.as_deref()
        };
        self.icon(default?, light)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEF: &str = r#"{
  "name": "T",
  "icons": { "file": "f.svg", "rust": "rust.svg", "dts": "dts.svg", "ts": "ts.svg", "folder": "d.svg",
             "folder-open": "do.svg", "src": "src.svg", "src-open": "src-open.svg", "bad": "x.png", "gone": "gone.svg" },
  "light_icons": { "rust": "rust_light.svg" },
  "file": "file", "folder": "folder", "folder_open": "folder-open",
  "file_names": { "Cargo.toml": "rust", "broken": "gone" },
  "extensions": { "rs": "rust", "d.ts": "dts", "ts": "ts" },
  "folder_names": { "src": "src" },
  "folder_names_open": { "src": "src-open" }
}"#;

    fn theme() -> (IconTheme, Vec<String>) {
        IconTheme::load(DEF, |p| {
            if p == "gone.svg" {
                Err(format!("`{p}` が無い"))
            } else {
                Ok(p.as_bytes().to_vec())
            }
        })
        .unwrap()
    }

    fn file(t: &IconTheme, name: &str, light: bool) -> String {
        String::from_utf8(t.file(name, light).unwrap().svg.to_vec()).unwrap()
    }

    #[test]
    fn picks_icons_by_name_extension_and_mode() {
        let (t, warnings) = theme();
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert_eq!(file(&t, "main.RS", false), "rust.svg");
        assert_eq!(file(&t, "main.rs", true), "rust_light.svg");
        assert_eq!(file(&t, "cargo.toml", false), "rust.svg");
        assert_eq!(file(&t, "index.d.ts", false), "dts.svg");
        assert_eq!(file(&t, "index.ts", false), "ts.svg");
        assert_eq!(file(&t, "README", false), "f.svg");
        // アイコンが読めなかったものは、拡張子か既定に戻る。
        assert_eq!(file(&t, "broken", false), "f.svg");
        let folder = |n: &str, open| String::from_utf8(t.folder(n, open, false).unwrap().svg.to_vec()).unwrap();
        assert_eq!(folder("SRC", false), "src.svg");
        assert_eq!(folder("src", true), "src-open.svg");
        assert_eq!(folder("docs", false), "d.svg");
        assert_eq!(folder("docs", true), "do.svg");
        assert_ne!(t.file("a.rs", false).unwrap().key, t.file("a.rs", true).unwrap().key);
        assert!(IconTheme::load(r#"{ "icons": {} }"#, |_| Ok(vec![])).is_err());
        assert_eq!(IconTheme::files(DEF).len(), 11);
    }
}
