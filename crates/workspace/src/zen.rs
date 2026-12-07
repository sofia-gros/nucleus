//! 集中モード（Zen）: 左右と下のパネル・ステータスバーを隠し、全画面にして、エディタだけにする。
//! もう一度（Ctrl+K Z）で元に戻す。開いていたパネルは覚えておいて開き直す。

use gpui_kit::{Context, Window, actions, component::dock::DockPlacement};

use crate::Workspace;

actions!(workspace, [ToggleZenMode]);

/// 集中モードに入る前の様子。
pub(crate) struct ZenState {
    open_docks: Vec<DockPlacement>,
    was_fullscreen: bool,
}

const DOCKS: [DockPlacement; 3] = [DockPlacement::Left, DockPlacement::Right, DockPlacement::Bottom];

impl Workspace {
    pub(crate) fn toggle_zen_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.zen.take() {
            Some(before) => {
                for placement in before.open_docks {
                    if !self.dock_area.read(cx).is_dock_open(placement) {
                        self.dock_area
                            .update(cx, |area, cx| area.toggle_dock(placement, window, cx));
                    }
                }
                if let Some(skin) = &self.dock_skin {
                    skin.set_collapsed_tab_bar_visible(true, cx);
                }
                if !before.was_fullscreen && window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            }
            None => {
                let open_docks: Vec<DockPlacement> = DOCKS
                    .into_iter()
                    .filter(|p| self.dock_area.read(cx).is_dock_open(*p))
                    .collect();
                for placement in &open_docks {
                    self.dock_area
                        .update(cx, |area, cx| area.toggle_dock(*placement, window, cx));
                }
                // 閉じた下のパネルが残す見出しの帯も隠す。
                if let Some(skin) = &self.dock_skin {
                    skin.set_collapsed_tab_bar_visible(false, cx);
                }
                let was_fullscreen = window.is_fullscreen();
                if !was_fullscreen {
                    window.toggle_fullscreen();
                }
                self.zen = Some(ZenState {
                    open_docks,
                    was_fullscreen,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn in_zen_mode(&self) -> bool {
        self.zen.is_some()
    }
}
