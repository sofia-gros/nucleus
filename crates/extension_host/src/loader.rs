//! Extension を探して読み込む（バックグラウンドで呼ぶ）。組み込みはアプリに埋め込み、ユーザーのものはフォルダから読む。
//!
//! 探してファイルを読むのはホスト（native）。画面側は、ホストが送ってきたファイル（[`Source::Files`]）から
//! 同じ [`load`] で読む。

#[cfg(feature = "native")]
use std::path::Path;
use std::{borrow::Cow, collections::HashMap, path::PathBuf};

use crate::manifest::Manifest;

/// アプリに埋め込む組み込み Extension（リポジトリの `extensions/`）。
#[cfg(feature = "native")]
#[derive(rust_embed::RustEmbed)]
#[folder = "../../extensions"]
struct Builtin;

/// Extension のファイルの読み先。
pub enum Source {
    #[cfg(feature = "native")]
    Builtin(String),
    #[cfg(feature = "native")]
    Dir(PathBuf),
    /// ホストから届いたファイル（相対パス → 中身）。`builtin` と、ユーザーのものならそのフォルダ。
    Files {
        files: HashMap<String, Vec<u8>>,
        builtin: bool,
        dir: Option<PathBuf>,
    },
}

impl Source {
    fn read(&self, rel: &str) -> Result<Cow<'static, [u8]>, String> {
        let rel = rel.trim_start_matches("./");
        if rel.split('/').any(|p| p == "..") {
            return Err(format!("`{rel}` は Extension の外を指している"));
        }
        match self {
            #[cfg(feature = "native")]
            Source::Builtin(dir) => Builtin::get(&format!("{dir}/{rel}"))
                .map(|f| f.data)
                .ok_or_else(|| format!("`{rel}` がない")),
            #[cfg(feature = "native")]
            Source::Dir(dir) => std::fs::read(dir.join(rel))
                .map(Cow::Owned)
                .map_err(|e| format!("`{rel}`: {e}")),
            Source::Files { files, .. } => files
                .get(rel)
                .map(|b| Cow::Owned(b.clone()))
                .ok_or_else(|| format!("`{rel}` がない")),
        }
    }

    /// `dir` 直下のファイル名。
    fn list(&self, dir: &str) -> Vec<String> {
        let dir = dir.trim_end_matches('/').trim_start_matches("./");
        match self {
            #[cfg(feature = "native")]
            Source::Builtin(root) => {
                let prefix = format!("{root}/{dir}/");
                Builtin::iter()
                    .filter_map(|p| p.strip_prefix(&prefix).map(str::to_string))
                    .filter(|p| !p.contains('/'))
                    .collect()
            }
            #[cfg(feature = "native")]
            Source::Dir(root) => std::fs::read_dir(root.join(dir))
                .map(|it| {
                    it.flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default(),
            Source::Files { files, .. } => {
                let prefix = format!("{dir}/");
                files
                    .keys()
                    .filter_map(|p| p.strip_prefix(&prefix))
                    .filter(|p| !p.contains('/'))
                    .map(str::to_string)
                    .collect()
            }
        }
    }
}

/// 読み込んだ Extension（データ系の中身まで読んだもの）。
#[derive(Debug)]
pub struct LoadedExtension {
    pub manifest: Manifest,
    pub builtin: bool,
    pub dir: Option<PathBuf>,
    pub themes: Vec<theme::ThemeFile>,
    pub icon_themes: Vec<crate::icon_theme::IconTheme>,
    /// syntax テーマ（色分けの色だけ）。
    pub syntax_themes: Vec<theme::SyntaxTheme>,
    /// 色分けの文法（WASM と問い合わせ）。
    pub grammars: Vec<Grammar>,
    pub messages: Vec<i18n::Messages>,
    /// スニペット（言語名と、そのスニペット）。
    pub snippets: Vec<(String, Vec<crate::snippets::Snippet>)>,
    /// `main` の WASM（Component）。段階3で起動する。
    pub wasm: Option<std::sync::Arc<[u8]>>,
    /// 読み込めなかった部分（Extension 自体は有効なまま）。
    pub warnings: Vec<String>,
    /// 組み込みのものの、埋め込んだフォルダの名前（ホストが画面へ送るファイルを読み直すため）。
    pub builtin_dir: Option<String>,
}

/// 拡張機能の言語の文法（`contributes.languages` の `grammar`）。
#[derive(Clone, Debug)]
pub struct Grammar {
    /// エディタの言語名。
    pub language: String,
    /// 文法の名前（WASM が出している `tree_sitter_<名前>`）。
    pub name: String,
    pub wasm: std::sync::Arc<[u8]>,
    pub highlights: String,
    pub injections: String,
    pub locals: String,
    pub injection_languages: Vec<String>,
}

/// 文法の問い合わせのファイル。
const QUERY_FILES: [&str; 3] = ["highlights.scm", "injections.scm", "locals.scm"];

/// 読み込みに失敗した Extension。
#[derive(Debug)]
pub struct FailedExtension {
    pub location: String,
    pub errors: Vec<String>,
}

#[cfg(feature = "native")]
pub fn user_extensions_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("nucleus").join("extensions"))
}

