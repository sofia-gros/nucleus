//! 言語の一覧: ファイルと言語の対応、言語ごとの名前・行コメントの印・言語サーバーの languageId。
//!
//! - 本体が持つのは、エディタ部品（gpui-kit）に色分けの文法が組み込まれている言語だけ（[`BUILTIN`]）。
//! - それ以外の言語は、言語の拡張機能（`contributes.languages`）が足す。同じ言語・拡張子なら拡張機能が勝つ。

use std::{collections::HashMap, path::Path};

/// 言語ごとの情報。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LanguageInfo {
    /// 画面に出す名前。例: `C++`
    pub title: String,
    /// 言語サーバーに渡す languageId。
    pub lsp_id: String,
    /// 行コメントの印。
    pub line_comment: Option<String>,
}

/// 本体の一覧の 1 行: (名前, 画面の名前, 拡張子, ファイル名, 行コメント, languageId（名前と違うときだけ）)。
type Row = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
    Option<&'static str>,
    Option<&'static str>,
);

/// gpui-kit に色分けの文法が組み込まれている言語。
/// `jsx` は JavaScript の文法で色分けする（言語サーバーに `javascriptreact` として渡すために名前を分ける）。
pub const BUILTIN: &[Row] = &[
    ("astro", "Astro", &["astro"], &[], None, None),
    (
        "bash",
        "Shell Script",
        &["sh", "bash", "zsh"],
        &["dockerfile", ".bashrc", ".zshrc", ".profile", ".bash_profile"],
        Some("#"),
        Some("shellscript"),
    ),
    ("c", "C", &["c", "h"], &[], Some("//"), None),
    ("cmake", "CMake", &["cmake"], &["cmakelists.txt"], Some("#"), None),
    (
        "cpp",
        "C++",
        &["cc", "cpp", "cxx", "hpp", "hh", "hxx"],
        &[],
        Some("//"),
        None,
    ),
    ("csharp", "C#", &["cs", "csx"], &[], Some("//"), None),
    ("css", "CSS", &["css", "scss"], &[], None, None),
    ("diff", "Diff", &["diff", "patch"], &[], None, None),
    ("ejs", "EJS", &["ejs"], &[], None, None),
    ("elixir", "Elixir", &["ex", "exs"], &[], Some("#"), None),
    ("erb", "ERB", &["erb"], &[], None, None),
    ("go", "Go", &["go"], &[], Some("//"), None),
    ("graphql", "GraphQL", &["graphql", "gql"], &[], Some("#"), None),
    ("html", "HTML", &["html", "htm"], &[], None, None),
    ("java", "Java", &["java"], &[], Some("//"), None),
    ("javascript", "JavaScript", &["js", "mjs", "cjs"], &[], Some("//"), None),
    (
        "jsx",
        "JavaScript JSX",
        &["jsx"],
        &[],
        Some("//"),
        Some("javascriptreact"),
    ),
    ("json", "JSON", &["json", "jsonc", "json5"], &[], Some("//"), None),
    ("kotlin", "Kotlin", &["kt", "kts"], &[], Some("//"), None),
    ("lua", "Lua", &["lua"], &[], Some("--"), None),
    (
        "make",
        "Makefile",
        &["mk", "mak"],
        &["makefile", "gnumakefile"],
        Some("#"),
        Some("makefile"),
    ),
    ("markdown", "Markdown", &["md", "markdown", "mdx"], &[], None, None),
    ("php", "PHP", &["php", "phtml"], &[], Some("//"), None),
    ("proto", "Protocol Buffers", &["proto"], &[], Some("//"), None),
    ("python", "Python", &["py", "pyi"], &[], Some("#"), None),
    (
        "ruby",
        "Ruby",
        &["rb", "rake", "gemspec"],
        &["gemfile", "rakefile"],
        Some("#"),
        None,
    ),
    ("rust", "Rust", &["rs"], &[], Some("//"), None),
    ("scala", "Scala", &["scala", "sc"], &[], Some("//"), None),
    ("sql", "SQL", &["sql"], &[], Some("--"), None),
    ("svelte", "Svelte", &["svelte"], &[], None, None),
    ("swift", "Swift", &["swift"], &[], Some("//"), None),
    ("toml", "TOML", &["toml"], &["cargo.lock"], Some("#"), None),
    (
        "tsx",
        "TypeScript JSX",
        &["tsx"],
        &[],
        Some("//"),
        Some("typescriptreact"),
    ),
    ("typescript", "TypeScript", &["ts", "mts", "cts"], &[], Some("//"), None),
    ("yaml", "YAML", &["yml", "yaml"], &[], Some("#"), None),
    ("zig", "Zig", &["zig", "zon"], &[], Some("//"), None),
];

