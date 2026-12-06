//! タブの並びの右の「…」メニュー（VS Code と同じような中身）。
//!
//! - エディタの場所: すべて保存・閉じたタブを開き直す・ほかを閉じる・すべて閉じる・折り返し・最大化
//! - 下のパネル: 新しいターミナル・ターミナルを閉じる・表示するビュー・最大化・パネルを閉じる
//! - 左右のサイドバー: そのビューの操作（木なら新しいファイル・すべて折りたたむなど）・表示するビュー・サイドバーを閉じる
//!
//! vendor の dock が、押されたタブの並びを [`PanelMenuTarget`] で渡してくる。

use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    App, Context, Entity, WeakEntity, Window,
    component::{
        dock::{BasePanelView, DockPlacement, PanelMenu, PanelMenuTarget},
        menu::{PopupMenu, PopupMenuItem},
    },
};
use i18n::Translate as _;

use crate::{
    CloseAllEditors, CloseOtherEditors, NewTerminal, ReopenClosedEditor, SaveAll, ToggleBottomDock, ToggleLeftDock,
    ToggleRightDock, ToggleWordWrap, Workspace,
    project_actions::{TreeAction, TreeOp},
};

pub(crate) fn init(cx: &mut App) {
    cx.set_global(PanelMenu(Rc::new(build)));
}

fn build(menu: PopupMenu, t: PanelMenuTarget, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
    let Some(ws) = crate::tab_menu::workspace_of(window, cx) else {
        return menu;
    };
    let Some(workspace) = ws.upgrade() else { return menu };
    let placement = placement_of(&workspace, &t, cx);
    let menu = match placement {
        DockPlacement::Center => center_menu(menu, cx),
        DockPlacement::Bottom => bottom_menu(menu, &ws, &t, cx),
        DockPlacement::Left | DockPlacement::Right => side_menu(menu, &ws, &workspace, &t, cx),
    };
    // 最大化（下のパネルと左右は「パネルを閉じる」の前に）。
    let menu = zoom_item(menu, &t, placement, cx);
    match placement {
        DockPlacement::Bottom => menu.menu(cx.t("core.panel-menu.close-panel"), Box::new(ToggleBottomDock)),
        DockPlacement::Left => menu.menu(cx.t("core.panel-menu.close-sidebar"), Box::new(ToggleLeftDock)),
        DockPlacement::Right => menu.menu(cx.t("core.panel-menu.close-sidebar"), Box::new(ToggleRightDock)),
        DockPlacement::Center => menu,
    }
}

/// 押されたタブの並びがどこにあるか（見つからなければエディタの場所）。
fn placement_of(workspace: &Entity<Workspace>, t: &PanelMenuTarget, cx: &App) -> DockPlacement {
    let area = workspace.read(cx).dock_area.read(cx);
    [DockPlacement::Left, DockPlacement::Right, DockPlacement::Bottom]
        .into_iter()
        .find(|p| {
            area.layout(*p)
                .is_some_and(|tree| tree.find_node(t.group.node()).is_some())
        })
        .unwrap_or(DockPlacement::Center)
}

fn center_menu(menu: PopupMenu, cx: &App) -> PopupMenu {
    menu.menu(cx.t("core.panel-menu.save-all"), Box::new(SaveAll))
        .menu(cx.t("core.panel-menu.reopen-closed"), Box::new(ReopenClosedEditor))
        .separator()
        .menu(cx.t("core.tab-menu.close-others"), Box::new(CloseOtherEditors))
        .menu(cx.t("core.tab-menu.close-all"), Box::new(CloseAllEditors))
        .separator()
        .menu(cx.t("core.panel-menu.word-wrap"), Box::new(ToggleWordWrap))
}

fn bottom_menu(menu: PopupMenu, ws: &WeakEntity<Workspace>, t: &PanelMenuTarget, cx: &App) -> PopupMenu {
    let mut menu = menu.menu(cx.t("core.panel-menu.new-terminal"), Box::new(NewTerminal));
    if let Some(panel) = &t.panel
        && panel.view().downcast::<terminal::TerminalView>().is_ok()
    {
        let id = panel.panel_id(cx);
        let group = t.group.clone();
        menu = menu.item(
            PopupMenuItem::new(cx.t("core.panel-menu.close-terminal").to_string())
                .on_click(move |_, window, cx| group.close(id, window, cx)),
        );
    }
    views(menu.separator(), ws, t, cx)
}

