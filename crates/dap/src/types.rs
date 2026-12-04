//! DAP の応答の中身のうち、画面で使うもの（知らない欄は捨てる）。

use serde::Deserialize;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    /// 中身をアダプターに聞くもの（path が無いとき）。
    #[serde(default)]
    pub source_reference: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Thread {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StackFrame {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub source: Option<Source>,
    /// 1 から数える。
    pub line: i64,
    #[serde(default)]
    pub column: i64,
    #[serde(default)]
    pub presentation_hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub name: String,
    pub variables_reference: i64,
    #[serde(default)]
    pub expensive: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Variable {
    pub name: String,
    pub value: String,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    /// 0 より大きければ中身（子の変数）がある。
    #[serde(default)]
    pub variables_reference: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Breakpoint {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub line: Option<i64>,
    #[serde(default)]
    pub message: Option<String>,
}

/// 応答の `body` の一部を読む（例: `items(&body, "threads")`）。
pub fn items<T: serde::de::DeserializeOwned>(body: &serde_json::Value, key: &str) -> Vec<T> {
    body.get(key)
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}
