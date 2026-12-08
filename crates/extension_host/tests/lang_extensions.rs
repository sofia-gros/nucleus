//! `extensions-src/lang-*`（言語の拡張機能）と Mod Tools・Node.js / Bun / Deno: マニフェストが通り、スニペットがすべて読めること。

use std::{fs, path::Path};

use extension_host::{manifest::Manifest, snippets};

#[test]
fn language_extensions_are_valid() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions-src");
    let mut seen = 0;
    for entry in fs::read_dir(&root).unwrap() {
        let dir = entry.unwrap().path();
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let dir = match name.as_str() {
            "mod-tools" | "js-runtimes" => dir.join("package"),
            n if n.starts_with("lang-") => dir,
            _ => continue,
        };
        let text = fs::read_to_string(dir.join("extension.yaml")).unwrap();
        let m = Manifest::from_yaml(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(m.id, format!("nucleus.{name}"));
        assert!(m.nucleus.is_some(), "{name}: snippets need Nucleus 1.2.0");
        assert!(m.validate().is_empty(), "{name}: {:?}", m.validate());
        // タスクが使う問題の決まりは、同じ拡張機能にある。
        for t in &m.contributes.tasks {
            for name in &t.problem_matcher {
                let name = name.trim_start_matches('$');
                assert!(
                    m.contributes.problem_matchers.iter().any(|p| p.name == name),
                    "{name}: task {} uses unknown matcher {name}",
                    t.label
                );
            }
        }
        let languages: Vec<&str> = m.contributes.languages.iter().map(|l| l.name.as_str()).collect();
        // ほかの拡張機能の言語に足すもの（スニペット・Deno の言語サーバー）。
        let adds_to_others = name == "mod-tools" || name == "js-runtimes";
        for s in &m.contributes.language_servers {
            assert!(
                languages.contains(&s.language.as_str()) || adds_to_others,
                "{name}: server for {}",
                s.language
            );
        }
        for c in &m.contributes.snippets {
            assert!(
                languages.contains(&c.language.as_str()) || adds_to_others,
                "{name}: snippets for {}",
                c.language
            );
            let text = fs::read_to_string(dir.join(&c.path)).unwrap();
            let (list, skipped) = snippets::parse(&text).unwrap_or_else(|e| panic!("{name}/{}: {e}", c.path));
            assert!(skipped.is_empty(), "{name}/{}: {skipped:?}", c.path);
            assert!(!list.is_empty());
            for s in &list {
                // 印の括弧がそろっていること（`${` の数と、対になる `}` があること）。
                let opens = s.body.matches("${").count();
                let closes = s.body.matches('}').count();
                assert!(closes >= opens, "{name}/{}: `{}`", c.path, s.name);
            }
        }
        seen += 1;
    }
    assert!(seen >= 18, "found {seen}");
}
