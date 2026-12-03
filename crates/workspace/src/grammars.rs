//! 拡張機能の色分けの文法（tree-sitter の文法を WASM にしたもの）を、色分けの一覧に登録する。
//!
//! 文法の WASM は最初に使うときに一度だけコンパイルし、その `Language` を使い回す。
//! 構文解析のたびに新しい `WasmStore`（文法を動かす場所）を作ってパーサーに渡す。

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
};

use extension_host::loader::Grammar;
use gpui_kit::component::highlighter::{LanguageConfig, LanguageRegistry};

static ENGINE: LazyLock<tree_sitter::wasmtime::Engine> = LazyLock::new(tree_sitter::wasmtime::Engine::default);

/// 登録した文法（言語名 → WASM の中身）。同じものを登録し直さない。
static REGISTERED: LazyLock<Mutex<HashMap<String, Arc<[u8]>>>> = LazyLock::new(Default::default);

/// 有効な拡張機能の文法を登録する（拡張機能が変わるたびに呼ぶ）。
pub fn register(grammars: &[Grammar]) {
    let registry = LanguageRegistry::singleton();
    let mut done = REGISTERED.lock().unwrap();
    for g in grammars {
        if done.get(&g.language).is_some_and(|w| Arc::ptr_eq(w, &g.wasm)) {
            continue;
        }
        let injections = g.injection_languages.iter().map(|l| l.clone().into()).collect();
        let mut config = LanguageConfig::plain(&g.language);
        config.injection_languages = injections;
        config.highlights = g.highlights.clone().into();
        config.injections = g.injections.clone().into();
        config.locals = g.locals.clone().into();
        registry.register(&g.language, &config);
        let compiled: Arc<Mutex<Option<tree_sitter::Language>>> = Arc::default();
        let (name, wasm) = (g.name.clone(), g.wasm.clone());
        registry.register_parser_factory(
            &g.language,
            Arc::new(move || {
                let language = {
                    let mut slot = compiled.lock().unwrap();
                    match &*slot {
                        Some(l) => l.clone(),
                        None => {
                            let mut store = tree_sitter::WasmStore::new(&ENGINE)
                                .map_err(|e| anyhow::anyhow!("WASM の文法を動かせない: {e:?}"))?;
                            let l = store
                                .load_language(&name, &wasm)
                                .map_err(|e| anyhow::anyhow!("文法 `{name}` を読めない: {e:?}"))?;
                            *slot = Some(l.clone());
                            l
                        }
                    }
                };
                let store = tree_sitter::WasmStore::new(&ENGINE)
                    .map_err(|e| anyhow::anyhow!("WASM の文法を動かせない: {e:?}"))?;
                let mut parser = tree_sitter::Parser::new();
                parser
                    .set_wasm_store(store)
                    .map_err(|e| anyhow::anyhow!("WASM の文法を動かせない: {e:?}"))?;
                Ok((parser, language))
            }),
        );
        done.insert(g.language.clone(), g.wasm.clone());
    }
}

#[cfg(test)]
mod tests {
    use extension_host::loader::{Source, load};

    fn read_all(root: &std::path::Path, dir: &std::path::Path, out: &mut std::collections::HashMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                read_all(root, &p, out);
            } else {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }

    /// extensions-src/lang-* の文法がすべて読め、問い合わせがその文法に合っていること。
    #[test]
    fn language_extension_grammars_load_and_their_queries_compile() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions-src");
        let mut seen = 0;
        for entry in std::fs::read_dir(&root).unwrap() {
            let dir = entry.unwrap().path();
            if !dir.file_name().unwrap().to_string_lossy().starts_with("lang-") {
                continue;
            }
            // 画面の側と同じく、ファイルの中身で渡す。
            let mut files = std::collections::HashMap::new();
            read_all(&dir, &dir, &mut files);
            let source = Source::Files {
                files,
                builtin: false,
                dir: None,
            };
            let ext = load(source).unwrap_or_else(|e| panic!("{}: {e:?}", dir.display()));
            assert!(ext.warnings.is_empty(), "{}: {:?}", dir.display(), ext.warnings);
            for g in &ext.grammars {
                let mut store = tree_sitter::WasmStore::new(&super::ENGINE).unwrap();
                let language = store
                    .load_language(&g.name, &g.wasm)
                    .unwrap_or_else(|e| panic!("{}: {e:?}", g.language));
                let mut parser = tree_sitter::Parser::new();
                parser.set_wasm_store(store).unwrap();
                parser.set_language(&language).unwrap();
                assert!(parser.parse("x", None).is_some(), "{}", g.language);
                assert!(!g.highlights.is_empty(), "{}: highlights.scm が無い", g.language);
                for (file, q) in [
                    ("highlights", &g.highlights),
                    ("injections", &g.injections),
                    ("locals", &g.locals),
                ] {
                    if let Err(e) = tree_sitter::Query::new(&language, q) {
                        panic!("{}/{file}.scm: {e}", g.language);
                    }
                }
                seen += 1;
            }
        }
        assert!(seen >= 30, "found {seen}");
    }
}
