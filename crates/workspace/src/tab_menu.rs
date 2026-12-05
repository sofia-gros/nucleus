//! エディタのタブの右クリックメニュー（VS Code と同じ並び）。
//!
//! 閉じる・ほかを閉じる・右側を閉じる・保存済みを閉じる・すべて閉じる・パスのコピー・木や OS の画面で見せる。
//! vendor の dock が、右クリックされたタブを [`TabMenuTarget`] で渡してくる。

use std::{collections::HashMap, path::PathBuf, rc::Rc, sync::Arc};

use editor::EditorPanel;
use gpui_kit::{
    App, ClipboardItem, Context, Entity, Global, WeakEntity, Window, WindowId,
    component::{
        dock::{BasePanelView, DockPlacement, PanelId, TabMenu, TabMenuTarget},
        menu::{PopupMenu, PopupMenuItem},
    },
};
use i18n::Translate as _;

use crate::Workspace;

/// ウィンドウごとのワークスペース（メニューは全体で 1 つなので、押されたウィンドウのものを探す）。
#[derive(Default)]
struct Workspaces(HashMap<WindowId, WeakEntity<Workspace>>);

impl Global for Workspaces {}

pub(crate) fn init(cx: &mut App) {
    cx.set_global(Workspaces::default());
    cx.set_global(TabMenu(Rc::new(build)));
}

/// このウィンドウのワークスペースとして覚える。
pub(crate) fn register(window: &Window, workspace: WeakEntity<Workspace>, cx: &mut App) {
    let id = window.window_handle().window_id();
    let list = &mut cx.default_global::<Workspaces>().0;
    list.retain(|_, w| w.upgrade().is_some());
    list.insert(id, workspace);
}

/// このウィンドウのワークスペース。
pub(crate) fn workspace_of(window: &Window, cx: &App) -> Option<WeakEntity<Workspace>> {
    let id = window.window_handle().window_id();
    cx.global::<Workspaces>().0.get(&id).cloned()
}

#[derive(Clone, Copy)]
enum Close {
    This,
    Others,
    Right,
    Saved,
    All,
}

fn build(menu: PopupMenu, t: TabMenuTarget, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
    let id = window.window_handle().window_id();
    let Some(ws) = cx.global::<Workspaces>().0.get(&id).cloned() else {
        return menu;
    };
    let Some(workspace) = ws.upgrade() else { return menu };
    // 中央（エディタの場所）のタブだけ。下や横のパネルのタブには出さない。
    let panel_id = t.panel.panel_id(cx);
    let in_center = workspace
        .read(cx)
        .dock_area
        .read(cx)
        .layout(DockPlacement::Center)
        .is_some_and(|tree| tree.panels().any(|p| p == panel_id));
    if !in_center {
        return menu;
    }
    let path = editor_of(&t.panel).map(|e| e.read(cx).path().to_path_buf());
    let last = t.group.panels().len().saturating_sub(1);
    let close = |label: &str, how: Close, enabled: bool| {
        let ws = ws.clone();
        let t = t.clone();
        PopupMenuItem::new(label.to_string())
            .disabled(!enabled)
            .on_click(move |_, window, cx| {
                ws.update(cx, |w, cx| w.close_tabs(&t, how, window, cx)).ok();
            })
    };
    let mut menu = menu
        .item(close(&cx.t("core.tab-menu.close"), Close::This, true))
        .item(close(&cx.t("core.tab-menu.close-others"), Close::Others, last > 0))
        .item(close(&cx.t("core.tab-menu.close-right"), Close::Right, t.ix < last))
        .item(close(&cx.t("core.tab-menu.close-saved"), Close::Saved, true))
        .item(close(&cx.t("core.tab-menu.close-all"), Close::All, true));
    if let Some(path) = path {
        let root = workspace.read(cx).project.read(cx).root();
        let rel = root
            .as_ref()
            .and_then(|r| path.strip_prefix(r).ok())
            .map(|p| p.display().to_string().replace('\\', "/"));
        let full = path.display().to_string();
        menu = menu
            .separator()
            .item(
                PopupMenuItem::new(cx.t("core.tree.copy-path").to_string())
                    .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(full.clone()))),
            )
            .item(
                PopupMenuItem::new(cx.t("core.tree.copy-relative-path").to_string())
                    .disabled(rel.is_none())
                    .on_click(move |_, _, cx| {
                        if let Some(rel) = &rel {
                            cx.write_to_clipboard(ClipboardItem::new_string(rel.clone()))
                        }
                    }),
            )
            .separator()
            .item({
                let ws = ws.clone();
                let path = path.clone();
                PopupMenuItem::new(cx.t("core.tab-menu.reveal-in-tree").to_string())
                    .disabled(root.is_none())
                    .on_click(move |_, window, cx| {
                        ws.update(cx, |w, cx| w.reveal_in_tree(path.clone(), window, cx)).ok();
                    })
            });
        if !crate::is_guest(cx) && cfg!(not(target_family = "wasm")) {
            menu = menu.item(
                PopupMenuItem::new(cx.t("core.tree.reveal-in-os").to_string())
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            );
        }
    }
    menu
}

fn editor_of(panel: &Arc<dyn BasePanelView>) -> Option<Entity<EditorPanel>> {
    panel.view().downcast::<EditorPanel>().ok()
}

impl Workspace {
    fn close_tabs(&mut self, t: &TabMenuTarget, how: Close, window: &mut Window, cx: &mut Context<Self>) {
        let panels = t.group.panels();
        let chosen: Vec<&Arc<dyn BasePanelView>> = panels
            .iter()
            .enumerate()
            .filter(|(i, p)| match how {
                Close::This => *i == t.ix,
                Close::Others => *i != t.ix,
                Close::Right => *i > t.ix,
                // 保存済み: 未保存の変更のないエディタ（ほかの画面は、保存するものがないので閉じない）。
                Close::Saved => editor_of(p).is_some_and(|e| !e.read(cx).is_dirty()),
                Close::All => true,
            })
            .map(|(_, p)| p)
            .collect();
        let mut editors = Vec::new();
        let mut others: Vec<PanelId> = Vec::new();
        for p in chosen {
            match editor_of(p) {
                Some(e) => editors.push(e),
                None => {
                    let id = p.panel_id(cx);
                    if t.group.is_panel_closable(id, cx) {
                        others.push(id);
                    }
                }
            }
        }
        for id in others {
            t.group.close(id, window, cx);
        }
        self.close_many(editors, window, cx);
    }

    /// ファイルの木で、そのファイルを選んで見せる（木が閉じていれば開く）。
    fn reveal_in_tree(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dock_area.read(cx).is_dock_open(DockPlacement::Left) {
            self.toggle(DockPlacement::Left, window, cx);
        }
        self.project.update(cx, |p, cx| p.reveal(path, cx));
    }
}