/// 文法を借りる言語（言語名 → 文法を持つ言語名）。
pub const ALIASES: &[(&str, &str)] = &[("jsx", "javascript")];

/// ファイルと言語の対応と言語ごとの情報（gpui の Global）。
#[derive(Clone, Debug, Default)]
pub struct LanguageOverrides {
    /// 拡張子（小文字。`d.ts` のように `.` を含むものも）→ 言語名。
    pub by_extension: HashMap<String, String>,
    /// ファイル名（小文字）→ 言語名。
    pub by_file_name: HashMap<String, String>,
    /// 言語名 → 情報。
    pub languages: HashMap<String, LanguageInfo>,
}

impl gpui_kit::Global for LanguageOverrides {}

/// 言語の無いファイル。
pub const PLAIN_TEXT: &str = "text";

impl LanguageOverrides {
    /// 本体の一覧（[`BUILTIN`]）だけのもの。
    pub fn builtin() -> Self {
        let mut o = Self::default();
        for (name, title, exts, files, comment, lsp_id) in BUILTIN {
            o.add(
                name,
                LanguageInfo {
                    title: title.to_string(),
                    lsp_id: lsp_id.unwrap_or(name).to_string(),
                    line_comment: comment.map(str::to_string),
                },
                exts.iter().copied(),
                files.iter().copied(),
            );
        }
        o
    }

    /// 言語を足す（同じ言語・拡張子・ファイル名は上書き）。
    pub fn add<'a>(
        &mut self,
        name: &str,
        info: LanguageInfo,
        extensions: impl IntoIterator<Item = &'a str>,
        file_names: impl IntoIterator<Item = &'a str>,
    ) {
        for x in extensions {
            self.by_extension.insert(x.to_lowercase(), name.to_string());
        }
        for f in file_names {
            self.by_file_name.insert(f.to_lowercase(), name.to_string());
        }
        self.languages.insert(name.to_string(), info);
    }

    /// ファイルの言語名（ファイル名 → いちばん長い拡張子）。
    pub fn language_for(&self, path: &Path) -> Option<&str> {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
        if let Some(l) = self.by_file_name.get(&name) {
            return Some(l);
        }
        // `a.d.ts` は `d.ts`、次に `ts`（先頭の `.` だけの名前（`.env`）は拡張子にしない）。
        let mut rest = name.strip_prefix('.').unwrap_or(&name);
        while let Some((_, ext)) = rest.split_once('.') {
            if let Some(l) = self.by_extension.get(ext) {
                return Some(l);
            }
            rest = ext;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_languages_from_the_builtin_list_and_extensions() {
        let mut o = LanguageOverrides::builtin();
        assert_eq!(o.language_for(Path::new("src/main.RS")), Some("rust"));
        assert_eq!(o.language_for(Path::new("Cargo.lock")), Some("toml"));
        assert_eq!(o.language_for(Path::new("Dockerfile")), Some("bash"));
        assert_eq!(o.language_for(Path::new("a/index.ts")), Some("typescript"));
        assert_eq!(o.language_for(Path::new("App.jsx")), Some("jsx"));
        assert_eq!(o.language_for(Path::new("LICENSE")), None);
        assert_eq!(o.language_for(Path::new(".env")), None);
        assert_eq!(o.languages["cpp"].title, "C++");
        assert_eq!(o.languages["tsx"].lsp_id, "typescriptreact");
        assert_eq!(o.languages["rust"].line_comment.as_deref(), Some("//"));
        // 拡張機能の言語（本体に無いもの・いちばん長い拡張子）。
        o.add("dts", LanguageInfo::default(), ["d.ts"], []);
        o.add("dotenv", LanguageInfo::default(), ["env"], [".env"]);
        assert_eq!(o.language_for(Path::new("a/index.d.ts")), Some("dts"));
        assert_eq!(o.language_for(Path::new(".env")), Some("dotenv"));
        assert_eq!(o.language_for(Path::new("a.env")), Some("dotenv"));
    }
}
