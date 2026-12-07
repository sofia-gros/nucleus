//! ワークスペースの信頼: 知らないフォルダを開いたとき「このフォルダの作者を信頼しますか」と聞き、
//! 信頼するまでは「制限モード」で開く（VS Code の Workspace Trust と同じ考え）。
//!
//! 制限モードで止めるもの（フォルダの中身がプログラムを動かせる道）:
//! - 言語サーバー（ビルドスクリプトやマクロを動かすものがある）
//! - 拡張機能のプロセス（Git の設定・テストやタスクのツールなど。`extension_host::set_restricted`）
//! - Git の変更の印（`git show` もリポジトリの設定を読む）
//! - デバッグ・AI のエージェント
//! - フォルダの設定（`.nucleus/settings.json`）
//!
//! 信頼したフォルダの一覧はデータの置き場の `trusted.json`。その中のフォルダも信頼する。
//! 設定の `workbench.workspace_trust` を切ると、いつも信頼する。入った人・ブラウザ版はホストの持ち主の判断に任せる。

use std::path::{Path, PathBuf};

use gpui_kit::{
    Context, ParentElement as _, Styled as _, Window, actions,
    component::{
        Disableable as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        notification::Notification,
        v_flex,
    },
    div,
};
use i18n::Translate as _;
use remote::RemoteExt as _;
use serde::{Deserialize, Serialize};
use theme::{Token, TokenColors as _};

use crate::Workspace;

actions!(workspace, [ManageWorkspaceTrust]);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Trust {
    /// 一覧を読んでいるところ（そのあいだは制限モードと同じ）。
    #[default]
    Unknown,
    Trusted,
    Restricted,
}

#[derive(Default, Serialize, Deserialize)]
struct TrustedFolders {
    folders: Vec<String>,
}

fn trusted_file(cx: &gpui_kit::App) -> PathBuf {
    cx.data_file("trusted.json")
}

/// `root` が、信頼したフォルダか、その中か。
fn is_trusted(root: &Path, folders: &[String]) -> bool {
    folders.iter().any(|f| root.starts_with(remote::unwire(f)))
}

/// この窓で、信頼を聞く必要があるか（機能が入っていて、自分のフォルダを開いている）。
fn applies(cx: &gpui_kit::App) -> bool {
    settings::ActiveSettings::get(cx).workbench.workspace_trust && !crate::is_guest(cx) && !cfg!(target_family = "wasm")
}

impl Workspace {
    /// 信頼していて、フォルダの中身で動くものを動かしてよいか。
    pub(crate) fn trusted(&self) -> bool {
        self.trust == Trust::Trusted
    }

