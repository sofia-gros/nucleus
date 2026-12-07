//! CodeLens（`textDocument/codeLens`）: 「2 個の実装」「3 か所で使われている」などを行の終わりに出し、
//! コマンドパレットの「CodeLens を実行」でカーソルの行のものを動かす。
//!
//! 出すのは、Nucleus が動かせるものだけ: 場所の一覧を見せるもの（`…showReferences`）と、
//! サーバーが `workspace/executeCommand` で受けると宣言したもの。実行やデバッグの CodeLens は
//! 言語ごとの拡張機能の仕事なので、ここでは出さない。

use std::path::Path;

use gpui_kit::{
    AppContext as _, Context, ParentElement as _, Styled as _, Window, actions,
    component::{
        Sizable as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        notification::Notification,
        v_flex,
    },
};
use i18n::Translate as _;
use lsp_types::{CodeLens, CodeLensParams, Command, TextDocumentIdentifier};
use theme::{Token, TokenColors as _};

use crate::Workspace;

actions!(workspace, [RunCodeLens]);

const LENS_SOURCE: &str = "code-lens";

/// 行と、動かすコマンド。
pub(crate) type Lenses = Vec<(usize, Command)>;

/// Nucleus が動かせるコマンドか。
fn runnable(command: &Command, server_commands: &[String]) -> bool {
    is_show_locations(command) || server_commands.contains(&command.command)
}

/// 場所の一覧を見せるコマンド（rust-analyzer の `rust-analyzer.showReferences`、VS Code の
/// `editor.action.showReferences` など。引数は [uri, position, locations]）。
fn is_show_locations(command: &Command) -> bool {
    command.command.ends_with("showReferences") && command.arguments.as_ref().is_some_and(|a| a.len() >= 3)
}

