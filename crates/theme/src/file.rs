use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Dark,
    Light,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fonts {
    pub ui: String,
    pub mono: String,
    pub mono_size: f32,
    /// 言語ごとの代替フォント（例: `ja` → `Noto Sans JP`）。
    #[serde(default)]
    pub fallbacks: BTreeMap<String, Vec<String>>,
}

impl Default for Fonts {
    fn default() -> Self {
        Fonts {
            ui: "Inter".into(),
            mono: "JetBrains Mono".into(),
            mono_size: 13.0,
            fallbacks: BTreeMap::new(),
        }
    }
}

/// テーマファイル（JSON）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThemeFile {
    pub name: String,
    pub mode: Mode,
    #[serde(default)]
    pub fonts: Option<Fonts>,
    /// Core Token の値（キーは tokens.yaml の名前）。
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
    /// 拡張 Token の上書き。
    #[serde(default)]
    pub tokens: BTreeMap<String, String>,
}

impl ThemeFile {
    pub fn from_json(s: &str) -> anyhow::Result<ThemeFile> {
        Ok(serde_json::from_str(s)?)
    }
}

/// syntax テーマ（色分けの色だけのテーマ。`theme: [syntax]` の権限で拡張機能が足す）。
/// UI テーマとは別に選べ、選んだ UI テーマの `highlight.syntax.*` を上書きする。
///
/// ```json
/// { "name": "GitHub Dark", "mode": "dark", "syntax": { "keyword": "#ff7b72", "comment.doc": "#8b949e" } }
/// ```
///
/// `syntax` の鍵は `highlight.syntax.` を除いた Core Token の名前。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyntaxTheme {
    pub name: String,
    /// どちらの明るさの UI テーマ向けか（一覧で並べるときの目安。どの UI テーマにも重ねられる）。
    #[serde(default)]
    pub mode: Option<Mode>,
    pub syntax: BTreeMap<String, String>,
}

impl SyntaxTheme {
    /// 読み込み、知らない鍵は警告にして捨てる。
    pub fn from_json(s: &str) -> anyhow::Result<(SyntaxTheme, Vec<String>)> {
        let mut t: SyntaxTheme = serde_json::from_str(s)?;
        if t.name.trim().is_empty() {
            anyhow::bail!("name が無い");
        }
        let mut warnings = Vec::new();
        t.syntax.retain(|k, _| {
            let known = crate::Token::ALL
                .iter()
                .any(|tok| tok.key().strip_prefix("highlight.syntax.") == Some(k.as_str()));
            if !known {
                warnings.push(format!("syntax の `{k}` は知らない名前"));
            }
            known
        });
        Ok((t, warnings))
    }

    /// UI テーマの色分けの色を、この syntax テーマの色で上書きする。
    pub fn apply_to(&self, file: &mut ThemeFile) {
        for (k, v) in &self.syntax {
            file.colors.insert(format!("highlight.syntax.{k}"), v.clone());
        }
    }
}

pub const NUCLEUS_ONE_DARK: &str = include_str!("../themes/nucleus-one-dark.json");
pub const NUCLEUS_ONE_LIGHT: &str = include_str!("../themes/nucleus-one-light.json");

/// 同梱テーマ。Core Token をすべて定義している（テストで確認）。
pub fn builtin(mode: Mode) -> ThemeFile {
    let src = match mode {
        Mode::Dark => NUCLEUS_ONE_DARK,
        Mode::Light => NUCLEUS_ONE_LIGHT,
    };
    ThemeFile::from_json(src).expect("bundled theme is valid JSON")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syntax_themes_override_only_syntax_colors() {
        let (t, warnings) = SyntaxTheme::from_json(
            r##"{ "name": "S", "mode": "dark", "syntax": { "keyword": "#ff0000", "comment.doc": "#00ff00", "nope": "#000000" } }"##,
        )
        .unwrap();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(t.mode, Some(Mode::Dark));
        let mut file = builtin(Mode::Light);
        let background = file.colors["background"].clone();
        t.apply_to(&mut file);
        assert_eq!(file.colors["highlight.syntax.keyword"], "#ff0000");
        assert_eq!(file.colors["highlight.syntax.comment.doc"], "#00ff00");
        assert_eq!(file.colors["background"], background);
        assert!(SyntaxTheme::from_json(r#"{ "name": " ", "syntax": {} }"#).is_err());
    }
}
