//! 整形の選び方と、拡張機能が宣言した整形のコマンド（`contributes.formatters`）の動かし方。
//!
//! 選ぶ順: 設定 `editor.default_formatter`（`"lsp"` なら言語サーバー、ほかは整形の名前）→ 言語サーバー →
//! その言語の整形を宣言した拡張機能（最初のもの）。整形のコマンドは、ファイルの中身を標準入力で受け取り、
//! 整形した中身を標準出力に書く（Prettier の `--stdin-filepath`・Black の `-` など）。

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use extension_host::manifest::FormatterContribution;
use gpui_kit::{App, AppContext as _, Task};
use remote::RemoteExt as _;

use crate::Workspace;

/// 整形の結果（後ろから当てる書き換え）。
pub(crate) type Edits = Vec<(std::ops::Range<usize>, String)>;

/// この言語・このプロジェクトで使える、拡張機能の整形。
fn formatters_for(language: &str, root: Option<&Path>, cx: &App) -> Vec<FormatterContribution> {
    let Some(store) = extension_host::ExtensionStore::get(cx) else {
        return Vec::new();
    };
    store
        .enabled()
        .flat_map(|e| e.manifest.contributes.formatters.clone())
        .filter(|f| f.languages.iter().any(|l| l == language))
        .filter(|f| f.applies(|name| root.is_some_and(|r| r.join(name).exists())))
        .collect()
}

/// `${path}` と `${relative_path}` を置き換える。
fn expand_args(args: &[String], path: &Path, root: Option<&Path>) -> Vec<String> {
    let absolute = path.display().to_string();
    let relative = root
        .and_then(|r| path.strip_prefix(r).ok())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| absolute.clone());
    args.iter()
        .map(|a| a.replace("${path}", &absolute).replace("${relative_path}", &relative))
        .collect()
}

/// 整形した中身から書き換えを作る（変わらなければ空）。
fn whole_text_edit(before: &str, after: String) -> Edits {
    if before == after {
        Vec::new()
    } else {
        vec![(0..before.len(), after)]
    }
}

impl Workspace {
    /// `path` を整形する。整形できるものが無ければ None。
    pub(crate) fn format_task(&self, path: &Path, cx: &App) -> Option<Task<Result<Edits>>> {
        // 整形はフォルダの中のプログラムを動かすので、信頼しているときだけ。
        if !self.trusted() {
            return None;
        }
        let editor = self.editors.get(path)?.upgrade()?;
        let language = editor.read(cx).language().to_string();
        let root = self.project.read(cx).root();
        let chosen = settings::ActiveSettings::get(cx)
            .editor_for(&language)
            .default_formatter;
        let formatters = formatters_for(&language, root.as_deref(), cx);
        match chosen.as_deref() {
            Some("lsp") => self.lsp_format(path, cx),
            Some(name) => {
                let f = formatters.into_iter().find(|f| f.name == name)?;
                Some(self.run_formatter(f, path, root, cx))
            }
            None => self
                .lsp_format(path, cx)
                .or_else(|| Some(self.run_formatter(formatters.into_iter().next()?, path, root, cx))),
        }
    }

    /// 整形のコマンドに中身を渡し、出てきたものに置き換える。
    fn run_formatter(
        &self,
        f: FormatterContribution,
        path: &Path,
        root: Option<PathBuf>,
        cx: &App,
    ) -> Task<Result<Edits>> {
        let text = self
            .editors
            .get(path)
            .and_then(|e| e.upgrade())
            .map(|e| e.read(cx).text(cx))
            .unwrap_or_default();
        let run = cx.remote().run_process(remote::ProcessSpec {
            program: f.command.clone(),
            args: expand_args(&f.args, path, root.as_deref()),
            cwd: root.as_deref().or_else(|| path.parent()).map(remote::wire),
            env: Vec::new(),
            stdin: Some(text.clone().into_bytes()),
        });
        cx.background_spawn(async move {
            let out = run.await.map_err(|e| anyhow!("{}: {}", f.name, e.message))?;
            if !out.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(anyhow!("{}: {err}", f.name));
            }
            let after = String::from_utf8(out.stdout).map_err(|_| anyhow!("{}: UTF-8 でない出力", f.name))?;
            // 空の出力は、たいてい失敗（中身を消さない）。
            if after.is_empty() && !text.is_empty() {
                return Err(anyhow!("{}: 出力が空", f.name));
            }
            Ok(whole_text_edit(&text, after))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_paths_in_arguments() {
        let args = vec![
            "--stdin-filepath".into(),
            "${path}".into(),
            "--rel=${relative_path}".into(),
        ];
        let out = expand_args(&args, Path::new("/p/src/a.ts"), Some(Path::new("/p")));
        assert_eq!(out, ["--stdin-filepath", "/p/src/a.ts", "--rel=src/a.ts"]);
        assert!(whole_text_edit("a", "a".into()).is_empty());
        assert_eq!(whole_text_edit("a ", "a".into()), vec![(0..2, "a".to_string())]);
    }
}
