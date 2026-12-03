//! gpui-kit に入っていない文法（PowerShell・ini）を、起動のときに色分けの一覧へ登録する。
//! 色の決まり（`queries/*/highlights.scm`）は、それぞれの文法のクレートのもの（MIT）を写したもの。

use gpui_kit::component::highlighter::{LanguageConfig, LanguageRegistry};

pub fn register() {
    let registry = LanguageRegistry::singleton();
    let add = |name: &str, language: tree_sitter_language::LanguageFn, highlights: &str| {
        registry.register(
            name,
            &LanguageConfig::new(name, tree_sitter::Language::new(language), vec![], highlights, "", ""),
        );
    };
    add(
        "powershell",
        tree_sitter_powershell::LANGUAGE,
        include_str!("../queries/powershell/highlights.scm"),
    );
    add(
        "ini",
        tree_sitter_ini::LANGUAGE,
        include_str!("../queries/ini/highlights.scm"),
    );
}

#[cfg(test)]
mod tests {
    #[test]
    fn queries_compile_against_their_grammars() {
        for (language, highlights) in [
            (
                tree_sitter_powershell::LANGUAGE,
                include_str!("../queries/powershell/highlights.scm"),
            ),
            (tree_sitter_ini::LANGUAGE, include_str!("../queries/ini/highlights.scm")),
        ] {
            let language = tree_sitter::Language::new(language);
            tree_sitter::Query::new(&language, highlights).unwrap();
        }
    }
}
