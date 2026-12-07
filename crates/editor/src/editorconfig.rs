//! EditorConfig（`.editorconfig`）: ファイルのあるフォルダから上へ `.editorconfig` を探し、
//! そのファイルに合う節の値を、設定より優先して使う（https://editorconfig.org）。
//!
//! 使う値: `indent_style`・`indent_size`・`tab_width`・`end_of_line`・`trim_trailing_whitespace`・
//! `insert_final_newline`。ほかの値（`charset`・`max_line_length` など）は読み飛ばす。

use std::path::{Path, PathBuf};

use globset::GlobBuilder;

/// 1 つのファイルに当てる値（書かれていないものは None）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorConfig {
    /// インデントにタブ文字を使うか（`indent_style`）。
    pub hard_tabs: Option<bool>,
    /// インデントの幅（`indent_size`。`tab` なら `tab_width`）。
    pub indent_size: Option<usize>,
    pub end_of_line: Option<crate::LineEnding>,
    pub trim_trailing_whitespace: Option<bool>,
    pub insert_final_newline: Option<bool>,
}

impl EditorConfig {
    pub fn is_empty(&self) -> bool {
        *self == EditorConfig::default()
    }
}

/// 読んだ 1 つの `.editorconfig`。
#[derive(Debug, Default)]
pub(crate) struct ConfigFile {
    pub root: bool,
    /// 節（glob と、キーと値。キーは小文字）。
    pub sections: Vec<(String, Vec<(String, String)>)>,
}

pub(crate) fn parse(text: &str) -> ConfigFile {
    let mut file = ConfigFile::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            if let Some(glob) = rest.strip_suffix(']') {
                file.sections.push((glob.to_string(), Vec::new()));
            }
            continue;
        }
        let Some((key, value)) = line.split_once(['=', ':']) else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim().to_string();
        match file.sections.last_mut() {
            Some((_, pairs)) => pairs.push((key, value)),
            // 節より前の `root = true` だけを見る。
            None if key == "root" => file.root = value.eq_ignore_ascii_case("true"),
            None => {}
        }
    }
    file
}

/// 節の glob が、`.editorconfig` のフォルダからの相対パス（`/` 区切り）に合うか。
pub(crate) fn section_matches(glob: &str, relative: &str) -> bool {
    // `/` を含まない glob は、どの深さのファイル名にも合う。
    let pattern = match glob.strip_prefix('/') {
        Some(rest) => rest.to_string(),
        None if glob.contains('/') => glob.to_string(),
        None => format!("**/{glob}"),
    };
    let Ok(glob) = GlobBuilder::new(&expand_ranges(&recursive_stars(&pattern)))
        .literal_separator(true)
        .backslash_escape(true)
        .build()
    else {
        return false;
    };
    let matcher = glob.compile_matcher();
    // `**/x` は先頭のフォルダが無いもの（`x`）にも合わせる。
    matcher.is_match(relative) || pattern.starts_with("**/") && matcher.is_match(format!("/{relative}"))
}

