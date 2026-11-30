//! プロジェクトツリー（左ドック）。見えている行だけを描く仮想リスト。

use std::{path::PathBuf, sync::Arc, time::Duration};

use futures::StreamExt as _;
use gpui_kit::{
    App, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement as _, Styled, Task, UniformListScrollHandle, Window,
    assets::IconName,
    component::{
        Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        dock::{BasePanel, Panel, PanelEvent},
        h_flex,
        menu::ContextMenuExt as _,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use i18n::Translate as _;
use project::{EntryKind, ProjectTree, Row};
use remote::RemoteExt as _;
use theme::{Token, TokenColors as _};

/// `explorer.sort_order` に従って並べる。
fn sort_entries(entries: &mut [project::Entry], order: settings::SortOrder) {
    use settings::SortOrder;
    let name = |e: &project::Entry| (e.name.to_lowercase(), e.name.clone());
    let ext = |e: &project::Entry| {
        std::path::Path::new(&e.name)
            .extension()
            .map(|x| x.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let dir_first = |e: &project::Entry| e.kind != EntryKind::Dir;
    match order {
        SortOrder::Default => entries.sort_by_key(|e| (dir_first(e), name(e))),
        SortOrder::Mixed => entries.sort_by_key(name),
        SortOrder::FilesFirst => entries.sort_by_key(|e| (!dir_first(e), name(e))),
        SortOrder::Type => entries.sort_by_key(|e| (dir_first(e), ext(e), name(e))),
    }
}

/// 1 段の字下げ（`workbench.tree_indent`）。
fn tree_indent(cx: &App) -> f32 {
    settings::ActiveSettings::get(cx).workbench.tree_indent.clamp(4.0, 40.0)
}

/// インデントの縦線（VSCode と同じく、祖先のフォルダの矢印の真下に引く）。
fn indent_guides(depth: usize, cx: &App) -> Vec<gpui_kit::Div> {
    if !settings::ActiveSettings::get(cx).workbench.tree_indent_guides {
        return Vec::new();
    }
    let step = tree_indent(cx);
    (0..depth)
        .map(|level| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(8. + level as f32 * step + 7.))
                .w(px(1.))
                .bg(cx.token(Token::MutedForeground).opacity(0.4))
        })
        .collect()
}

/// フォルダの点の色を決めるときの強さ（衝突 > 削除 > 変更 > 追加）。
fn mark_rank(s: extension_host::FileState) -> u8 {
    use extension_host::FileState::*;
    match s {
        Conflicted => 5,
        Deleted => 4,
        Modified | Renamed => 3,
        Added | Untracked => 2,
        Ignored => 0,
    }
}

/// 状態の印（VSCode と同じ文字）と色。
fn mark_style(s: extension_host::FileState) -> (&'static str, Token) {
    use extension_host::FileState::*;
    match s {
        Modified => ("M", Token::HighlightModified),
        Added => ("A", Token::HighlightCreated),
        Untracked => ("U", Token::HighlightCreated),
        Deleted => ("D", Token::HighlightDeleted),
        Renamed => ("R", Token::HighlightInfo),
        Conflicted => ("!", Token::HighlightError),
        Ignored => ("", Token::MutedForeground),
    }
}

/// ツリーに並べる1行。
#[derive(Clone, Copy)]
enum Slot {
    Row(usize),
    /// 新しく作るものの名前を入れる行（深さ）。
    NewInput(usize),
}

pub enum ProjectPanelEvent {
    OpenFile(PathBuf),
    OpenFolderRequested,
    /// 名前を変えた（前, 後）。
    Renamed(PathBuf, PathBuf),
    /// ごみ箱に移した。
    Deleted(PathBuf),
    /// このフォルダでターミナルを開く。
    OpenTerminal(PathBuf),
}

pub struct ProjectPanel {
    focus: FocusHandle,
    pub(crate) tree: Option<ProjectTree>,
    rows: Arc<Vec<Row>>,
    pub(crate) selected: Option<PathBuf>,
    scroll: UniformListScrollHandle,
    /// ファイルの状態（Git など、Extension が付ける）。
    marks: std::collections::HashMap<PathBuf, extension_host::FileState>,
    /// 状態のあるファイルを含むフォルダ（点を付ける）と、その中で一番目立たせる状態。
    marked_dirs: std::collections::HashMap<PathBuf, extension_host::FileState>,
    /// 共同開発: ほかの人がいるファイル（人の番号と名前、番号順）。
    presence: std::collections::HashMap<PathBuf, Vec<(u64, String)>>,
    /// その人たちがいるファイルを含むフォルダ（閉じているときに印を出す）と、人とファイル。
    presence_dirs: std::collections::HashMap<PathBuf, Vec<(u64, String, PathBuf)>>,
    /// 右クリックした項目（パス, フォルダか）。
    context_target: Option<(PathBuf, bool)>,
    /// ツリーの中で入力している名前（新しいファイル・フォルダ、名前の変更）。
    pub(crate) editing: Option<crate::project_actions::Edit>,
    _watch_task: Option<Task<()>>,
    /// 読み込みを待って見せるファイル（explorer.auto_reveal）。
    pending_reveal: Option<PathBuf>,
    _settings: gpui_kit::Subscription,
}

impl ProjectPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // 除外や並びの設定が変わったら、読み込んであるフォルダを読み直す。
        let key = |cx: &App| {
            let s = settings::ActiveSettings::get(cx);
            (s.files.exclude.clone(), s.explorer.sort_order)
        };
        let mut last = key(cx);
        let settings_sub = cx.observe_global::<settings::ActiveSettings>(move |this, cx| {
            let now = key(cx);
            if now != last {
                last = now;
                this.reload_all(cx);
            }
            cx.notify();
        });
        ProjectPanel {
            _settings: settings_sub,
            pending_reveal: None,
            focus: cx.focus_handle(),
            tree: None,
            rows: Arc::new(Vec::new()),
            selected: None,
            scroll: UniformListScrollHandle::new(),
            context_target: None,
            marks: Default::default(),
            presence: Default::default(),
            presence_dirs: Default::default(),
            marked_dirs: Default::default(),
            editing: None,
            _watch_task: None,
        }
    }

    pub fn root(&self) -> Option<PathBuf> {
        self.tree.as_ref().map(|t| t.root().to_path_buf())
    }

    pub fn set_root(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if let Some(old) = self.tree.take() {
            let client = cx.remote();
            for d in old.loaded_dirs() {
                client.unwatch(d);
            }
        }
        let (tree, to_load) = ProjectTree::new(root);
        self.rows = tree.rows();
        self.tree = Some(tree);
        self.selected = None;
        let client = cx.remote();
        let mut rx = client.subscribe_where(|e| matches!(e, remote::Event::DirChanged(_)));
        // 変更通知は 100ms まとめてから、該当フォルダだけを読み直す。
        self._watch_task = Some(cx.spawn(async move |this, cx| {
            while let Some(first) = rx.next().await {
                let mut dirs = Vec::new();
                let mut push = |e: remote::Event| {
                    if let remote::Event::DirChanged(d) = e {
                        dirs.push(remote::unwire(&d));
                    }
                };
                push(first);
                cx.background_executor().timer(Duration::from_millis(100)).await;
                while let Ok(e) = rx.try_recv() {
                    push(e);
                }
                dirs.sort();
                dirs.dedup();
                let ok = this.update(cx, |this, cx| {
                    for d in dirs {
                        if this.tree.as_mut().is_some_and(|t| t.invalidate(&d)) {
                            this.load(d, cx);
                        }
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
        }));
        self.load(to_load, cx);
        cx.notify();
    }

    /// ファイルの状態を置き換える。
    pub fn set_marks(
        &mut self,
        marks: std::collections::HashMap<PathBuf, extension_host::FileState>,
        cx: &mut Context<Self>,
    ) {
        use extension_host::FileState;
        let mut dirs: std::collections::HashMap<PathBuf, FileState> = Default::default();
        let root = self.root();
        for (path, state) in &marks {
            if *state == FileState::Ignored {
                continue;
            }
            for dir in path.ancestors().skip(1) {
                if root.as_deref().is_some_and(|r| !dir.starts_with(r)) {
                    break;
                }
                let e = dirs.entry(dir.to_path_buf()).or_insert(*state);
                if mark_rank(*state) > mark_rank(*e) {
                    *e = *state;
                }
            }
        }
        self.marks = marks;
        self.marked_dirs = dirs;
        cx.notify();
    }

    /// 共同開発: ほかの人がいるファイルを置き換える。
    pub fn set_presence(
        &mut self,
        presence: std::collections::HashMap<PathBuf, Vec<(u64, String)>>,
        cx: &mut Context<Self>,
    ) {
        let root = self.root();
        let mut dirs: std::collections::HashMap<PathBuf, Vec<(u64, String, PathBuf)>> = Default::default();
        for (path, people) in &presence {
            for dir in path.ancestors().skip(1) {
                if root.as_deref().is_some_and(|r| !dir.starts_with(r)) {
                    break;
                }
                let list = dirs.entry(dir.to_path_buf()).or_default();
                for (id, name) in people {
                    if !list.iter().any(|(i, _, _)| i == id) {
                        list.push((*id, name.clone(), path.clone()));
                    }
                }
            }
        }
        for list in dirs.values_mut() {
            list.sort_by_key(|(id, _, _)| *id);
        }
        self.presence = presence;
        self.presence_dirs = dirs;
        cx.notify();
    }

    /// 行に付ける、人の印（3 人まで少し重ねる）。マウスを乗せると、全員の名前（フォルダはファイルも）。
    fn render_presence(&self, row: &Row, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        use gpui_kit::component::tooltip::Tooltip;
        let people: Vec<(u64, String, Option<String>)> = if row.kind == EntryKind::Dir {
            // 開いているフォルダは、中のファイルに出す。
            if row.expanded {
                return None;
            }
            self.presence_dirs
                .get(&row.path)?
                .iter()
                .map(|(id, name, file)| {
                    let rel = file.strip_prefix(&row.path).unwrap_or(file).display().to_string();
                    (*id, name.clone(), Some(rel))
                })
                .collect()
        } else {
            self.presence
                .get(&row.path)?
                .iter()
                .map(|(id, name)| (*id, name.clone(), None))
                .collect()
        };
        if people.is_empty() {
            return None;
        }
        // 輪の中に頭文字（Git の印の小さな点・文字と見分けがつくように）。重なっても見えるよう、中は木の背景色で塗る。
        let back = cx.token(Token::SidebarBackground);
        let marks = people.iter().take(3).enumerate().map(|(i, (id, name, _))| {
            let initial: String = name
                .chars()
                .next()
                .map(|c| c.to_uppercase().collect())
                .unwrap_or_default();
            let color = editor::peer_color(*id, cx);
            div()
                .size(px(16.))
                .flex_none()
                .rounded_full()
                .border_2()
                .border_color(color)
                .bg(back)
                .when(i > 0, |d| d.ml(px(-5.)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(9.))
                .font_weight(gpui_kit::FontWeight::BOLD)
                .text_color(color)
                .child(initial)
        });
        let list: Vec<(gpui_kit::Hsla, String, Option<String>)> = people
            .iter()
            .map(|(id, name, file)| (editor::peer_color(*id, cx), name.clone(), file.clone()))
            .collect();
        let muted = cx.token(Token::MutedForeground);
        Some(
            h_flex()
                .id(SharedString::from(format!("presence-{}", row.path.display())))
                .flex_none()
                .children(marks)
                .tooltip(move |window, cx| {
                    let list = list.clone();
                    Tooltip::element(move |_, _| {
                        v_flex().gap_1().children(list.iter().map(|(color, name, file)| {
                            h_flex()
                                .gap_2()
                                .child(div().size(px(8.)).rounded_full().bg(*color))
                                .child(name.clone())
                                .children(file.clone().map(|f| div().text_color(muted).child(f)))
                        }))
                    })
                    .build(window, cx)
                })
                .into_any_element(),
        )
    }

    /// フォルダを開く（閉じていれば。読み込みが要れば読む）。
    pub(crate) fn expand(&mut self, dir: &std::path::Path, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.as_mut() else { return };
        if dir == tree.root() || tree.is_expanded(dir) {
            return;
        }
        if let Some(to_load) = tree.toggle(dir) {
            self.load(to_load, cx);
        }
        if let Some(t) = &self.tree {
            self.rows = t.rows();
        }
    }

    /// ファイルをツリーで見せる（途中のフォルダを開き、選んで、見える所までスクロールする）。
    pub(crate) fn reveal(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(root) = self.root() else { return };
        if !path.starts_with(&root) || self.selected.as_ref() == Some(&path) {
            return;
        }
        let mut dirs: Vec<PathBuf> = path
            .ancestors()
            .skip(1)
            .take_while(|d| d.starts_with(&root))
            .map(PathBuf::from)
            .collect();
        dirs.reverse();
        for d in dirs {
            self.expand(&d, cx);
        }
        self.selected = Some(path.clone());
        self.pending_reveal = Some(path);
        self.scroll_to_pending();
        cx.notify();
    }

    /// 見せたいファイルの行ができていれば、そこまでスクロールする。
    fn scroll_to_pending(&mut self) {
        let Some(path) = &self.pending_reveal else { return };
        if let Some(ix) = self.rows.iter().position(|r| &r.path == path) {
            self.scroll.scroll_to_item(ix, gpui_kit::ScrollStrategy::Center);
            self.pending_reveal = None;
        }
    }

    /// 表示する行（ツリーの行と、新しく作るときの入力欄の行）。名前の変更はその行の中で入力する。
    fn slots(&self) -> Vec<Slot> {
        let mut out: Vec<Slot> = (0..self.rows.len()).map(Slot::Row).collect();
        if let Some(edit) = &self.editing
            && edit.kind != crate::project_actions::EditKind::Rename
        {
            let parent = self.rows.iter().position(|r| r.path == edit.dir);
            let depth = parent.map_or(1, |p| self.rows[p].depth + 1);
            out.insert(parent.map_or(0, |p| p + 1), Slot::NewInput(depth));
        }
        out
    }

    /// 名前を入れる行（新しく作るとき）。
    fn render_input_row(
        &self,
        ix: usize,
        depth: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let Some(edit) = &self.editing else {
            return div().into_any_element();
        };
        let folder = edit.kind == crate::project_actions::EditKind::NewFolder;
        h_flex()
            .id(("new", ix))
            .relative()
            .children(indent_guides(depth, cx))
            .h(px(24.))
            .w_full()
            .pl(px(8. + depth as f32 * tree_indent(cx)))
            .pr_2()
            .gap_1()
            .child(div().w(px(14.)).flex_none())
            .child(
                Icon::new(if folder { IconName::Folder } else { IconName::FileCode })
                    .small()
                    .text_color(cx.token(if folder {
                        Token::SidebarForeground
                    } else {
                        Token::ListHighlightForeground
                    })),
            )
            .child(self.render_edit_input(window, cx))
            .into_any_element()
    }

    /// 入力欄そのもの（Esc で取り消す）。
    fn render_edit_input(&self, window: &Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(edit) = &self.editing else {
            return div().into_any_element();
        };
        div()
            .flex_1()
            .min_w_0()
            .relative()
            .on_key_down(cx.listener(|this, e: &gpui_kit::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.cancel_edit(cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                editor::fields::input(&edit.input, window, cx)
                    .xsmall()
                    .when(edit.error.is_some(), |i| {
                        i.border_color(cx.token(Token::HighlightError))
                    }),
            )
            // 誤りは入力欄のすぐ下に、下の行に重ねて出す（VSCode と同じ。長い文は折り返す）。
            .when_some(edit.error.clone(), |d, message| {
                d.child(gpui_kit::deferred(
                    div()
                        .absolute()
                        .top(px(21.))
                        .left_0()
                        .right_0()
                        .px_2()
                        .py_1()
                        .border_1()
                        .border_color(cx.token(Token::HighlightError))
                        .bg(cx.token(Token::SidebarBackground))
                        .text_xs()
                        .text_color(cx.token(Token::Foreground))
                        .child(message),
                ))
            })
            .into_any_element()
    }

    /// フォルダを読み直す（右クリックの操作の後。ファイルの監視より早く見せるため）。
    pub(crate) fn refresh_dir(&mut self, dir: &std::path::Path, cx: &mut Context<Self>) {
        if self.tree.as_mut().is_some_and(|t| t.invalidate(dir)) {
            self.load(dir.to_path_buf(), cx);
        }
    }

    /// フォルダの直下をバックグラウンドで読み、結果を反映する。
    fn load(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let read = {
            let read = cx.remote().read_dir(&dir);
            async move { read.await.map_err(std::io::Error::other) }
        };
        cx.spawn(async move |this, cx| {
            let result = read.await;
            this.update(cx, |this, cx| {
                let result = result.map(|entries| this.arrange(entries, cx));
                let ok = result.is_ok();
                if let Some(tree) = this.tree.as_mut() {
                    tree.set_children(&dir, result);
                    this.rows = tree.rows();
                }
                this.scroll_to_pending();
                if ok {
                    cx.remote().watch(&dir);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 設定（`files.exclude`、`explorer.sort_order`）に合わせて、出すものと並びを決める。
    fn arrange(&self, mut entries: Vec<project::Entry>, cx: &App) -> Vec<project::Entry> {
        let s = settings::ActiveSettings::get(cx);
        if let Some(root) = self.root() {
            let ex = project::Excludes::new(&s.files.exclude);
            entries.retain(|e| {
                let rel = e.path.strip_prefix(&root).unwrap_or(&e.path);
                !ex.is_excluded(&rel.to_string_lossy().replace('\\', "/"))
            });
        }
        sort_entries(&mut entries, s.explorer.sort_order);
        entries
    }

    /// 読み込んであるフォルダをすべて読み直す（並びや除外の設定が変わったとき）。
    fn reload_all(&mut self, cx: &mut Context<Self>) {
        let dirs: Vec<PathBuf> = self
            .tree
            .as_ref()
            .map(|t| t.loaded_dirs().map(PathBuf::from).collect())
            .unwrap_or_default();
        for d in dirs {
            self.refresh_dir(&d, cx);
        }
    }

    fn click(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix).cloned() else { return };
        self.selected = Some(row.path.clone());
        match row.kind {
            EntryKind::Dir => {
                if let Some(to_load) = self.tree.as_mut().and_then(|t| t.toggle(&row.path)) {
                    self.load(to_load, cx);
                }
                if let Some(t) = &self.tree {
                    self.rows = t.rows();
                }
            }
            EntryKind::File => cx.emit(ProjectPanelEvent::OpenFile(row.path)),
        }
        cx.notify();
    }

    fn render_row(&self, ix: usize, row: &Row, window: &Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let selected = self.selected.as_ref() == Some(&row.path);
        let is_dir = row.kind == EntryKind::Dir;
        let mark = self.marks.get(&row.path).copied();
        let presence = self.render_presence(row, cx);
        let dir_mark = if is_dir {
            self.marked_dirs.get(&row.path).copied()
        } else {
            None
        };
        let chevron = if is_dir {
            Some(if row.expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
        } else {
            None
        };
        let (icon, icon_color) = match (is_dir, row.expanded) {
            (true, true) => (Icon::new(IconName::FolderOpen), Token::SidebarForeground),
            (true, false) => (Icon::new(IconName::Folder), Token::SidebarForeground),
            _ => {
                let (path, color) = file_icon(&row.name);
                (Icon::default().path(path), color)
            }
        };
        h_flex()
            .id(ix)
            .relative()
            .children(indent_guides(row.depth, cx))
            .h(px(24.))
            .w_full()
            .pl(px(8. + row.depth as f32 * tree_indent(cx)))
            .pr_2()
            .gap_1()
            .border_l_2()
            .border_color(if selected {
                cx.token(Token::ListActiveBorder)
            } else {
                cx.token(Token::TabBackground)
            })
            .when(selected, |d| d.bg(cx.token(Token::ListActiveBackground)))
            .when(!selected, |d| d.hover(|d| d.bg(cx.token(Token::ListHoverBackground))))
            .child(div().w(px(14.)).flex_none().when_some(chevron, |d, c| {
                d.child(Icon::new(c).size(px(14.)).text_color(cx.token(Token::MutedForeground)))
            }))
            .child(icon.small().text_color(cx.token(icon_color)))
            .map(|d| {
                // 名前を変えている行は、名前の代わりに入力欄を出す。
                let renaming = self.editing.as_ref().is_some_and(|e| {
                    e.kind == crate::project_actions::EditKind::Rename && e.target.as_ref() == Some(&row.path)
                });
                if renaming {
                    return d.child(self.render_edit_input(window, cx));
                }
                // 名前のすぐ後ろに、ほかの人の印（右端は Git の印だけにする）。
                d.child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_sm()
                                .when(row.depth == 0, |d| d.font_weight(gpui_kit::FontWeight::MEDIUM))
                                .text_color(match mark.or(dir_mark) {
                                    Some(m) => cx.token(mark_style(m).1),
                                    None if selected => cx.token(Token::SidebarAccentForeground),
                                    None => cx.token(Token::SidebarForeground),
                                })
                                .child(SharedString::from(row.name.clone())),
                        )
                        .children(presence),
                )
            })
            // 右端の印: ファイルは状態の文字、フォルダは中に変更があれば点。
            .when_some(mark.filter(|m| *m != extension_host::FileState::Ignored), |d, m| {
                let (letter, token) = mark_style(m);
                d.child(
                    div()
                        .w(px(14.))
                        .flex_none()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(cx.token(token))
                        .child(letter),
                )
            })
            .when_some(dir_mark.filter(|_| is_dir), |d, m| {
                d.child(
                    div()
                        .size(px(6.))
                        .mr(px(4.))
                        .flex_none()
                        .rounded_full()
                        .bg(cx.token(mark_style(m).1)),
                )
            })
            .when(row.loading, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(cx.token(Token::MutedForeground))
                        .child(cx.t("core.project.loading")),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| this.click(ix, cx)))
            .on_mouse_down(gpui_kit::MouseButton::Right, {
                let path = row.path.clone();
                cx.listener(move |this, _, _, _| this.context_target = Some((path.clone(), is_dir)))
            })
            .into_any_element()
    }

    fn render_empty(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .p_6()
            .child(
                Icon::new(IconName::Folder)
                    .size(px(32.))
                    .text_color(cx.token(Token::MutedForeground)),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .text_color(cx.token(Token::SidebarForeground))
                    .child(cx.t("core.project.empty-title")),
            )
            .child(
                div()
                    .text_xs()
                    .text_center()
                    .text_color(cx.token(Token::MutedForeground))
                    .child(cx.t("core.project.empty-body")),
            )
            .child(
                Button::new("open-folder")
                    .primary()
                    .label(cx.t("core.project.open-folder"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ProjectPanelEvent::OpenFolderRequested))),
            )
    }
}

impl EventEmitter<PanelEvent> for ProjectPanel {}
impl EventEmitter<ProjectPanelEvent> for ProjectPanel {}

impl Focusable for ProjectPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for ProjectPanel {
    fn panel_name(&self) -> &'static str {
        "nucleus.project"
    }

    fn closable(&self, _: &App) -> bool {
        false
    }
}

impl Panel for ProjectPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .child(
                Icon::new(IconName::ListTree)
                    .small()
                    .text_color(cx.token(Token::ListHighlightForeground)),
            )
            .child(cx.t("core.panel.project"))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for ProjectPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if self.tree.is_none() {
            self.render_empty(cx).into_any_element()
        } else {
            let rows = self.rows.clone();
            let slots = self.slots();
            uniform_list(
                "project-tree",
                slots.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                    let mut items = Vec::with_capacity(range.len());
                    for ix in range {
                        items.push(match slots[ix] {
                            Slot::Row(r) => this.render_row(r, &rows[r], window, cx),
                            Slot::NewInput(depth) => this.render_input_row(ix, depth, window, cx),
                        });
                    }
                    items
                }),
            )
            .track_scroll(&self.scroll)
            .size_full()
            .pt_1()
            .into_any_element()
        };
        // 右クリックメニューはパネル全体に1つ付け、どの行で押したかを覚えておく
        // （仮想リストの行の中に付けると、メニューのクリックが届かない）。
        let this = cx.entity().downgrade();
        let focus = self.focus.clone();
        div()
            .id("project-panel")
            .track_focus(&self.focus)
            .on_action(
                cx.listener(|this, a: &crate::project_actions::TreeAction, window, cx| this.tree_action(a, window, cx)),
            )
            // 行より先に呼ばれるので、空いているところで押したらルートを対象にする。
            .capture_any_mouse_down(cx.listener(|this, e: &gpui_kit::MouseDownEvent, _, _| {
                if e.button == gpui_kit::MouseButton::Right {
                    this.context_target = this.root().map(|r| (r, true));
                }
            }))
            .size_full()
            .bg(cx.token(Token::SidebarBackground))
            .child(body)
            .context_menu(move |m, _, cx| {
                let target = this.upgrade().and_then(|p| p.read(cx).context_target.clone());
                match target {
                    Some((path, is_dir)) => {
                        let is_root = this.upgrade().and_then(|p| p.read(cx).root()).as_ref() == Some(&path);
                        crate::project_actions::menu(m.action_context(focus.clone()), &path, is_dir, is_root, cx)
                    }
                    None => m,
                }
            })
    }
}

/// ファイルの種類ごとのアイコンと色（名前の拡張子から）。
pub(crate) fn file_icon(name: &str) -> (&'static str, Token) {
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match (lower.as_str(), ext) {
        ("cargo.lock" | "package-lock.json" | "yarn.lock" | "pnpm-lock.yaml" | "go.sum", _) | (_, "lock") => {
            ("icons/file-lock.svg", Token::MutedForeground)
        }
        (".gitignore" | ".gitattributes" | ".editorconfig" | ".env" | "dockerfile" | "makefile", _) => {
            ("icons/file-cog.svg", Token::MutedForeground)
        }
        ("license" | "license.md" | "license.txt", _) => ("icons/file-badge.svg", Token::TerminalAnsiYellow),
        (_, "md" | "markdown" | "mdx") => ("icons/file-text.svg", Token::TerminalAnsiBlue),
        (_, "txt" | "log" | "rst") => ("icons/file-text.svg", Token::MutedForeground),
        (_, "json" | "jsonc" | "json5") => ("icons/file-braces.svg", Token::TerminalAnsiYellow),
        (_, "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "xml") => {
            ("icons/file-cog.svg", Token::TerminalAnsiCyan)
        }
        (_, "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico" | "bmp") => {
            ("icons/file-image.svg", Token::TerminalAnsiMagenta)
        }
        (_, "zip" | "gz" | "tgz" | "tar" | "7z" | "rar" | "xz") => {
            ("icons/file-archive.svg", Token::TerminalAnsiYellow)
        }
        (_, "sh" | "bash" | "zsh" | "ps1" | "bat" | "cmd" | "fish") => {
            ("icons/file-terminal.svg", Token::TerminalAnsiGreen)
        }
        (_, "csv" | "tsv" | "xlsx") => ("icons/file-spreadsheet.svg", Token::TerminalAnsiGreen),
        (_, "mp3" | "wav" | "ogg" | "flac") => ("icons/file-music.svg", Token::TerminalAnsiMagenta),
        (_, "mp4" | "mov" | "webm" | "mkv") => ("icons/file-video-camera.svg", Token::TerminalAnsiMagenta),
        (_, "pdf") => ("icons/file-text.svg", Token::TerminalAnsiRed),
        (_, "rs") => ("icons/file-code.svg", Token::TerminalAnsiRed),
        (_, "go") => ("icons/file-code.svg", Token::TerminalAnsiCyan),
        (_, "py" | "pyi") => ("icons/file-code.svg", Token::TerminalAnsiBlue),
        (_, "js" | "mjs" | "cjs" | "jsx") => ("icons/file-code.svg", Token::TerminalAnsiYellow),
        (_, "ts" | "mts" | "cts" | "tsx") => ("icons/file-code.svg", Token::TerminalAnsiBlue),
        (_, "html" | "htm") => ("icons/file-code.svg", Token::TerminalAnsiRed),
        (_, "css" | "scss" | "sass" | "less") => ("icons/file-code.svg", Token::TerminalAnsiMagenta),
        (_, "c" | "h" | "cpp" | "hpp" | "cc" | "cxx") => ("icons/file-code.svg", Token::TerminalAnsiBlue),
        _ => ("icons/file-code.svg", Token::ListHighlightForeground),
    }
}

#[cfg(test)]
mod file_icon_tests {
    use super::*;

    #[test]
    fn picks_icons_by_name() {
        assert_eq!(file_icon("Cargo.lock").0, "icons/file-lock.svg");
        assert_eq!(file_icon("README.md").0, "icons/file-text.svg");
        assert_eq!(file_icon("photo.PNG").0, "icons/file-image.svg");
        assert_eq!(file_icon("main.rs").0, "icons/file-code.svg");
        assert_eq!(file_icon("noext").0, "icons/file-code.svg");
    }
}