/// すべての Extension を探して読む。同じ ID ならユーザーのものを優先する。
#[cfg(feature = "native")]
pub fn discover(user_dir: Option<&Path>) -> (Vec<LoadedExtension>, Vec<FailedExtension>) {
    let mut loaded: Vec<LoadedExtension> = Vec::new();
    let mut failed = Vec::new();
    let mut builtin_dirs: Vec<String> = Builtin::iter()
        .filter_map(|p| p.strip_suffix("/extension.yaml").map(str::to_string))
        .filter(|p| !p.contains('/'))
        .collect();
    builtin_dirs.sort();
    for dir in builtin_dirs {
        match load(Source::Builtin(dir.clone())) {
            Ok(e) => loaded.push(e),
            Err(errors) => failed.push(FailedExtension {
                location: format!("builtin:{dir}"),
                errors,
            }),
        }
    }
    if let Some(user_dir) = user_dir
        && let Ok(entries) = std::fs::read_dir(user_dir)
    {
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join("extension.yaml").is_file())
            .collect();
        dirs.sort();
        for dir in dirs {
            match load(Source::Dir(dir.clone())) {
                Ok(e) => {
                    if let Some(pos) = loaded.iter().position(|l| l.manifest.id == e.manifest.id) {
                        log::info!("Extension `{}` はユーザーのものを使う", e.manifest.id);
                        loaded.remove(pos);
                    }
                    loaded.push(e);
                }
                Err(errors) => failed.push(FailedExtension {
                    location: dir.display().to_string(),
                    errors,
                }),
            }
        }
    }
    (loaded, failed)
}