impl Workspace {
    /// CodeLens を取り直して、行の終わりに出す（`editor.code_lens`）。
    pub(crate) fn lsp_code_lens(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(editor) = self.editors.get(path).and_then(|e| e.upgrade()) else {
            return;
        };
        let enabled = settings::ActiveSettings::get(cx).editor.code_lens;

        let doc = self.lsp.docs.get(path).cloned();
        let Some(doc) = doc.filter(|d| enabled && d.server.capabilities.code_lens_provider.is_some()) else {
            self.code_lenses.remove(path);
            editor.update(cx, |e, cx| e.set_annotations(LENS_SOURCE, Vec::new(), cx));
            return;
        };
        let rope = editor.read(cx).state().read(cx).text().clone();
        doc.sync(&rope);
        let caps = &doc.server.capabilities;
        let resolve = caps
            .code_lens_provider
            .as_ref()
            .and_then(|o| o.resolve_provider)
            .unwrap_or(false);
        let server_commands = caps
            .execute_command_provider
            .as_ref()
            .map(|o| o.commands.clone())
            .unwrap_or_default();
        let params = CodeLensParams {
            text_document: TextDocumentIdentifier { uri: doc.uri.clone() },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let server = doc.server.clone();
        let len = rope.len();
        let path = path.to_path_buf();
        cx.spawn(async move |this, cx| {
            let Ok(lenses) = server.request::<lsp_types::request::CodeLensRequest>(params).await else {
                return;
            };
            let mut out: Lenses = Vec::new();
            for lens in lenses.unwrap_or_default() {
                let lens = match lens.command {
                    None if resolve => match server.request::<lsp_types::request::CodeLensResolve>(lens).await {
                        Ok(l) => l,
                        Err(_) => continue,
                    },
                    _ => lens,
                };
                let CodeLens { range, command, .. } = lens;
                if let Some(command) = command.filter(|c| !c.title.is_empty() && runnable(c, &server_commands)) {
                    out.push((range.start.line as usize, command));
                }
            }
            out.sort_by_key(|(line, _)| *line);
            this.update(cx, |this, cx| {
                let Some(editor) = this.editors.get(&path).and_then(|e| e.upgrade()) else {
                    return;
                };
                // 待つあいだに書き換わっていたら出さない（次の同期で取り直す）。
                if editor.read(cx).state().read(cx).text().len() != len {
                    return;
                }
                let items = annotations(&out);
                editor.update(cx, |e, cx| e.set_annotations(LENS_SOURCE, items, cx));
                this.code_lenses.insert(path, out);
            })
            .ok();
        })
        .detach();
    }

    /// カーソルの行の CodeLens を動かす。いくつかあれば選ぶ。
    pub(crate) fn run_code_lens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor(cx) else { return };
        let path = editor.read(cx).path().to_path_buf();
        let line = editor.read(cx).cursor(cx).line as usize;
        let here: Vec<Command> = self
            .code_lenses
            .get(&path)
            .into_iter()
            .flatten()
            .filter(|(l, _)| *l == line)
            .map(|(_, c)| c.clone())
            .collect();
        match here.len() {
            0 => {
                let msg = cx.t("core.lsp.no-code-lens");
                window.push_notification(Notification::info(msg), cx);
            }
            1 => self.run_lens_command(&path, here[0].clone(), window, cx),
            _ => {
                let this = cx.entity().downgrade();
                let title = cx.t("core.command.run-code-lens");
                window.open_dialog(cx, move |dialog, _, cx| {
                    let rows = here.iter().enumerate().map(|(i, command)| {
                        let (command, this, path) = (command.clone(), this.clone(), path.clone());
                        Button::new(("code-lens", i))
                            .ghost()
                            .small()
                            .label(command.title.clone())
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                this.update(cx, |this, cx| this.run_lens_command(&path, command.clone(), window, cx))
                                    .ok();
                            })
                    });
                    dialog
                        .title(title.clone())
                        .w(gpui_kit::px(420.))
                        .child(v_flex().text_color(cx.token(Token::Foreground)).children(rows))
                });
            }
        }
    }

    fn run_lens_command(&mut self, path: &Path, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        if is_show_locations(&command) {
            let locations = command
                .arguments
                .as_ref()
                .and_then(|a| a.get(2))
                .and_then(|v| serde_json::from_value::<Vec<lsp_types::Location>>(v.clone()).ok())
                .unwrap_or_default();
            if locations.is_empty() {
                let msg = cx.t("core.lsp.no-references");
                window.push_notification(Notification::info(msg), cx);
            } else {
                self.show_references(locations, window, cx);
            }
            return;
        }
        let Some(doc) = self.lsp_doc(path) else { return };
        let server = doc.server.clone();
        let params = lsp_types::ExecuteCommandParams {
            command: command.command,
            arguments: command.arguments.unwrap_or_default(),
            work_done_progress_params: Default::default(),
        };
        let task =
            cx.background_spawn(async move { server.request::<lsp_types::request::ExecuteCommand>(params).await });
        cx.spawn_in(window, async move |_, cx| {
            if let Err(e) = task.await {
                cx.update(|window, cx| {
                    let msg = cx.t_args("core.lsp.failed", &[("error", format!("{e:#}").into())]);
                    window.push_notification(Notification::error(msg), cx);
                })
                .ok();
            }
        })
        .detach();
    }
}

/// 行ごとに題をまとめる（`2 implementations | 3 references`）。
fn annotations(lenses: &Lenses) -> Vec<editor::Annotation> {
    let mut out: Vec<editor::Annotation> = Vec::new();
    for (line, command) in lenses {
        match out.last_mut() {
            Some(last) if last.line == *line => {
                last.text.push_str(" | ");
                last.text.push_str(&command.title);
            }
            _ => out.push(editor::Annotation {
                line: *line,
                text: command.title.clone(),
            }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(name: &str, title: &str, args: usize) -> Command {
        Command {
            title: title.into(),
            command: name.into(),
            arguments: Some(vec![serde_json::Value::Null; args]),
        }
    }

    #[test]
    fn keeps_only_runnable_lenses_and_joins_by_line() {
        let refs = command("rust-analyzer.showReferences", "2 implementations", 3);
        let run = command("rust-analyzer.runSingle", "▶ Run", 1);
        let custom = command("my.fix", "Fix all", 0);
        let server = vec!["my.fix".to_string()];
        assert!(runnable(&refs, &server));
        assert!(!runnable(&run, &server));
        assert!(runnable(&custom, &server));
        let lenses = vec![
            (1, refs),
            (1, custom),
            (4, command("x.showReferences", "1 reference", 3)),
        ];
        assert_eq!(
            annotations(&lenses),
            vec![
                editor::Annotation {
                    line: 1,
                    text: "2 implementations | Fix all".into()
                },
                editor::Annotation {
                    line: 4,
                    text: "1 reference".into()
                },
            ]
        );
    }
}
