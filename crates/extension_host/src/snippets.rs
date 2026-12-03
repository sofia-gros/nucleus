//! スニペットのファイル（`contributes.snippets`）。VS Code と同じ形の JSON（コメントと最後の `,` も読む）:
//!
//! ```json
//! { "Function": { "prefix": ["fn", "func"], "body": ["fn ${1:name}() {", "\t$0", "}"], "description": "A function" } }
//! ```

use serde::Deserialize;

/// 1 つのスニペット。
#[derive(Clone, Debug, PartialEq)]
pub struct Snippet {
    /// 表示の名前（ファイルの中のキー）。
    pub name: String,
    /// 打つ言葉（どれか 1 つと合えば出す）。
    pub prefixes: Vec<String>,
    /// LSP のスニペットの書き方の本文（行は `\n` でつないだもの）。
    pub body: String,
    pub description: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn into_vec(self) -> Vec<String> {
        match self {
            OneOrMany::One(s) => vec![s],
            OneOrMany::Many(v) => v,
        }
    }
}

#[derive(Deserialize)]
struct Raw {
    prefix: Option<OneOrMany>,
    body: OneOrMany,
    #[serde(default)]
    description: Option<OneOrMany>,
}

/// ファイルを読む。読めないもの（本文が無いなど）は飛ばし、理由を返す。
pub fn parse(text: &str) -> Result<(Vec<Snippet>, Vec<String>), String> {
    let clean = strip_jsonc(text);
    let map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&clean).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    for (name, v) in map {
        match serde_json::from_value::<Raw>(v) {
            Ok(r) => {
                let prefixes: Vec<String> = r
                    .prefix
                    .map(OneOrMany::into_vec)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|p| !p.trim().is_empty())
                    .collect();
                if prefixes.is_empty() {
                    skipped.push(format!("`{name}`: prefix が無い"));
                    continue;
                }
                out.push(Snippet {
                    name,
                    prefixes,
                    body: r.body.into_vec().join("\n"),
                    description: r.description.map(|d| d.into_vec().join("\n")),
                });
            }
            Err(e) => skipped.push(format!("`{name}`: {e}")),
        }
    }
    Ok((out, skipped))
}

/// `//`・`/* */` のコメントと、`}`・`]` の前の `,` を外す（文字列の中はそのまま）。
fn strip_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => {
                    if let Some(n) = chars.next() {
                        out.push(n);
                    }
                }
                '"' => in_string = false,
                _ => {}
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
            '}' | ']' => {
                // 直前の空白の前の `,` を消す。
                let trimmed = out.trim_end().len();
                if out[..trimmed].ends_with(',') {
                    out.truncate(trimmed - 1);
                }
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_vscode_snippet_files() {
        let (s, skipped) = parse(
            r#"{
  // コメント
  "Function": { "prefix": ["fn", "func"], "body": ["fn ${1:name}() {", "\t$0", "}"], "description": "A function", },
  /* ブロック // の中 */
  "Url": { "prefix": "url", "body": "http://example.com/*x*/" },
  "No prefix": { "body": "x" },
  "Bad": { "prefix": "b" },
}"#,
        )
        .unwrap();
        assert_eq!(s.len(), 2);
        let f = s.iter().find(|s| s.name == "Function").unwrap();
        assert_eq!(f.prefixes, ["fn", "func"]);
        assert_eq!(f.body, "fn ${1:name}() {\n\t$0\n}");
        assert_eq!(f.description.as_deref(), Some("A function"));
        let u = s.iter().find(|s| s.name == "Url").unwrap();
        assert_eq!(u.body, "http://example.com/*x*/");
        assert_eq!(skipped.len(), 2);
        assert!(parse("[1]").is_err());
    }
}
