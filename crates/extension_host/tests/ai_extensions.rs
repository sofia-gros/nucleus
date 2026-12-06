//! `extensions-src/ai-*`（AI の拡張機能）: マニフェストが通り、AI を 1 つ以上宣言していること。

use std::{fs, path::Path};

use extension_host::manifest::Manifest;

#[test]
fn ai_extensions_are_valid() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions-src");
    let mut seen = 0;
    for entry in fs::read_dir(&root).unwrap() {
        let dir = entry.unwrap().path();
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        if !name.starts_with("ai-") {
            continue;
        }
        let text = fs::read_to_string(dir.join("extension.yaml")).unwrap();
        let m = Manifest::from_yaml(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(m.id, format!("nucleus.{name}"));
        assert!(m.nucleus.is_some(), "{name}: agent_servers need a Nucleus version");
        assert!(m.validate().is_empty(), "{name}: {:?}", m.validate());
        assert!(!m.contributes.agent_servers.is_empty(), "{name}: no agent");
        assert!(m.categories().contains(&"ai"), "{name}");
        seen += 1;
    }
    assert!(seen >= 3, "Claude Code・Gemini CLI・Codex");
}