fn side_menu(
    menu: PopupMenu,
    ws: &WeakEntity<Workspace>,
    workspace: &Entity<Workspace>,
    t: &PanelMenuTarget,
    cx: &App,
) -> PopupMenu {
    let mut menu = menu;
    let active = t.panel.as_ref().map(|p| p.view());
    let project = workspace.read(cx).project.clone();
    if active.as_ref().is_some_and(|v| v.entity_id() == project.entity_id()) {
        let root = project.read(cx).root();
        let tree = |op: TreeOp, label: &str| {
            let project = project.downgrade();
            let root = root.clone();
            PopupMenuItem::new(label.to_string())
                .disabled(root.is_none())
                .on_click(move |_, window, cx| {
                    let Some(path) = root.clone() else { return };
                    project
                        .update(cx, |p, cx| p.tree_action(&TreeAction { op, path }, window, cx))
                        .ok();
                })
        };
        let collapse = {
            let project = project.downgrade();
            PopupMenuItem::new(cx.t("core.panel-menu.collapse-all").to_string())
                .disabled(root.is_none())
                .on_click(move |_, _, cx| {
                    project.update(cx, |p, cx| p.collapse_all(cx)).ok();
                })
        };
        let refresh = {
            let project = project.downgrade();
            let root = root.clone();
            PopupMenuItem::new(cx.t("core.panel-menu.refresh").to_string())
                .disabled(root.is_none())
                .on_click(move |_, _, cx| {
                    if let Some(root) = &root {
                        project.update(cx, |p, cx| p.refresh_dir(root, cx)).ok();
                    }
                })
        };
        menu = menu
            .item(tree(TreeOp::NewFile, &cx.t("core.tree.new-file")))
            .item(tree(TreeOp::NewFolder, &cx.t("core.tree.new-folder")))
            .separator()
            .item(collapse)
            .item(refresh)
            .separator();
    }
    let search = workspace.read(cx).search.clone();
    if active.as_ref().is_some_and(|v| v.entity_id() == search.entity_id()) {
        let search = search.downgrade();
        menu = menu
            .item(
                PopupMenuItem::new(cx.t("core.panel-menu.search-again").to_string()).on_click(move |_, _, cx| {
                    search.update(cx, |s, cx| s.rerun(cx)).ok();
                }),
            )
            .separator();
    }
    views(menu, ws, t, cx)
}

/// 同じ並びのビュー（タブ）を選ぶ項目。いま見えているものに印。2 つ以上あるときだけ。
fn views(menu: PopupMenu, ws: &WeakEntity<Workspace>, t: &PanelMenuTarget, cx: &App) -> PopupMenu {
    let panels = t.group.panels();
    if panels.len() < 2 {
        return menu;
    }
    let Some(workspace) = ws.upgrade() else { return menu };
    let mut menu = menu;
    let mut terminals = 0;
    for (ix, panel) in panels.iter().enumerate() {
        let label = match panel_label(&workspace, panel, cx) {
            Some(Label::Text(l)) => l,
            Some(Label::Terminal) => {
                terminals += 1;
                format!("{} {terminals}", cx.t("core.panel.terminal"))
            }
            None => continue,
        };
        let group = t.group.clone();
        menu = menu.item(
            PopupMenuItem::new(label)
                .checked(ix == t.group.active_ix())
                .on_click(move |_, window, cx| group.select_tab(ix, window, cx)),
        );
    }
    menu.separator()
}

enum Label {
    Text(String),
    Terminal,
}

/// パネルの名前（タブの見出しと同じ言葉）。知らないものは None。
fn panel_label(workspace: &Entity<Workspace>, panel: &Arc<dyn BasePanelView>, cx: &App) -> Option<Label> {
    let view = panel.view();
    if view.clone().downcast::<terminal::TerminalView>().is_ok() {
        return Some(Label::Terminal);
    }
    if let Ok(e) = view.clone().downcast::<crate::extension_view::ExtensionPanel>() {
        return Some(Label::Text(e.read(cx).label(cx)));
    }
    if let Ok(e) = view.clone().downcast::<editor::EditorPanel>() {
        let name = e.read(cx).path().file_name()?.to_string_lossy().into_owned();
        return Some(Label::Text(name));
    }
    let w = workspace.read(cx);
    let id = view.entity_id();
    let key = if id == w.project.entity_id() {
        "core.panel.project"
    } else if id == w.search.entity_id() {
        "core.panel.search"
    } else if id == w.test_panel.entity_id() {
        "core.panel.test"
    } else if id == w.outline.entity_id() {
        "core.panel.outline"
    } else if id == w.problems.entity_id() {
        "core.panel.problems"
    } else if id == w.output.entity_id() {
        "core.panel.output"
    } else if id == w.debug_panel.entity_id() {
        "core.panel.debug"
    } else if id == w.agent_panel.entity_id() {
        "core.panel.agent"
    } else {
        return None;
    };
    Some(Label::Text(cx.t(key).to_string()))
}

/// 最大化・元に戻す（できるときだけ）。
fn zoom_item(menu: PopupMenu, t: &PanelMenuTarget, placement: DockPlacement, cx: &App) -> PopupMenu {
    if !t.can_zoom {
        return menu;
    }
    let key = match (t.zoomed, placement) {
        (true, _) => "core.panel-menu.restore",
        (false, DockPlacement::Center) => "core.panel-menu.maximize-editor",
        (false, _) => "core.panel-menu.maximize-panel",
    };
    let group = t.group.clone();
    let menu = if matches!(placement, DockPlacement::Center) {
        menu.separator()
    } else {
        menu
    };
    let menu = menu
        .item(PopupMenuItem::new(cx.t(key).to_string()).on_click(move |_, window, cx| group.toggle_zoom(window, cx)));
    if matches!(placement, DockPlacement::Center) {
        menu
    } else {
        menu.separator()
    }
}
