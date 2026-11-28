//! Nucleus 本体の更新（`update.check`）。新しい版があれば、通知（「アップデート」ボタン付き）と、
//! タイトルバーのボタン（押せば更新、マウスを乗せると版と説明）で知らせる。
//! 取ってきて入れ替えたら、再起動で新しい版になる（updater クレート）。

use std::sync::Mutex;

use gpui_kit::{
    App, AppContext as _, Context, Window,
    component::{
        Sizable as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        notification::Notification,
    },
};
use i18n::Translate as _;
use updater::{Installed, Release};

use crate::Workspace;

/// 更新のようす（gpui の Global）。
#[derive(Clone, Debug, Default)]
pub enum AppUpdate {
    #[default]
    None,
    Available(Release),
    Installing(Release),
    /// 入れ替えた。再起動すると新しい版になる。
    Ready(Release),
    Failed(Release, String),
}

impl gpui_kit::Global for AppUpdate {}

impl AppUpdate {
    pub fn get(cx: &App) -> AppUpdate {
        cx.try_global::<AppUpdate>().cloned().unwrap_or_default()
    }

    pub fn release(&self) -> Option<&Release> {
        match self {
            AppUpdate::None => None,
            AppUpdate::Available(r) | AppUpdate::Installing(r) | AppUpdate::Ready(r) | AppUpdate::Failed(r, _) => {
                Some(r)
            }
        }
    }
}

/// 終わるときに起動する新しい版（再起動ボタンで決まる）。
static RESTART: Mutex<Option<Installed>> = Mutex::new(None);

/// 起動したときに 1 回呼ぶ。前回の更新の後片付けと、終わるときの再起動の用意。
pub fn init(cx: &mut App) {
    updater::clean_up();
    cx.on_app_quit(|_| async {
        if let Some(installed) = RESTART.lock().ok().and_then(|mut r| r.take())
            && let Err(e) = updater::restart(&installed)
        {
            log::error!("新しい版を起動できなかった: {e:#}");
        }
    })
    .detach();
}

impl Workspace {
    /// 起動後に一度だけ、新しい版があるか確かめる。
    pub(crate) fn check_app_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = settings::ActiveSettings::get(cx);
        if !s.update.check {
            return;
        }
        let prerelease = s.update.prerelease;
        let task = cx.background_spawn(async move { updater::check(prerelease) });
        cx.spawn_in(window, async move |_, cx| {
            let release = match task.await {
                Ok(Some(r)) => r,
                Ok(None) => return,
                Err(e) => {
                    log::info!("新しい版を確かめられなかった: {e:#}");
                    return;
                }
            };
            cx.update(|window, cx| {
                cx.set_global(AppUpdate::Available(release.clone()));
                let msg = cx.t_args(
                    "core.update.available",
                    &[
                        ("version", release.version.to_string().into()),
                        ("current", updater::current_version().to_string().into()),
                    ],
                );
                let label = cx.t("core.update.button");
                let n = Notification::info(msg).action(move |_, _, cx| {
                    let this = cx.entity().downgrade();
                    Button::new("app-update")
                        .small()
                        .primary()
                        .label(label.clone())
                        .on_click(move |_, window, cx| {
                            window.dispatch_action(Box::new(crate::UpdateApp), cx);
                            this.update(cx, |n, cx| n.dismiss(window, cx)).ok();
                        })
                });
                window.push_notification(n, cx);
            })
            .ok();
        })
        .detach();
    }

    /// タイトルバーのボタンや通知から: 取ってきて入れ替える。済んでいれば再起動する。
    pub(crate) fn update_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match AppUpdate::get(cx) {
            AppUpdate::Available(r) | AppUpdate::Failed(r, _) => {
                if !r.installable() {
                    // この OS の配布物がなければ、リリースのページを開く。
                    cx.open_url(&r.url);
                    return;
                }
                cx.set_global(AppUpdate::Installing(r.clone()));
                cx.notify();
                let release = r.clone();
                let task = cx.background_spawn(async move { updater::install(&release) });
                cx.spawn_in(window, async move |this, cx| {
                    let result = task.await;
                    cx.update(|window, cx| match result {
                        Ok(installed) => {
                            if let Ok(mut slot) = RESTART.lock() {
                                *slot = Some(installed);
                            }
                            cx.set_global(AppUpdate::Ready(r.clone()));
                            let msg = cx.t_args("core.update.ready", &[("version", r.version.to_string().into())]);
                            let label = cx.t("core.update.restart");
                            let n = Notification::success(msg).action(move |_, _, cx| {
                                let this = cx.entity().downgrade();
                                Button::new("app-restart")
                                    .small()
                                    .primary()
                                    .label(label.clone())
                                    .on_click(move |_, window, cx| {
                                        window.dispatch_action(Box::new(crate::UpdateApp), cx);
                                        this.update(cx, |n, cx| n.dismiss(window, cx)).ok();
                                    })
                            });
                            window.push_notification(n, cx);
                        }
                        Err(e) => {
                            log::error!("更新できなかった: {e:#}");
                            cx.set_global(AppUpdate::Failed(r.clone(), format!("{e:#}")));
                            let msg = cx.t_args("core.update.failed", &[("error", format!("{e:#}").into())]);
                            window.push_notification(Notification::error(msg), cx);
                        }
                    })
                    .ok();
                    this.update(cx, |_, cx| cx.notify()).ok();
                })
                .detach();
            }
            // 入れ替え済み: いつもの終わり方（未保存の確認つき）で終えて、新しい版を起動する。
            AppUpdate::Ready(_) => self.quit(window, cx),
            AppUpdate::Installing(_) | AppUpdate::None => {}
        }
    }
}

/// タイトルバーのボタンに出すもの（文字と、マウスを乗せたときの説明）。
pub(crate) fn title_button(cx: &App) -> Option<(String, String)> {
    let state = AppUpdate::get(cx);
    let r = state.release()?;
    let version = r.version.to_string();
    let label = match &state {
        AppUpdate::Installing(_) => cx.t("core.update.installing").to_string(),
        AppUpdate::Ready(_) => cx.t("core.update.restart").to_string(),
        _ => cx
            .t_args("core.update.title-button", &[("version", version.clone().into())])
            .to_string(),
    };
    let mut tip = cx
        .t_args(
            "core.update.tooltip",
            &[
                ("version", version.into()),
                ("current", updater::current_version().to_string().into()),
            ],
        )
        .to_string();
    if !r.summary.is_empty() {
        tip.push_str("\n\n");
        tip.push_str(&r.summary);
    }
    if let AppUpdate::Failed(_, e) = &state {
        tip.push_str("\n\n");
        tip.push_str(e);
    }
    Some((label, tip))
}