pub fn load(source: Source) -> Result<LoadedExtension, Vec<String>> {
    let bytes = source.read("extension.yaml").map_err(|e| vec![e])?;
    let text =
        String::from_utf8(bytes.into_owned()).map_err(|_| vec!["extension.yaml が UTF-8 ではない".to_string()])?;
    let manifest = Manifest::from_yaml(&text).map_err(|e| vec![format!("extension.yaml: {e}")])?;
    let errors = manifest.validate();
    if !errors.is_empty() {
        return Err(errors);
    }
    crate::manifest::check_nucleus(manifest.nucleus.as_deref()).map_err(|e| vec![e])?;
    let mut warnings = Vec::new();

    let mut themes = Vec::new();
    for rel in &manifest.themes {
        match source.read(rel).and_then(|b| {
            theme::ThemeFile::from_json(&String::from_utf8_lossy(&b)).map_err(|e| format!("`{rel}`: {e}"))
        }) {
            Ok(t) => themes.push(t),
            Err(e) => warnings.push(e),
        }
    }

    let mut syntax_themes = Vec::new();
    for rel in &manifest.syntax_themes {
        match source.read(rel).and_then(|b| {
            theme::SyntaxTheme::from_json(&String::from_utf8_lossy(&b)).map_err(|e| format!("`{rel}`: {e}"))
        }) {
            Ok((t, w)) => {
                warnings.extend(w.into_iter().map(|w| format!("`{rel}`: {w}")));
                syntax_themes.push(t);
            }
            Err(e) => warnings.push(e),
        }
    }

    let mut icon_themes = Vec::new();
    for rel in &manifest.icon_themes {
        // SVG はアイコンテーマのファイルからの相対パス。
        let base = rel.rsplit_once('/').map(|(d, _)| format!("{d}/")).unwrap_or_default();
        let loaded = source.read(rel).and_then(|b| {
            crate::icon_theme::IconTheme::load(&String::from_utf8_lossy(&b), |p| {
                source.read(&format!("{base}{p}")).map(|b| b.into_owned())
            })
            .map_err(|e| format!("`{rel}`: {e}"))
        });
        match loaded {
            Ok((t, w)) => {
                warnings.extend(w.into_iter().map(|w| format!("`{rel}`: {w}")));
                icon_themes.push(t);
            }
            Err(e) => warnings.push(e),
        }
    }

    let mut messages = Vec::new();
    if let Some(dir) = &manifest.l10n {
        let pack = manifest.locale.as_ref();
        for file in source.list(dir) {
            let Some(stem) = file.strip_suffix(".ftl") else {
                continue;
            };
            // 言語パックは `l10n/<対象>.ftl`（言語は locale.language）。自分の文言は `l10n/<言語>.ftl`。
            let (lang, kind) = match pack {
                Some(p) => (p.language.as_str(), i18n::SourceKind::Pack),
                None => (stem, i18n::SourceKind::Own),
            };
            let Ok(lang) = lang.parse() else {
                warnings.push(format!("`{file}`: 言語タグ `{lang}` が読めない"));
                continue;
            };
            match source.read(&format!("{dir}/{file}")) {
                Ok(b) => messages.push(i18n::Messages {
                    lang,
                    origin: manifest.id.clone(),
                    kind,
                    ftl: String::from_utf8_lossy(&b).into_owned(),
                }),
                Err(e) => warnings.push(e),
            }
        }
    }

    let mut snippets = Vec::new();
    for c in &manifest.contributes.snippets {
        match source.read(&c.path).and_then(|b| {
            crate::snippets::parse(&String::from_utf8_lossy(&b)).map_err(|e| format!("`{}`: {e}", c.path))
        }) {
            Ok((list, skipped)) => {
                warnings.extend(skipped.into_iter().map(|w| format!("`{}`: {w}", c.path)));
                snippets.push((c.language.clone(), list));
            }
            Err(e) => warnings.push(e),
        }
    }

    let mut grammars = Vec::new();
    for l in &manifest.contributes.languages {
        let (Some(path), Some(name)) = (&l.grammar, l.grammar_name()) else {
            continue;
        };
        let wasm = match source.read(path) {
            Ok(b) => std::sync::Arc::from(b.into_owned()),
            Err(e) => {
                warnings.push(e);
                continue;
            }
        };
        let dir = l.queries.as_deref().unwrap_or("").trim_end_matches('/');
        let query = |file: &str| {
            source
                .read(&format!("{dir}/{file}"))
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default()
        };
        grammars.push(Grammar {
            language: l.name.clone(),
            name: name.to_string(),
            wasm,
            highlights: query(QUERY_FILES[0]),
            injections: query(QUERY_FILES[1]),
            locals: query(QUERY_FILES[2]),
            injection_languages: l.injection_languages.clone(),
        });
    }

    let mut wasm = None;
    // 画面側（ホストから届いたファイル）には WASM はない（動かすのはホスト）。
    let has_wasm = !matches!(source, Source::Files { .. });
    if let Some(main) = manifest.main.as_ref().filter(|_| has_wasm) {
        match source.read(main) {
            Ok(b) => wasm = Some(std::sync::Arc::from(b.into_owned())),
            Err(e) => warnings.push(e),
        }
    }

    let builtin_dir = match &source {
        #[cfg(feature = "native")]
        Source::Builtin(d) => Some(d.clone()),
        _ => None,
    };
    let (builtin, dir) = match source {
        #[cfg(feature = "native")]
        Source::Builtin(_) => (true, None),
        #[cfg(feature = "native")]
        Source::Dir(d) => (false, Some(d)),
        Source::Files { builtin, dir, .. } => (builtin, dir),
    };
    Ok(LoadedExtension {
        manifest,
        builtin,
        dir,
        themes,
        icon_themes,
        syntax_themes,
        grammars,
        messages,
        snippets,
        wasm,
        warnings,
        builtin_dir,
    })
}