    /// フォルダを開いた・起動したとき: 信頼したフォルダかを調べ、そうでなければ聞く。
    pub(crate) fn evaluate_trust(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.project.read(cx).root() else {
            self.set_trust(Trust::Trusted, window, cx);
            return;
        };
        if !applies(cx) {
            self.set_trust(Trust::Trusted, window, cx);
            return;
        }
        self.trust = Trust::Unknown;
        extension_host::set_restricted(true);
        let read = cx.remote().read_file(&trusted_file(cx), 1 << 20);
        cx.spawn_in(window, async move |this, cx| {
            let folders = read
                .await
                .ok()
                .and_then(|b| serde_json::from_slice::<TrustedFolders>(&b).ok())
                .unwrap_or_default()
                .folders;
            this.update_in(cx, |this, window, cx| {
                // 待つあいだに別のフォルダを開いていたら、そちらの判断に任せる。
                if this.project.read(cx).root().as_deref() != Some(root.as_path()) {
                    return;
                }
                if is_trusted(&root, &folders) {
                    this.set_trust(Trust::Trusted, window, cx);
                } else {
                    this.set_trust(Trust::Restricted, window, cx);
                    this.ask_trust(window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn set_trust(&mut self, trust: Trust, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.trust;
        self.trust = trust;
        extension_host::set_restricted(trust != Trust::Trusted);
        if trust == Trust::Trusted && was != Trust::Trusted {
            self.trust_granted(window, cx);
        }
        cx.notify();
    }

    /// 信頼した: 止めていたものを動かす。
    fn trust_granted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.watch_settings(window, cx);
        self.refresh_all_diff_bases(cx);
        self.discover_tests(cx);
        let open: Vec<_> = self.editors.values().filter_map(|e| e.upgrade()).collect();
        for e in open {
            self.lsp_attach(e, window, cx);
        }
        // 拡張機能（Git など）に、いまのフォルダで動き直してもらう。
        extension_host::WasmHost::broadcast(
            extension_host::WorkspaceEvent::RootChanged(self.project.read(cx).root().map(|r| r.display().to_string())),
            cx,
        );
    }

    /// 制限モードで、止めたものが使われようとした: 知らせて、信頼するかを聞けるようにする。
    /// 動かしてよいなら true。
    pub(crate) fn require_trust(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.trusted() {
            return true;
        }
        let msg = cx.t("core.trust.blocked");
        window.push_notification(Notification::warning(msg), cx);
        false
    }

    /// 「このフォルダの作者を信頼しますか」のダイアログ。
    pub(crate) fn ask_trust(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.project.read(cx).root() else {
            return;
        };
        if !applies(cx) {
            return;
        }
        let parent = root.parent().map(Path::to_path_buf);
        let weak = cx.entity().downgrade();
        let title = cx.t("core.trust.title");
        let body = cx.t("core.trust.body");
        let folder = root.display().to_string();
        let trust_label = cx.t("core.trust.trust");
        let parent_label = parent
            .as_ref()
            .map(|p| cx.t_args("core.trust.trust-parent", &[("folder", p.display().to_string().into())]));
        let restricted_label = cx.t("core.trust.restricted");
        let trusted_now = self.trusted();
        window.open_dialog(cx, move |dialog, _, cx| {
            let grant = |folder: PathBuf, weak: gpui_kit::WeakEntity<Workspace>| {
                move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut gpui_kit::App| {
                    window.close_dialog(cx);
                    weak.update(cx, |this, cx| this.trust_folder(folder.clone(), window, cx))
                        .ok();
                }
            };
            let mut buttons = h_flex().gap_2().justify_end().flex_wrap();
            buttons = buttons.child(
                Button::new("trust-restricted")
                    .ghost()
                    .label(restricted_label.clone())
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );
            if let (Some(parent), Some(label)) = (parent.clone(), parent_label.clone()) {
                buttons = buttons.child(
                    Button::new("trust-parent")
                        .outline()
                        .label(label)
                        .on_click(grant(parent, weak.clone())),
                );
            }
            buttons = buttons.child(
                Button::new("trust-yes")
                    .primary()
                    .label(trust_label.clone())
                    .disabled(trusted_now)
                    .on_click(grant(root.clone(), weak.clone())),
            );
            dialog
                .title(title.clone())
                .w(gpui_kit::px(560.))
                .child(
                    v_flex()
                        .gap_2()
                        .text_sm()
                        .text_color(cx.token(Token::Foreground))
                        .child(div().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(folder.clone()))
                        .child(div().text_color(cx.token(Token::MutedForeground)).child(body.clone())),
                )
                .footer(buttons)
        });
    }

    /// `folder` を信頼したフォルダに足す。
    fn trust_folder(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let file = trusted_file(cx);
        let client = cx.remote();
        let wire = remote::wire(&folder);
        cx.spawn_in(window, async move |this, cx| {
            let mut list = client
                .read_file(&file, 1 << 20)
                .await
                .ok()
                .and_then(|b| serde_json::from_slice::<TrustedFolders>(&b).ok())
                .unwrap_or_default();
            if !list.folders.contains(&wire) {
                list.folders.push(wire);
            }
            if let Some(dir) = file.parent() {
                let _ = client.create_dir(dir).await;
            }
            let written = client
                .write_file(&file, serde_json::to_vec_pretty(&list).unwrap_or_default())
                .await;
            this.update_in(cx, |this, window, cx| {
                if let Err(e) = written {
                    window.push_notification(Notification::error(e.message), cx);
                }
                // 書けなくても、この窓では信頼する。
                if this.project.read(cx).root().is_some_and(|r| r.starts_with(&folder)) {
                    this.set_trust(Trust::Trusted, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusts_folders_inside_trusted_ones() {
        let folders = vec![remote::wire(Path::new("/home/me/work"))];
        assert!(is_trusted(Path::new("/home/me/work"), &folders));
        assert!(is_trusted(Path::new("/home/me/work/app"), &folders));
        assert!(!is_trusted(Path::new("/home/me/workshop"), &folders));
        assert!(!is_trusted(Path::new("/home/me"), &folders));
    }
}