/// EditorConfig の `**` は `/` もまたぐ。globset では `/` に挟まれた `**` だけがそうなので、
/// `lib/**.js` を `lib/**/*.js` のように書き直す。
fn recursive_stars(pattern: &str) -> String {
    let b = pattern.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if pattern[i..].starts_with("**") {
            let before = i == 0 || b[i - 1] == b'/';
            let after = i + 2 == b.len() || b[i + 2] == b'/';
            if !before {
                out.push_str("*/");
            }
            out.push_str("**");
            if !after {
                out.push_str("/*");
            }
            i += 2;
        } else {
            let c = pattern[i..].chars().next().unwrap_or_default();
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

/// `{1..3}` を `{1,2,3}` にする（globset は数の範囲を知らない）。
fn expand_ranges(pattern: &str) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let inner = &after[..close];
        let range = inner
            .split_once("..")
            .and_then(|(a, b)| Some((a.parse::<i64>().ok()?, b.parse::<i64>().ok()?)));
        match range {
            Some((a, b)) if (b - a).abs() <= 1000 => {
                let (lo, hi) = (a.min(b), a.max(b));
                let items: Vec<String> = (lo..=hi).map(|n| n.to_string()).collect();
                out.push('{');
                out.push_str(&items.join(","));
                out.push('}');
            }
            _ => {
                out.push('{');
                out.push_str(inner);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// `path` から上のフォルダの `.editorconfig` の場所（近いものから。`root = true` までは読んでみないとわからない）。
pub(crate) fn candidates(path: &Path) -> Vec<PathBuf> {
    path.ancestors().skip(1).map(|dir| dir.join(".editorconfig")).collect()
}

/// 読んだファイル（近いものから順に、そのフォルダと中身）から、`path` に当てる値を決める。
/// 遠いものから順に重ね、近いもの・後に書かれた節ほど優先する。
pub(crate) fn resolve(path: &Path, files: &[(PathBuf, ConfigFile)]) -> EditorConfig {
    let mut props: Vec<(String, String)> = Vec::new();
    for (dir, file) in files.iter().rev() {
        let Ok(relative) = path.strip_prefix(dir) else { continue };
        let relative = relative.to_string_lossy().replace('\\', "/");
        for (glob, pairs) in &file.sections {
            if section_matches(glob, &relative) {
                props.extend(pairs.iter().cloned());
            }
        }
    }
    let get = |key: &str| {
        props
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.to_ascii_lowercase())
            // `unset` は値を消す。
            .filter(|v| v != "unset")
    };
    let flag = |key: &str| {
        get(key).and_then(|v| match v.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        })
    };
    let hard_tabs = get("indent_style").and_then(|v| match v.as_str() {
        "tab" => Some(true),
        "space" => Some(false),
        _ => None,
    });
    let tab_width = get("tab_width").and_then(|v| v.parse::<usize>().ok());
    // エディタの幅は 1 つなので、タブでインデントするときはタブの見た目の幅（tab_width）を優先する。
    let indent_size = match get("indent_size").as_deref() {
        _ if hard_tabs == Some(true) && tab_width.is_some() => tab_width,
        Some("tab") => tab_width,
        Some(v) => v.parse::<usize>().ok(),
        None => None,
    }
    .filter(|n| (1..=16).contains(n));
    let end_of_line = get("end_of_line").and_then(|v| match v.as_str() {
        "lf" => Some(crate::LineEnding::Lf),
        "crlf" => Some(crate::LineEnding::Crlf),
        _ => None,
    });
    EditorConfig {
        hard_tabs,
        indent_size,
        end_of_line,
        trim_trailing_whitespace: flag("trim_trailing_whitespace"),
        insert_final_newline: flag("insert_final_newline"),
    }
}

/// `path` に当てる値を、ホストから `.editorconfig` を読んで決める（`root = true` で止まる）。
pub async fn load(client: remote::Client, path: PathBuf) -> EditorConfig {
    let mut files: Vec<(PathBuf, ConfigFile)> = Vec::new();
    for candidate in candidates(&path) {
        let Ok(bytes) = client.read_file(&candidate, 256 * 1024).await else {
            continue;
        };
        let file = parse(&String::from_utf8_lossy(&bytes));
        let root = file.root;
        let dir = candidate.parent().map(Path::to_path_buf).unwrap_or_default();
        files.push((dir, file));
        if root {
            break;
        }
    }
    resolve(&path, &files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_sections_like_editorconfig() {
        assert!(section_matches("*", "a.rs"));
        assert!(section_matches("*", "src/deep/a.rs"));
        assert!(section_matches("*.{js,ts}", "web/app.ts"));
        assert!(!section_matches("*.{js,ts}", "web/app.rs"));
        assert!(section_matches("Makefile", "sub/Makefile"));
        assert!(section_matches("src/*.rs", "src/main.rs"));
        assert!(!section_matches("src/*.rs", "src/a/main.rs"));
        assert!(section_matches("/lib/**.js", "lib/a/b.js"));
        assert!(section_matches("file{1..3}.txt", "file2.txt"));
        assert!(!section_matches("file{1..3}.txt", "file4.txt"));
    }

    #[test]
    fn resolves_nearest_and_latest_values() {
        let root = parse(
            "root = true\n[*]\nindent_style = space\nindent_size = 4\nend_of_line = lf\n\
             [*.go]\nindent_style = tab\ntab_width = 8\n[Makefile]\nindent_style = tab\n",
        );
        let sub = parse("[*.rs]\nindent_size = 2\ninsert_final_newline = true\ntrim_trailing_whitespace = unset\n");
        let files = vec![(PathBuf::from("/p/sub"), sub), (PathBuf::from("/p"), root)];
        let rs = resolve(Path::new("/p/sub/a.rs"), &files);
        assert_eq!(rs.hard_tabs, Some(false));
        assert_eq!(rs.indent_size, Some(2));
        assert_eq!(rs.end_of_line, Some(crate::LineEnding::Lf));
        assert_eq!(rs.insert_final_newline, Some(true));
        assert_eq!(rs.trim_trailing_whitespace, None);
        let go = resolve(Path::new("/p/main.go"), &files);
        assert_eq!((go.hard_tabs, go.indent_size), (Some(true), Some(8)));
        let make = resolve(Path::new("/p/Makefile"), &files);
        assert_eq!((make.hard_tabs, make.indent_size), (Some(true), Some(4)));
        assert!(resolve(Path::new("/q/x.rs"), &files).is_empty());
    }
}