/// 画面へ送るファイル（extension.yaml、テーマ、文言。WASM は送らない）。
pub fn package_files(e: &LoadedExtension, source: &Source) -> Vec<(String, Vec<u8>)> {
    let mut rels = vec!["extension.yaml".to_string()];
    rels.extend(e.manifest.themes.iter().cloned());
    rels.extend(e.manifest.syntax_themes.iter().cloned());
    rels.extend(e.manifest.contributes.snippets.iter().map(|s| s.path.clone()));
    // 文法は画面の側で使う（色分けは画面がする）。
    for l in &e.manifest.contributes.languages {
        rels.extend(l.grammar.clone());
        if let Some(dir) = &l.queries {
            let dir = dir.trim_end_matches('/');
            rels.extend(QUERY_FILES.iter().map(|f| format!("{dir}/{f}")));
        }
    }
    for rel in &e.manifest.icon_themes {
        let base = rel.rsplit_once('/').map(|(d, _)| format!("{d}/")).unwrap_or_default();
        if let Ok(b) = source.read(rel) {
            let svgs = crate::icon_theme::IconTheme::files(&String::from_utf8_lossy(&b));
            rels.extend(svgs.into_iter().map(|p| format!("{base}{p}")));
        }
        rels.push(rel.clone());
    }
    if let Some(dir) = &e.manifest.l10n {
        let dir = dir.trim_end_matches('/').trim_start_matches("./").to_string();
        rels.extend(source.list(&dir).into_iter().map(|f| format!("{dir}/{f}")));
    }
    rels.into_iter()
        .filter_map(|rel| {
            let key = rel.trim_start_matches("./").to_string();
            source.read(&rel).ok().map(|b| (key, b.into_owned()))
        })
        .collect()
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn builtin_extensions_load() {
        let (loaded, failed) = discover(None);
        assert!(failed.is_empty(), "{failed:?}");
        // 組み込みは、なくてはならないもの（Git・画像ビューア・Word Tools）だけ。ほかは一覧から入れる。
        let mut ids: Vec<_> = loaded
            .iter()
            .filter(|e| e.builtin)
            .map(|e| e.manifest.id.as_str())
            .collect();
        ids.sort();
        assert_eq!(ids, ["nucleus.git", "nucleus.image-viewer", "nucleus.word-tools"]);
    }

    #[test]
    fn mod_tools_package_loads() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions-src/mod-tools/package");
        let ext = load(Source::Dir(dir)).expect("mod tools loads");
        assert_eq!(ext.manifest.id, "nucleus.mod-tools");
        assert!(ext.warnings.is_empty(), "{:?}", ext.warnings);
        assert!(ext.manifest.contributes.completions[0].matches("sunrise-mod.toml"));
        assert_eq!(ext.manifest.contributes.welcome[0].command, "mod-tools.new");
    }

    #[test]
    fn theme_extensions_load_from_a_folder() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions-src/theme-nord");
        let nord = load(Source::Dir(dir)).expect("nord loads");
        assert_eq!(nord.themes[0].name, "Nord");
        assert!(nord.warnings.is_empty(), "{:?}", nord.warnings);
        // 暗い・明るいの 2 つずつを持つテーマ。
        for (folder, names) in [
            ("theme-github", ["GitHub Dark", "GitHub Light"]),
            ("theme-vscode", ["VS Code Dark", "VS Code Light"]),
            ("theme-discord", ["Discord Dark", "Discord Light"]),
            ("theme-jetbrains", ["JetBrains Dark", "JetBrains Light"]),
        ] {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../extensions-src")
                .join(folder);
            let ext = load(Source::Dir(dir)).unwrap_or_else(|e| panic!("{folder}: {e:?}"));
            assert!(ext.warnings.is_empty(), "{folder}: {:?}", ext.warnings);
            let got: Vec<String> = ext.themes.iter().map(|t| t.name.to_string()).collect();
            assert_eq!(got, names);
            // 同じ名前の syntax テーマ（色分けの色だけ）も持つ。
            let got: Vec<String> = ext.syntax_themes.iter().map(|t| t.name.clone()).collect();
            assert_eq!(got, names);
            assert!(ext.syntax_themes.iter().all(|t| t.syntax.len() >= 20), "{folder}");
        }
        assert_eq!(nord.syntax_themes[0].name, "Nord");
    }

    #[test]
    fn icon_theme_extensions_load_from_a_folder() {
        let load_dir = |folder: &str| {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../extensions-src")
                .join(folder);
            let ext = load(Source::Dir(dir)).unwrap_or_else(|e| panic!("{folder}: {e:?}"));
            assert!(ext.warnings.is_empty(), "{folder}: {:?}", ext.warnings);
            assert_eq!(ext.icon_themes.len(), 1, "{folder}");
            ext
        };
        let icon = |t: &crate::icon_theme::IconTheme, name: &str, light: bool| t.file(name, light).unwrap().key;

        let material = load_dir("icons-material");
        let t = &material.icon_themes[0];
        assert_eq!(t.name, "Material Icons");
        assert!(icon(t, "main.rs", false).ends_with("icons/rust.svg"));
        assert!(icon(t, "package.json", false).ends_with("icons/nodejs.svg"));
        assert!(icon(t, "no-such.thing", false).ends_with("icons/file.svg"));
        // 明るいテーマだけ差し替えるもの。
        assert!(icon(t, "a.toml", true).ends_with("icons/toml_light.svg"));
        assert!(
            t.folder("src", false, false)
                .unwrap()
                .key
                .ends_with("icons/folder-src.svg")
        );
        assert!(
            t.folder("src", true, false)
                .unwrap()
                .key
                .ends_with("icons/folder-src-open.svg")
        );

        let jetbrains = load_dir("icons-jetbrains");
        let t = &jetbrains.icon_themes[0];
        assert_eq!(t.name, "JetBrains Icons");
        assert!(icon(t, "Main.kt", false).ends_with("icons/kotlin.svg"));
        assert!(icon(t, "Main.kt", true).ends_with("icons/kotlin_light.svg"));
        assert!(icon(t, "style.css", true).ends_with("icons/css.svg"));
        assert!(icon(t, "main.rs", false).ends_with("icons/file.svg"));
        assert!(
            t.folder("tests", false, false)
                .unwrap()
                .key
                .ends_with("icons/folder-test.svg")
        );
        assert!(
            t.folder("anything", true, false)
                .unwrap()
                .key
                .ends_with("icons/folder.svg")
        );
    }

    #[test]
    fn user_language_packs_and_overrides_load_from_disk() {
        let d = tempfile::tempdir().unwrap();
        let ext = d.path().join("es");
        fs::create_dir_all(ext.join("l10n")).unwrap();
        fs::write(
            ext.join("extension.yaml"),
            "id: someone.locale-es\nname: Español\nversion: 0.1.0\npublisher: someone\npermissions: { locale: [pack] }\nl10n: l10n\nlocale: { language: es, label: Español, translates: [core] }\n",
        )
        .unwrap();
        fs::write(ext.join("l10n/core.ftl"), "core-menu-file = Archivo\n").unwrap();
        let broken = d.path().join("broken");
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join("extension.yaml"), "id: Bad\n").unwrap();

        let (loaded, failed) = discover(Some(d.path()));
        let es = loaded.iter().find(|e| e.manifest.id == "someone.locale-es").unwrap();
        assert_eq!(es.messages.len(), 1);
        assert_eq!(es.messages[0].lang.to_string(), "es");
        assert_eq!(es.messages[0].kind, i18n::SourceKind::Pack);
        assert_eq!(failed.len(), 1);
    }

    #[test]
    fn paths_cannot_escape_the_extension() {
        let d = tempfile::tempdir().unwrap();
        fs::write(
            d.path().join("extension.yaml"),
            "id: a.b\nname: B\nversion: 1.0.0\npublisher: a\npermissions: { theme: [colors] }\nthemes: [../../etc/passwd]\n",
        )
        .unwrap();
        let e = load(Source::Dir(d.path().to_path_buf())).unwrap();
        assert!(e.themes.is_empty());
        assert!(e.warnings[0].contains("外"));
    }
}
