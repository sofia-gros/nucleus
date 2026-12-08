//! ワークスペース（メインウィンドウ）: TitleBar / DockArea / StatusBar と、ファイルを開く流れ。

mod agent;
#[cfg(not(target_family = "wasm"))]
mod app_update;
/// ブラウザ版には本体の更新はない（サーバーを入れ替える）。
#[cfg(target_family = "wasm")]
mod app_update {
    use gpui_kit::{App, Context, Window};

    pub fn init(_: &mut App) {}

    pub(crate) fn title_button(_: &App) -> Option<(String, String)> {
        None
    }

    impl crate::Workspace {
        pub(crate) fn check_app_update(&mut self, _: &mut Window, _: &mut Context<Self>) {}
        pub(crate) fn update_app(&mut self, _: &mut Window, _: &mut Context<Self>) {}
    }
}
mod assets;
mod backup;
mod close;
pub mod collab;
mod commands;
mod debug;
mod diff_views;
mod ext_images;
mod ext_lang;
mod ext_tabs;
mod extension_bridge;
mod extension_view;
mod extensions_page;
mod finder;
mod formatters;
#[cfg(not(target_family = "wasm"))]
mod grammars;
mod keymap;
mod language_support;
mod local_history;
mod lsp_actions;
mod lsp_extra;
mod lsp_hierarchy;
mod lsp_lens;
mod tasks;
mod trust;
mod zen;
pub use local_history::ShowLocalHistory;
pub use lsp_hierarchy::{ShowIncomingCalls, ShowOutgoingCalls, ShowSubtypes, ShowSupertypes};
pub use lsp_lens::RunCodeLens;
pub use tasks::{ConfigureTasks, RerunLastTask, RunBuildTask, RunTask, RunTestTask, TerminateTask};
pub use trust::ManageWorkspaceTrust;
pub use zen::ToggleZenMode;
mod menus;
mod navigation;
pub use navigation::{NavigateBack, NavigateForward};
mod outline;
mod output;
mod palette;
mod panel_menu;
mod panels;
mod preview;
mod problems;
mod project_actions;
mod project_panel;
mod project_search;
mod prompt;
mod quick_diff;
mod recent;
mod recommend;
mod search_panel;
mod session;
mod settings_page;
mod settings_sync;
mod tab_menu;
mod testing;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use editor::{EditorEvent, EditorPanel, LoadError};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement,
    KeyBinding, ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement as _, Styled,
    Subscription, Task, WeakEntity, Window, WindowBounds, WindowOptions, actions,
    assets::IconName,
    component::{
        Icon, Sizable as _, TitleBar, WindowExt as _,
        button::{Button, ButtonVariants as _},
        dock::{DockArea, DockLayout, DockPlacement, DockSkin, PanelId, panel_handle},
        h_flex,
        notification::Notification,
        status_bar::StatusBar,
        v_flex,
    },
    div, px, size,
};
use i18n::Translate as _;
use remote::RemoteExt as _;
use theme::{Token, TokenColors as _};

#[cfg(target_family = "wasm")]
pub use assets::ASSET_ORIGIN;
pub use assets::{Assets, fonts};
use palette::{Palette, PaletteKind};
use panels::{CorePanel, PanelKind};
use project_panel::{ProjectPanel, ProjectPanelEvent};

actions!(
    workspace,
    [
        ToggleLeftDock,
        ToggleBottomDock,
        ToggleRightDock,
        OpenFolder,
        Quit,
        CommandPalette,
        FindFile,
        CloseActiveEditor,
        SaveActiveEditor,
        SearchInActiveEditor,
        ToggleTheme,
        SelectTheme,
        SelectIconTheme,
        SelectSyntaxTheme,
        SelectLanguage,
        OpenSettings,
        OpenWorkspaceSettings,
        NewTerminal,
        ToggleTerminal,
        ToggleAgentPanel,
        ProjectSearch,
        OpenExtensions,
        OpenSettingsJson,
        UpdateApp,
        OpenCollab,
        GoToLine,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        OpenKeybindings,
        CloseAllEditors,
        CloseOtherEditors,
        ReopenClosedEditor,
        RenameSymbol,
        FindReferences,
        GoToSymbol,
        FormatDocument,
        FindWorkspaceSymbol,
        ToggleWordWrap,
        SaveAll,
        SaveAs,
        OpenPreview,
        NextTab,
        PreviousTab,
        NextProblem,
        PreviousProblem,
    ]
);

const CONTEXT: &str = "Workspace";

/// これより狭い画面（論理ピクセル）は、スマホなどの表示にする。
const NARROW_WIDTH: f32 = 720.0;

impl Workspace {
    /// 開いているファイルのあるフォルダが変わったら、そのファイルのタブに確かめさせる。
    fn watch_open_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use futures::StreamExt as _;
        let mut rx = cx
            .remote()
            .subscribe_where(|e| matches!(e, remote::Event::DirChanged(_)));
        cx.spawn_in(window, async move |this, cx| {
            while let Some(remote::Event::DirChanged(dir)) = rx.next().await {
                let dir = remote::unwire(&dir);
                let ok = this.update_in(cx, |this, window, cx| {
                    let editors: Vec<_> = this
                        .editors
                        .iter()
                        .filter(|(p, _)| p.parent() == Some(dir.as_path()))
                        .filter_map(|(_, e)| e.upgrade())
                        .collect();
                    for e in editors {
                        e.update(cx, |e, cx| e.check_disk(window, cx));
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}

/// 共同開発で、ほかの人のところに入っているか（持ち主の設定・セッション・最近の一覧には書かない）。
pub(crate) fn is_guest(cx: &App) -> bool {
    cx.host_info().me.is_some()
}

pub fn init(cx: &mut App) {
    app_update::init(cx);
    tab_menu::init(cx);
    panel_menu::init(cx);
    editor::init(cx);
    // 文法を借りる言語（`jsx`）。拡張機能の文法は読み込みが終わってから登録する。
    #[cfg(not(target_family = "wasm"))]
    grammars::register(&[]);
    prompt::init(cx);
    terminal::init(cx);
    cx.bind_keys([
        KeyBinding::new("ctrl-b", ToggleLeftDock, Some(CONTEXT)),
        KeyBinding::new("ctrl-j", ToggleBottomDock, Some(CONTEXT)),
        KeyBinding::new("ctrl-alt-b", ToggleRightDock, Some(CONTEXT)),
        KeyBinding::new("ctrl-o", OpenFolder, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-p", CommandPalette, Some(CONTEXT)),
        KeyBinding::new("f1", CommandPalette, Some(CONTEXT)),
        KeyBinding::new("ctrl-p", FindFile, Some(CONTEXT)),
        KeyBinding::new("ctrl-g", GoToLine, Some(CONTEXT)),
        KeyBinding::new("f2", RenameSymbol, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-o", GoToSymbol, Some(CONTEXT)),
        KeyBinding::new("shift-alt-f", FormatDocument, Some(CONTEXT)),
        KeyBinding::new("ctrl-t", FindWorkspaceSymbol, Some(CONTEXT)),
        KeyBinding::new("alt-z", ToggleWordWrap, Some(CONTEXT)),
        KeyBinding::new("ctrl-k s", SaveAll, Some(CONTEXT)),
        // 集中モード（VS Code と同じ）。
        KeyBinding::new("ctrl-k z", ToggleZenMode, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-s", SaveAs, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-v", OpenPreview, Some(CONTEXT)),
        KeyBinding::new("ctrl-tab", NextTab, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, Some(CONTEXT)),
        KeyBinding::new("ctrl-pagedown", NextTab, Some(CONTEXT)),
        KeyBinding::new("ctrl-pageup", PreviousTab, Some(CONTEXT)),
        KeyBinding::new("f8", NextProblem, Some(CONTEXT)),
        KeyBinding::new("shift-f8", PreviousProblem, Some(CONTEXT)),
        KeyBinding::new("shift-f12", FindReferences, Some(CONTEXT)),
        // 呼び出し元（VS Code の「呼び出し階層を表示」と同じキー）。
        KeyBinding::new("shift-alt-h", ShowIncomingCalls, Some(CONTEXT)),
        KeyBinding::new("ctrl-=", ZoomIn, Some(CONTEXT)),
        KeyBinding::new("ctrl-+", ZoomIn, Some(CONTEXT)),
        KeyBinding::new("ctrl--", ZoomOut, Some(CONTEXT)),
        KeyBinding::new("ctrl-0", ZoomReset, Some(CONTEXT)),
        KeyBinding::new("ctrl-n", menus::NewFile, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-f", ProjectSearch, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-x", OpenExtensions, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-b", RunBuildTask, Some(CONTEXT)),
        KeyBinding::new("ctrl-w", CloseActiveEditor, Some(CONTEXT)),
        KeyBinding::new("ctrl-s", SaveActiveEditor, Some(CONTEXT)),
        KeyBinding::new("ctrl-,", OpenSettings, Some(CONTEXT)),
        KeyBinding::new("ctrl-`", ToggleTerminal, Some(CONTEXT)),
        // 日本語キーボードの VS Code と同じ（` は Shift+@ の位置にあるので Ctrl+@）。
        KeyBinding::new("ctrl-@", ToggleTerminal, Some(CONTEXT)),
        // AI パネル（VS Code のチャットと同じキー）。
        KeyBinding::new("ctrl-alt-i", ToggleAgentPanel, Some(CONTEXT)),
        // カーソルの履歴: 戻る・進む（Windows・Linux は Alt+←/→、macOS は Ctrl+- / Ctrl+Shift+-。VS Code と同じ）。
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("alt-left", NavigateBack, Some(CONTEXT)),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("alt-right", NavigateForward, Some(CONTEXT)),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl--", NavigateBack, Some(CONTEXT)),
        #[cfg(target_os = "macos")]
        KeyBinding::new("ctrl-shift--", NavigateForward, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-`", NewTerminal, Some(CONTEXT)),
        KeyBinding::new("ctrl-~", NewTerminal, Some(CONTEXT)),
        // VS Code と同じく、Ctrl+Shift+T は閉じたタブを開き直す（新しいターミナルは Ctrl+Shift+`）。
        KeyBinding::new("ctrl-shift-t", ReopenClosedEditor, Some(CONTEXT)),
        KeyBinding::new("ctrl-k ctrl-w", CloseAllEditors, Some(CONTEXT)),
        KeyBinding::new("ctrl-q", Quit, None),
    ]);
    cx.bind_keys(debug::key_bindings(CONTEXT));
    cx.on_action(|_: &Quit, cx| cx.quit());
    recent::init(cx);
}

/// メインウィンドウを開く。`paths` はフォルダかファイル（起動時の引数）。
/// 設定を読み込んで反映する（ウィンドウを開く前に呼ぶ）。読めなかった層のエラーを返す。
pub fn init_settings(cx: &mut App) -> Vec<String> {
    settings_sync::init(cx)
}

/// Extension の読み込み（段階1: データ系の権限）を始める。終わるとテーマや言語の対応付けを反映し直す。
pub fn start_extensions(cx: &mut App) {
    let disabled = settings::ActiveSettings::get(cx).disabled_extensions.clone();
    cx.observe_global::<extension_host::ExtensionStore>(settings_sync::on_extensions_changed)
        .detach();
    extension_host::start(disabled, cx);
}

/// メインウィンドウを開く。`paths` が空なら、設定に従って前回のセッションを復元する。
pub fn open_main_window(paths: Vec<PathBuf>, cx: &mut App) -> anyhow::Result<()> {
    let session = (paths.is_empty() && settings::ActiveSettings::get(cx).restore_session)
        .then(|| session::load(cx))
        .flatten();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(1440.), px(900.)), cx)),
        window_min_size: Some(size(px(800.), px(500.))),
        ..TitleBar::window_options()
    };
    // 最初に開くもの（コマンドラインのパス）は、ウィンドウを開く前にホストで確かめておく。
    // フォルダが先に決まっていれば、ターミナルもそのフォルダで始まる。
    // （ブラウザ版はコマンドラインのパスがなく、待つこともできないので、前回のルートをそのまま使う。）
    #[cfg(not(target_family = "wasm"))]
    let (resolved, session) = {
        let client = cx.remote();
        let resolved: Vec<(PathBuf, bool)> = paths
            .into_iter()
            .map(|p| futures::executor::block_on(client.resolve(&p)).unwrap_or_else(|_| (simplify_path(p), false)))
            .collect();
        let session = session.map(|mut s| {
            if let Some(root) = s.root.take() {
                s.root = futures::executor::block_on(client.resolve(&root))
                    .ok()
                    .filter(|(_, d)| *d)
                    .map(|(p, _)| p);
            }
            s
        });
        (resolved, session)
    };
    #[cfg(target_family = "wasm")]
    let resolved: Vec<(PathBuf, bool)> = paths.into_iter().map(|p| (p, true)).collect();
    gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| {
            let mut ws = Workspace::new(window, cx);
            for (p, is_dir) in resolved {
                ws.open_resolved(p, is_dir, window, cx);
            }
            if let Some(session) = session {
                ws.restore_session(session, window, cx);
            }
            if ws.project.read(cx).root().is_none() {
                ws.evaluate_trust(window, cx);
            }
            ws.watch_settings(window, cx);
            ws
        })
    })?;
    Ok(())
}

pub struct Workspace {
    focus: FocusHandle,
    dock_area: Entity<DockArea>,
    project: Entity<ProjectPanel>,
    editors: HashMap<PathBuf, WeakEntity<EditorPanel>>,
    active: Option<WeakEntity<EditorPanel>>,
    palette: Option<Palette>,
    file_index: Option<Arc<Vec<String>>>,
    indexing: bool,
    /// 未保存の確認に答えた後は、ウィンドウを閉じる要求をそのまま通す。
    close_confirmed: bool,
    extension_errors_shown: bool,
    /// 登録済みの Extension のショートカット（Extension ID, コマンド ID）。
    extension_keys: HashSet<(String, String)>,
    /// 置いた Extension のビュー（`<extension>/<view>`、エディタの横なら `@<番号>` つき）。
    ext_views_added: HashSet<String>,
    /// 右ドックに置いた Extension のビュー（並べ直すときに使う）。
    right_ext_panels: Vec<std::sync::Arc<dyn gpui_kit::base::dock::PanelView>>,
    /// エディタの横のビューをつないだエディタ（番号 → エディタ）。
    editor_slots: HashMap<u32, WeakEntity<EditorPanel>>,
    next_editor_slot: u32,
    /// 設定画面（開いていれば）。
    settings_page: Option<WeakEntity<settings_page::SettingsPage>>,
    collab_page: Option<WeakEntity<collab::CollabPage>>,
    /// Extension の管理画面（開いていれば）。
    extensions_page: Option<WeakEntity<extensions_page::ExtensionsPage>>,
    /// Extension が付けたプロジェクトツリーの印（Extension の ID → パス → 状態）。
    file_marks: HashMap<String, HashMap<PathBuf, extension_host::FileState>>,
    /// 開いている Diff のタブ。
    diff_views: diff_views::DiffViews,
    /// ドックに置いた Extension のビュー。
    extension_panels: Vec<WeakEntity<extension_view::ExtensionPanel>>,
    /// エディタのタブの拡張機能のビュー（`<extension>/<view>@<instance>` ごと、1.5.0）。
    ext_tabs: HashMap<String, WeakEntity<extension_view::ExtensionPanel>>,
    /// 拡張機能のステータスバーの項目（拡張機能ごと、1.5.0）。
    ext_status: Vec<(String, Vec<extension_host::ui::StatusItem>)>,
    /// 拡張機能の読み込み前に開こうとした、テキストでないファイル（読み込み後にビューで開き直す）。
    pending_custom: Vec<PathBuf>,
    /// 拡張機能を読み込む前にテキストで開いたファイル。読み込んだあと、Custom Editor があれば開き直す。
    early_text: Vec<PathBuf>,
    /// 拡張機能のビューで開いているファイル（セッションに残すため）。
    custom_files: Vec<(PathBuf, WeakEntity<extension_view::ExtensionPanel>)>,
    /// 右ドックの Core のパネル（Extension のビューを前に並べ直すときに使う）。
    outline_panel: Option<std::sync::Arc<dyn gpui_kit::base::dock::PanelView>>,
    /// 右ドックのデバッグのパネル（並べ直すときに使う）。
    debug_panel_view: Option<std::sync::Arc<dyn gpui_kit::base::dock::PanelView>>,
    /// 右ドックの AI パネル（並べ直すときに使う）。
    agent_panel_view: Option<std::sync::Arc<dyn gpui_kit::base::dock::PanelView>>,
    terminals: Vec<WeakEntity<terminal::TerminalView>>,
    /// 開いているファイル（タブを開いた順。セッションの保存用）。
    open_order: Vec<PathBuf>,
    /// 読み込み中のファイル（同じファイルを二重に開かないため）。
    loading: HashSet<PathBuf>,
    /// セッション復元で最後にアクティブにするファイル。
    pending_active: Option<PathBuf>,
    /// 読み込み後に移動する位置（定義へのジャンプ、Problems から開いたとき）。
    pending_positions: HashMap<PathBuf, lsp_types::Position>,
    /// 閉じたタブ（新しいものが後ろ。開き直すため）。
    closed_tabs: Vec<PathBuf>,
    /// 未保存の変更の控えを書く予定（ファイルごと。編集のたびに置き換えて、止まってから書く）。
    backup_tasks: HashMap<PathBuf, Task<()>>,
    /// 狭い画面（スマホなど）の表示にしているか。
    narrow: bool,
    /// 広い画面に戻すときの、左のパネルの幅。
    wide_left_size: Option<gpui_kit::Pixels>,
    lsp: language_support::LanguageSupport,
    problems: Entity<problems::ProblemsPanel>,
    /// 出力パネル（拡張機能の `spawn-task`、1.6.0）。
    output: Entity<output::OutputPanel>,
    /// 拡張機能の補完・ホバー・問題（1.6.0）。
    ext_lang: ext_lang::ExtLang,
    tasks: tasks::Tasks,
    /// タイトルバーの実行の選択（拡張機能ごと: 項目と選んでいるもの、1.6.0）。
    run_configs: Vec<(String, Vec<extension_host::ui::Choice>, String)>,
    /// アウトライン（右のパネル）と、記号を読み直す予定。
    outline: Entity<outline::OutlinePanel>,
    outline_task: Option<Task<()>>,
    /// デバッグ（DAP）の状態とパネル。
    debug: debug::Debug,
    debug_panel: Entity<debug::panel::DebugPanel>,
    /// AI パネル（ACP のエージェントとの会話）。
    agent_panel: Entity<agent::AgentPanel>,
    testing: testing::Testing,
    test_panel: Entity<testing::panel::TestPanel>,
    search: Entity<search_panel::SearchPanel>,
    last_saved_session: Option<session::Session>,
    /// カーソルの履歴（戻る・進む）。
    nav: navigation::NavHistory,
    /// ファイルごとの、動かせる CodeLens。
    code_lenses: HashMap<PathBuf, lsp_lens::Lenses>,
    /// 集中モードのあいだ、入る前の様子。
    zen: Option<zen::ZenState>,
    /// ワークスペースの信頼（制限モードか）。
    trust: trust::Trust,
    /// 拡張機能に、前に出たと最後に知らせたファイル。
    active_told: Option<PathBuf>,
    /// パネルの見た目の設定（集中モードで、閉じた下のパネルの帯を隠す）。
    dock_skin: Option<std::rc::Rc<DockSkin>>,
    _settings_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        tab_menu::register(window, cx.entity().downgrade(), cx);
        let project = cx.new(ProjectPanel::new);
        let project_handle = panel_handle(project.clone());
        let panel = |kind, cx: &mut Context<DockArea>| panel_handle(cx.new(|cx| CorePanel::new(kind, cx)));
        let mut skin_handle = None;
        let mut first_terminal = None;
        let mut outline_handle = None;
        let search_panel = cx.new(|cx| search_panel::SearchPanel::new(window, cx));
        let problems_panel = cx.new(problems::ProblemsPanel::new);
        let problems_handle = panel_handle(problems_panel.clone());
        let outline_panel = cx.new(outline::OutlinePanel::new);
        let output_panel = cx.new(output::OutputPanel::new);
        let output_handle = panel_handle(output_panel.clone());
        let outline_view = panel_handle(outline_panel.clone());
        let debug_panel = cx.new(|cx| debug::panel::DebugPanel::new(window, cx));
        let debug_view = panel_handle(debug_panel.clone());
        let debug_handle = Some(debug_view.clone());
        let agent_panel = cx.new(|cx| agent::AgentPanel::new(window, cx));
        let agent_view = panel_handle(agent_panel.clone());
        let agent_handle = Some(agent_view.clone());
        let test_panel = cx.new(testing::panel::TestPanel::new);
        let test_view = panel_handle(test_panel.clone());
        let dock_area = cx.new(|cx| {
            let skin = DockSkin::new(cx);
            skin_handle = Some(skin.clone());
            let mut area = DockArea::new("nucleus.workspace", Some(1), window, cx).with_renderer(skin);
            let search = panel_handle(search_panel.clone());
            let welcome = panel(PanelKind::Welcome, cx);
            let terminal_view = cx.new(|cx| terminal::TerminalView::new(None, cx));
            first_terminal = Some(terminal_view.downgrade());
            let terminal = panel_handle(terminal_view);
            let problems = problems_handle;
            let output = output_handle;
            let outline = outline_view;
            outline_handle = Some(outline.clone());

            // workbench.startup_welcome: ようこそ画面を出すかどうか。
            let center = if settings::ActiveSettings::get(cx).workbench.startup_welcome {
                DockLayout::tabs().panel_view(welcome, cx)
            } else {
                DockLayout::tabs()
            };
            area.set_center(center, window, cx);
            let (primary, secondary) = side_bars(cx);
            area.set_dock(
                primary,
                DockLayout::tabs()
                    .panel_view(project_handle, cx)
                    .panel_view(search, cx)
                    .panel_view(test_view, cx),
                window,
                cx,
            );
            area.set_dock(
                DockPlacement::Bottom,
                DockLayout::tabs()
                    .panel_view(terminal, cx)
                    .panel_view(problems, cx)
                    .panel_view(output, cx),
                window,
                cx,
            );
            area.set_dock(
                secondary,
                DockLayout::tabs()
                    .panel_view(agent_view, cx)
                    .panel_view(outline, cx)
                    .panel_view(debug_view, cx),
                window,
                cx,
            );
            area.set_dock_size(primary, px(280.), window, cx);
            area.set_dock_size(DockPlacement::Bottom, px(240.), window, cx);
            area.set_dock_size(secondary, px(320.), window, cx);
            // デザイン（02 Editor — main）と同じく、副サイドバー（ふつうは右）は閉じた状態で始める。
            area.toggle_dock(secondary, window, cx);
            area
        });
        // DockArea の作成後に設定する（作成中に呼ぶと DockArea の二重更新になる）。
        if let Some(skin) = &skin_handle {
            skin.set_close_button_visible(true, cx);
        }
        let subs = vec![
            cx.subscribe_in(&project, window, |this, _, event, window, cx| match event {
                ProjectPanelEvent::OpenFile(path) => {
                    this.open_file(path.clone(), window, cx);
                    // 狭い画面では、ファイルを選んだら木を閉じて、エディタを広く見せる。
                    if this.narrow && this.dock_area.read(cx).is_dock_open(DockPlacement::Left) {
                        this.toggle(DockPlacement::Left, window, cx);
                    }
                }
                ProjectPanelEvent::OpenFolderRequested => this.prompt_open_folder(window, cx),
                ProjectPanelEvent::OpenTerminal(dir) => this.new_terminal_in(Some(dir.clone()), window, cx),
                ProjectPanelEvent::Renamed(old, new) => this.file_moved(old, Some(new), window, cx),
                ProjectPanelEvent::Deleted(old) => this.file_moved(old, None, window, cx),
            }),
        ];
        let mut subs = subs;
        subs.push(
            cx.observe_global_in::<extension_host::ExtensionStore>(window, |this, window, cx| {
                this.on_extensions_loaded(window, cx);
            }),
        );
        subs.push(cx.observe_global::<extensions_page::ExtensionUpdates>(|_, cx| cx.notify()));
        subs.push(cx.subscribe_in(&search_panel, window, |this, _, e, window, cx| {
            this.on_search_event(e, window, cx)
        }));
        subs.push(cx.subscribe_in(
            &outline_panel,
            window,
            |this, _, e: &outline::OutlineEvent, window, cx| match e {
                outline::OutlineEvent::Go(pos) => {
                    if let Some(editor) = this.active_editor(cx) {
                        editor.update(cx, |e, cx| e.go_to(*pos, window, cx));
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &debug_panel,
            window,
            |this, _, e: &debug::panel::DebugPanelEvent, window, cx| this.on_debug_panel_event(e, window, cx),
        ));
        subs.push(cx.subscribe_in(
            &agent_panel,
            window,
            |this, _, e: &agent::AgentPanelEvent, window, cx| this.on_agent_event(e, window, cx),
        ));
        subs.push(cx.subscribe_in(
            &test_panel,
            window,
            |this, _, e: &testing::panel::TestPanelEvent, window, cx| this.on_test_panel_event(e, window, cx),
        ));
        subs.push(cx.subscribe_in(
            &problems_panel,
            window,
            |this, _, e: &problems::ProblemsEvent, window, cx| match e {
                problems::ProblemsEvent::Open(path, pos) => this.open_file_at(path.clone(), Some(*pos), window, cx),
            },
        ));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.defer_in(window, |this: &mut Workspace, window, cx| {
            this.start_extension_bridge(window, cx)
        });
        subs.push(cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                extension_host::WasmHost::broadcast(extension_host::WorkspaceEvent::WindowFocused, cx);
                this.refresh_all_diff_bases(cx);
            } else if settings::ActiveSettings::get(cx).files.auto_save == settings::AutoSave::OnFocusChange {
                // ほかのウィンドウに移ったら、未保存のものを保存する（files.auto_save）。
                for e in this.editors.values().filter_map(WeakEntity::upgrade) {
                    e.update(cx, |e, cx| e.save_if_dirty(cx));
                }
            }
        }));
        // workbench.side_bar_location が変わったら、左右のドックを入れ替える。
        let mut side = settings::ActiveSettings::get(cx).workbench.side_bar_location;
        subs.push(
            cx.observe_global_in::<settings::ActiveSettings>(window, move |this, window, cx| {
                let now = settings::ActiveSettings::get(cx).workbench.side_bar_location;
                if now != side {
                    side = now;
                    this.swap_side_bars(window, cx);
                }
            }),
        );
        // 保存の前の整形（editor.format_on_save）は、このワークスペースの言語サーバーに頼む。
        let weak = cx.entity().downgrade();
        cx.set_global(editor::FormatOnSave(std::rc::Rc::new(move |path, cx| {
            weak.upgrade()?.read(cx).format_task(path, cx)
        })));
        let weak = cx.entity().downgrade();
        let weak_sig = cx.entity().downgrade();
        cx.set_global(editor::SignatureHelp(std::rc::Rc::new(
            move |path, text, offset, cx| weak_sig.upgrade()?.read(cx).lsp_signature_help(path, text, offset, cx),
        )));
        cx.set_global(editor::SelectionRanges(std::rc::Rc::new(move |path, offset, cx| {
            weak.upgrade()?.read(cx).lsp_selection_ranges(path, offset, cx)
        })));
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |ws, cx| ws.should_close_window(window, cx))
                .unwrap_or(true)
        });
        Workspace {
            focus,
            dock_area,
            project,
            editors: HashMap::new(),
            active: None,
            palette: None,
            file_index: None,
            indexing: false,
            close_confirmed: false,
            extension_errors_shown: false,
            extension_keys: HashSet::new(),
            extension_panels: Vec::new(),
            ext_tabs: HashMap::new(),
            ext_status: Vec::new(),
            pending_custom: Vec::new(),
            early_text: Vec::new(),
            custom_files: Vec::new(),
            diff_views: Vec::new(),
            file_marks: HashMap::new(),
            extensions_page: None,
            settings_page: None,
            collab_page: None,
            ext_views_added: HashSet::new(),
            right_ext_panels: Vec::new(),
            editor_slots: HashMap::new(),
            next_editor_slot: 1,
            outline_panel: outline_handle,
            debug_panel_view: debug_handle,
            agent_panel_view: agent_handle,
            terminals: first_terminal.into_iter().collect(),
            open_order: Vec::new(),
            loading: HashSet::new(),
            pending_active: None,
            pending_positions: HashMap::new(),
            closed_tabs: Vec::new(),
            backup_tasks: HashMap::new(),
            narrow: false,
            wide_left_size: None,
            lsp: Default::default(),
            problems: problems_panel,
            output: output_panel,
            ext_lang: ext_lang::ExtLang::default(),
            tasks: tasks::Tasks::default(),
            run_configs: Vec::new(),
            outline: outline_panel,
            outline_task: None,
            debug: Default::default(),
            debug_panel,
            agent_panel,
            testing: Default::default(),
            test_panel,
            search: search_panel,
            last_saved_session: None,
            nav: Default::default(),
            code_lenses: HashMap::new(),
            zen: None,
            trust: Default::default(),
            active_told: None,
            dock_skin: skin_handle,
            _settings_task: None,
            _subscriptions: subs,
        }
    }

    pub fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // フォルダかどうか、正規の形はホストで確かめる（ファイルはホストにある）。
        let resolve = cx.remote().resolve(&path);
        cx.spawn_in(window, async move |this, cx| {
            let (path, is_dir) = match resolve.await {
                Ok(r) => r,
                // まだ無いファイル（コマンドラインで新しく指定したなど）は、そのまま開こうとする。
                Err(_) => (simplify_path(path), false),
            };
            this.update_in(cx, |this, window, cx| this.open_resolved(path, is_dir, window, cx))
                .ok();
        })
        .detach();
    }

    pub(crate) fn open_resolved(&mut self, path: PathBuf, is_dir: bool, window: &mut Window, cx: &mut Context<Self>) {
        if is_dir {
            self.project.update(cx, |p, cx| p.set_root(path.clone(), cx));
            for t in self.terminals.iter().filter_map(WeakEntity::upgrade) {
                t.update(cx, |t, _| t.set_cwd(Some(path.clone())));
            }
            self.file_index = None;
            recent::add(&path, cx);
            self.sync_extension_root(cx);
            let root = self.project.read(cx).root();
            self.search.update(cx, |s, cx| s.set_root(root, cx));
            extension_host::WasmHost::broadcast(
                extension_host::WorkspaceEvent::RootChanged(Some(path.display().to_string())),
                cx,
            );
            self.evaluate_trust(window, cx);
            self.watch_settings(window, cx);
            self.discover_tests(cx);
            self.sync_agent_panel(cx);
            self.save_session(cx);
        } else {
            if self.project.read(cx).root().is_none()
                && let Some(parent) = path.parent()
            {
                let parent = parent.to_path_buf();
                self.project.update(cx, |p, cx| p.set_root(parent, cx));
            }
            self.open_file(path, window, cx);
        }
        cx.notify();
    }

    fn prompt_open_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(cx.t("core.dialog.open-folder")),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = rx.await else { return };
            let Some(path) = paths.pop() else { return };
            this.update_in(cx, |this, window, cx| this.open_path(path, window, cx))
                .ok();
        })
        .detach();
    }

    /// ファイルを開く。開いていればそのタブに切り替える。読み込みはバックグラウンド。
    fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // 前回のセッションに `\\?\` 付きのパスが残っていることがある。
        let path = simplify_path(path);
        if let Some(existing) = self.editors.get(&path).and_then(WeakEntity::upgrade) {
            let id = PanelId::from(existing.entity_id());
            self.dock_area.update(cx, |area, cx| area.select_panel(id, window, cx));
            let focus = existing.read(cx).focus_handle(cx);
            focus.focus(window, cx);
            return;
        }
        // 画像などは、拡張機能のビュー（Custom Editor）で開く。行を指定されたとき（問題へ飛ぶ・拡張機能の
        // `open-file` に行を付けた）は、その行を見せるためにテキストで開く。
        if !self.pending_positions.contains_key(&path) && self.open_custom_editor(&path, window, cx) {
            return;
        }
        if !self.loading.insert(path.clone()) {
            return;
        }
        let load = {
            let path = path.clone();
            let client = cx.remote();
            cx.background_spawn(editor::file::load(client, path))
        };
        cx.spawn_in(window, async move |this, cx| {
            let result = load.await;
            this.update_in(cx, |this, window, cx| {
                this.loading.remove(&path);
                if this.loading.is_empty() {
                    // 復元中に読み込んだファイルがすべてそろったら、前回アクティブだったタブを選ぶ。
                    if let Some(active) = this.pending_active.take()
                        && active != path
                    {
                        this.open_file(active, window, cx);
                    }
                }
                match result {
                    Ok(loaded) => {
                        let ready = extension_host::ExtensionStore::get(cx)
                            .is_some_and(|s| s.stage == extension_host::Stage::Ready);
                        let at_line = this.pending_positions.contains_key(&path);
                        if !at_line && !ready {
                            this.early_text.push(path.clone());
                        } else if !at_line && this.open_custom_editor(&path, window, cx) {
                            // 読んでいる間に拡張機能の読み込みが終わっていた。
                            return;
                        }
                        this.add_editor(path, loaded, window, cx)
                    }
                    Err(e) => {
                        let file = display_name(&path);
                        let msg = match e {
                            LoadError::Binary if this.defer_custom_editor(&path, window, cx) => return,
                            LoadError::Binary => cx.t_args("core.notify.binary", &[("file", file.into())]),
                            LoadError::TooLarge(_) => cx.t_args("core.notify.too-large", &[("file", file.into())]),
                            LoadError::Io(e) => cx.t_args(
                                "core.notify.open-failed",
                                &[("file", file.into()), ("error", e.to_string().into())],
                            ),
                        };
                        window.push_notification(Notification::error(msg), cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn add_editor(&mut self, path: PathBuf, loaded: editor::Loaded, window: &mut Window, cx: &mut Context<Self>) {
        let panel = cx.new(|cx| EditorPanel::new(path.clone(), loaded, window, cx));
        let weak = panel.downgrade();
        // そのファイルを扱う拡張機能が入っていなければ、インストールを勧める。
        self.recommend_extension(&path, window, cx);
        self._subscriptions.push(
            cx.subscribe_in(&panel, window, move |this, panel, event, window, cx| match event {
                EditorEvent::Activated => {
                    this.active = Some(panel.downgrade());
                    this.record_navigation(cx);
                    this.schedule_outline(cx);
                    let path = panel.read(cx).path().to_path_buf();
                    this.tell_extensions_active_editor(&path, cx);
                    // explorer.auto_reveal: ツリーでもそのファイルを選ぶ。
                    if settings::ActiveSettings::get(cx).explorer.auto_reveal {
                        let path = panel.read(cx).path().to_path_buf();
                        this.project.update(cx, |p, cx| p.reveal(path, cx));
                    }
                    cx.notify();
                }
                EditorEvent::Edited => {
                    this.lsp_edited(cx);
                    this.schedule_outline(cx);
                    this.schedule_backup(panel, cx);
                    let path = panel.read(cx).path().to_path_buf();
                    this.refresh_diff(&path, cx);
                }
                EditorEvent::Saved => {
                    let path = panel.read(cx).path().to_path_buf();
                    this.clear_backup(&path, cx);
                    if path == keymap::path(cx) {
                        let text = panel.read(cx).text(cx);
                        let errors = keymap::apply(&text, cx);
                        if !errors.is_empty() {
                            let msg = cx.t_args("core.keymap.errors", &[("errors", errors.join(" / ").into())]);
                            window.push_notification(Notification::error(msg), cx);
                        }
                    }
                    this.lsp_saved(&path);
                    this.refresh_diff_base(panel, cx);
                    let text = panel.read(cx).text(cx);
                    this.record_local_history(&path, &text, cx);
                    this.test_file_saved(&path, &text, cx);
                    this.extension_file_saved(&path, cx);
                    cx.notify();
                }
                EditorEvent::Changed => {
                    if this.active.as_ref().is_some_and(|a| a.entity_id() == panel.entity_id()) {
                        this.record_navigation(cx);
                        cx.notify();
                    }
                }
                EditorEvent::Deactivated => {
                    if this.active.as_ref().is_some_and(|a| a.entity_id() == panel.entity_id()) {
                        this.active = None;
                        cx.notify();
                    }
                }
                EditorEvent::CloseRequested => this.close_editor(panel.clone(), window, cx),
                EditorEvent::BreakpointClicked(line) => {
                    let path = panel.read(cx).path().to_path_buf();
                    this.toggle_breakpoint_at(path, *line, cx);
                }
                EditorEvent::ChangedOnDisk => {
                    let file = display_name(panel.read(cx).path());
                    let msg = cx.t_args("core.notify.changed-on-disk", &[("file", file.into())]);
                    window.push_notification(Notification::warning(msg), cx);
                }
                EditorEvent::SaveFailed(error) => {
                    let file = display_name(panel.read(cx).path());
                    let msg = cx.t_args(
                        "core.notify.save-failed",
                        &[("file", file.into()), ("error", error.clone().into())],
                    );
                    window.push_notification(Notification::error(msg), cx);
                }
            }),
        );
        self.editors.insert(path.clone(), weak.clone());
        self.open_order.retain(|p| *p != path);
        self.open_order.push(path);
        self.active = Some(weak);
        self.dock_area.update(cx, |area, cx| {
            area.add_panel_view(panel_handle(panel.clone()), DockPlacement::Center, None, window, cx)
        });
        let focus = panel.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        if let Some(pos) = self.pending_positions.remove(panel.read(cx).path()) {
            panel.update(cx, |e, cx| e.go_to(pos, window, cx));
        }
        self.attach_editor_views(&panel, window, cx);
        self.refresh_diff_base(&panel, cx);
        self.restore_backup(&panel, window, cx);
        // 共同開発のあいだは、同時編集にする（入った人はいつも、持ち主は公開しているあいだ）。
        // ブラウザ版はいつも（アプリと同じフォルダを、スマホなどから開いていることがある）。
        if is_guest(cx) || collab::Collab::sharing(cx) || cfg!(target_family = "wasm") {
            let owner = !is_guest(cx) && !cfg!(target_family = "wasm");
            panel.update(cx, |e, cx| e.start_coedit(owner, window, cx));
        }
        // ディスク上でほかに変えられたら分かるように、ファイルのあるフォルダを見張る。
        if let Some(dir) = panel.read(cx).path().parent() {
            cx.remote().watch(dir);
        }
        // 閲覧のみで入っているときは、書き換えられないようにしておく。
        if cx.host_info().me.as_ref().is_some_and(|p| p.role == remote::Role::View) {
            panel.update(cx, |e, cx| e.set_readonly(true, cx));
        }
        self.attach_debug_marks(&panel, cx);
        self.lsp_attach(panel.clone(), window, cx);
        self.ext_lang_attach(panel, cx);
        self.save_session(cx);
        cx.notify();
    }

    /// ファイルを開き、指定した位置へ移動する。
    pub(crate) fn open_file_at(
        &mut self,
        path: PathBuf,
        position: Option<lsp_types::Position>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(existing) = self.editors.get(&path).and_then(WeakEntity::upgrade) {
            let id = PanelId::from(existing.entity_id());
            self.dock_area.update(cx, |area, cx| area.select_panel(id, window, cx));
            if let Some(pos) = position {
                existing.update(cx, |e, cx| e.go_to(pos, window, cx));
            }
            return;
        }
        if let Some(pos) = position {
            self.pending_positions.insert(path.clone(), pos);
        }
        self.open_file(path, window, cx);
    }

    /// Problems パネルを最新の診断で描き直す。
    pub(crate) fn refresh_problems(&mut self, cx: &mut Context<Self>) {
        let root = self.project.read(cx).root();
        let mut paths: Vec<PathBuf> = self
            .lsp
            .diagnostics
            .keys()
            .chain(self.ext_lang.diagnostics.keys())
            .cloned()
            .collect();
        paths.sort();
        paths.dedup();
        let items: Vec<_> = paths
            .into_iter()
            .map(|p| {
                let d = self.all_diagnostics(&p);
                (p, d)
            })
            .filter(|(_, d)| !d.is_empty())
            .collect();
        self.problems.update(cx, |p, cx| p.set(root, items, cx));
    }

    /// フォーカスのある拡張機能のタブ。
    fn focused_ext_tab(&self, window: &Window, cx: &App) -> Option<Entity<extension_view::ExtensionPanel>> {
        self.ext_tabs
            .values()
            .filter_map(WeakEntity::upgrade)
            .find(|p| p.read(cx).focus_handle(cx).contains_focused(window, cx))
    }

    fn active_editor(&self, cx: &App) -> Option<Entity<EditorPanel>> {
        let e = self.active.as_ref()?.upgrade()?;
        // 閉じたタブは DockArea から外れている。
        let id = PanelId::from(e.entity_id());
        self.dock_area.read(cx).panel(id).is_some().then_some(e)
    }

    /// Extension の読み込みが終わったとき: 読めなかったものを通知し、ステータスバーを更新する。
    fn on_extensions_loaded(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = extension_host::ExtensionStore::get(cx) else {
            return;
        };
        if store.stage == extension_host::Stage::Ready {
            // あとから入れた Extension の分も足す（どれも、置いたものは置き直さない）。
            extension_bridge::bind_keys(&mut self.extension_keys, cx);
            self.add_extension_views(window, cx);
            let open: Vec<_> = self.editors.values().filter_map(WeakEntity::upgrade).collect();
            for e in &open {
                self.attach_editor_views(e, window, cx);
            }
            // デバッガーの拡張機能が入ったら、ブレークポイントの列を出す。
            self.refresh_breakpoint_marks(cx);
            // テストの拡張機能が入ったら、テストを探す。
            self.discover_tests(cx);
            // AI の拡張機能が入ったら、AI パネルで選べるようにする。
            self.sync_agent_panel(cx);
            for path in std::mem::take(&mut self.pending_custom) {
                self.open_file(path, window, cx);
            }
            // 起動の直後（引数・前回のセッション）にテキストで開いたもの: まだ直していなければ、Custom Editor で開き直す。
            for path in std::mem::take(&mut self.early_text) {
                let has_view = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| extension_host::ExtensionStore::get(cx)?.custom_editor_for(n))
                    .is_some();
                let Some(editor) = self.editors.get(&path).and_then(WeakEntity::upgrade) else {
                    continue;
                };
                if has_view && !editor.read(cx).is_dirty() {
                    self.remove_editor(editor, window, cx);
                    self.closed_tabs.retain(|p| *p != path);
                    self.open_file(path, window, cx);
                }
            }
        }
        let Some(store) = extension_host::ExtensionStore::get(cx) else {
            return;
        };
        if store.stage == extension_host::Stage::Ready && !self.extension_errors_shown {
            self.extension_errors_shown = true;
            self.check_extension_updates(window, cx);
            self.check_app_update(window, cx);
            self.watch_peers(window, cx);
            self.watch_presence(window, cx);
            self.watch_open_files(window, cx);
            self.load_keybindings(window, cx);
            self.autostart_web_server(window, cx);
            self.refresh_all_diff_bases(cx);
            // Extension の読み込みより先に開いていたファイルも、言語サーバーにつなぐ。
            let open: Vec<_> = self.editors.values().filter_map(WeakEntity::upgrade).collect();
            for e in open {
                self.lsp_attach(e.clone(), window, cx);
                self.ext_lang_attach(e, cx);
            }
            let Some(store) = extension_host::ExtensionStore::get(cx) else {
                return;
            };
            let failed: Vec<String> = store
                .failed
                .iter()
                .map(|f| format!("{}: {}", f.location, f.errors.join(" / ")))
                .collect();
            for f in failed {
                let msg = cx.t_args("core.notify.extension-failed", &[("error", f.into())]);
                window.push_notification(Notification::error(msg), cx);
            }
        }
        cx.notify();
    }

    fn new_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cwd = self.project.read(cx).root();
        self.new_terminal_in(cwd, window, cx);
    }

    /// 名前を変えた・消したファイル（フォルダならその中も）を開いていたら、エディタを付け替える・閉じる。
    /// 未保存の変更があるものはそのまま残す（保存すると元の名前で書かれる）。
    fn file_moved(&mut self, old: &Path, new: Option<&Path>, window: &mut Window, cx: &mut Context<Self>) {
        let affected: Vec<(PathBuf, Entity<EditorPanel>)> = self
            .editors
            .iter()
            .filter(|(p, _)| p.starts_with(old))
            .filter_map(|(p, e)| Some((p.clone(), e.upgrade()?)))
            .collect();
        for (path, editor) in affected {
            if editor.read(cx).is_dirty() {
                continue;
            }
            self.remove_editor(editor, window, cx);
            if let (Some(new), Ok(rest)) = (new, path.strip_prefix(old)) {
                self.open_file(new.join(rest), window, cx);
            }
        }
    }

    fn new_terminal_in(&mut self, cwd: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| terminal::TerminalView::new(cwd, cx));
        self.terminals.retain(|t| t.upgrade().is_some());
        self.terminals.push(view.downgrade());
        self.dock_area.update(cx, |area, cx| {
            area.add_panel_view(panel_handle(view.clone()), DockPlacement::Bottom, None, window, cx);
            if !area.is_dock_open(DockPlacement::Bottom) {
                area.toggle_dock(DockPlacement::Bottom, window, cx);
            }
        });
        let focus = view.read(cx).focus_handle(cx);
        focus.focus(window, cx);
    }

    /// 拡張機能の `run-in-terminal`: 新しいターミナルを開き、シェルが起動したらコマンドを打ち込む。
    pub(crate) fn run_in_terminal(
        &mut self,
        cwd: PathBuf,
        title: String,
        command: &str,
        args: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.new(|cx| terminal::TerminalView::with_command(Some(cwd), title, command, args, cx));
        self.terminals.retain(|t| t.upgrade().is_some());
        self.terminals.push(view.downgrade());
        self.dock_area.update(cx, |area, cx| {
            area.add_panel_view(panel_handle(view.clone()), DockPlacement::Bottom, None, window, cx);
            if !area.is_dock_open(DockPlacement::Bottom) {
                area.toggle_dock(DockPlacement::Bottom, window, cx);
            }
        });
    }

    /// 下ドックを開いて出力パネルを前に出す（フォーカスは動かさない）。
    pub(crate) fn show_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = PanelId::from(self.output.entity_id());
        self.dock_area.update(cx, |area, cx| {
            if !area.is_dock_open(DockPlacement::Bottom) {
                area.toggle_dock(DockPlacement::Bottom, window, cx);
            }
            area.select_panel(id, window, cx);
        });
    }

    /// 下ドックを開いてターミナルにフォーカスする。開いていてターミナルにフォーカスがあれば閉じる。
    /// AI パネルを出して入力欄へ。出ていて入力中なら閉じる。
    fn toggle_agent_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (_, secondary) = side_bars(cx);
        let focus = self.agent_panel.read(cx).focus_handle(cx);
        let open = self.dock_area.read(cx).is_dock_open(secondary);
        if open && focus.contains_focused(window, cx) {
            self.toggle(secondary, window, cx);
            if let Some(e) = self.active_editor(cx) {
                let f = e.read(cx).focus_handle(cx);
                f.focus(window, cx);
            }
            return;
        }
        if !open {
            self.toggle(secondary, window, cx);
        }
        let id = PanelId::from(self.agent_panel.entity_id());
        self.dock_area.update(cx, |a, cx| a.select_panel(id, window, cx));
        let input = self.agent_panel.read(cx).input_focus(cx);
        input.focus(window, cx);
    }

    fn toggle_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 閉じたターミナルは dock から外れても、まだどこかに残っていることがある。dock にあるものだけを使う。
        let area = self.dock_area.read(cx);
        self.terminals.retain(|t| {
            t.upgrade()
                .is_some_and(|v| area.panel(PanelId::from(v.entity_id())).is_some())
        });
        let Some(view) = self.terminals.first().and_then(WeakEntity::upgrade) else {
            self.new_terminal(window, cx);
            return;
        };
        let focus = view.read(cx).focus_handle(cx);
        let open = self.dock_area.read(cx).is_dock_open(DockPlacement::Bottom);
        if open && focus.contains_focused(window, cx) {
            self.toggle(DockPlacement::Bottom, window, cx);
            if let Some(e) = self.active_editor(cx) {
                let f = e.read(cx).focus_handle(cx);
                f.focus(window, cx);
            } else {
                self.focus.focus(window, cx);
            }
            return;
        }
        let id = PanelId::from(view.entity_id());
        self.dock_area.update(cx, |area, cx| {
            if !area.is_dock_open(DockPlacement::Bottom) {
                area.toggle_dock(DockPlacement::Bottom, window, cx);
            }
            area.select_panel(id, window, cx);
        });
        focus.focus(window, cx);
    }

    fn toggle(&mut self, placement: DockPlacement, window: &mut Window, cx: &mut Context<Self>) {
        // 狭い画面: 左（木）や下（ターミナル）を開くときは、画面のほとんどを使う。
        if self.narrow && !self.dock_area.read(cx).is_dock_open(placement) {
            let size = window.viewport_size();
            let px_size = match placement {
                DockPlacement::Left | DockPlacement::Right => Some(size.width * 0.85),
                DockPlacement::Bottom => Some(size.height * 0.45),
                _ => None,
            };
            if let Some(s) = px_size {
                self.dock_area
                    .update(cx, |area, cx| area.set_dock_size(placement, s, window, cx));
            }
        }
        self.dock_area
            .update(cx, |area, cx| area.toggle_dock(placement, window, cx));
    }

    /// 狭い画面の表示に切り替える（パネルを閉じる）。広い画面に戻ったら、左のパネルを元の幅で開く。
    fn set_narrow(&mut self, narrow: bool, window: &mut Window, cx: &mut Context<Self>) {
        if narrow {
            self.wide_left_size = self.dock_area.read(cx).dock_size(DockPlacement::Left);
            for p in [DockPlacement::Left, DockPlacement::Bottom, DockPlacement::Right] {
                if self.dock_area.read(cx).is_dock_open(p) {
                    self.dock_area.update(cx, |a, cx| a.toggle_dock(p, window, cx));
                }
            }
        } else {
            if let Some(s) = self.wide_left_size.take() {
                self.dock_area
                    .update(cx, |a, cx| a.set_dock_size(DockPlacement::Left, s, window, cx));
            }
            if !self.dock_area.read(cx).is_dock_open(DockPlacement::Left) {
                self.dock_area
                    .update(cx, |a, cx| a.toggle_dock(DockPlacement::Left, window, cx));
            }
        }
        cx.notify();
    }

    fn render_title_bar(&self, window: &Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let dock_button =
            |id: &'static str, icon: IconName, key: &str, placement: DockPlacement, cx: &mut Context<Self>| {
                Button::new(id)
                    .ghost()
                    .small()
                    .icon(Icon::new(icon).text_color(cx.token(Token::MutedForeground)))
                    .tooltip(cx.t(key))
                    .on_click(cx.listener(move |this, _, window, cx| this.toggle(placement, window, cx)))
            };
        let project_name = self.project.read(cx).root().map(|r| display_name(&r));
        let title: SharedString = match (self.active_editor(cx), project_name) {
            (Some(e), Some(p)) => cx.t_args(
                "core.window-title",
                &[
                    ("file", e.read(cx).file_name().to_string().into()),
                    ("project", p.into()),
                ],
            ),
            (None, Some(p)) => p.into(),
            (Some(e), None) => e.read(cx).file_name(),
            (None, None) => cx.t("core.window-title-empty"),
        };
        // 狭い画面（スマホなど）: メニューの列の代わりに、☰（ファイルの木）・ファイル名・よく使うボタンだけ。
        if self.narrow {
            let icon_button = |id: &'static str, icon: IconName, key: &str, cx: &mut Context<Self>| {
                Button::new(id)
                    .ghost()
                    .small()
                    .icon(Icon::new(icon).text_color(cx.token(Token::MutedForeground)))
                    .tooltip(cx.t(key))
            };
            return TitleBar::new()
                .child(
                    h_flex()
                        .id("title-buttons-944")
                        .occlude()
                        .gap_1()
                        .child(
                            icon_button("narrow-tree", IconName::Menu, "core.dock.toggle-left", cx).on_click(
                                cx.listener(|this, _, window, cx| this.toggle(DockPlacement::Left, window, cx)),
                            ),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_sm()
                                .text_color(cx.token(Token::Foreground))
                                .child(title),
                        ),
                )
                .child(div().flex_1())
                .child(
                    h_flex()
                        .id("title-buttons-964")
                        .occlude()
                        .gap_0p5()
                        .pr_1()
                        .child(
                            icon_button("narrow-save", IconName::Save, "core.command.save", cx).on_click(cx.listener(
                                |this, _, _, cx| {
                                    if let Some(e) = this.active_editor(cx) {
                                        e.update(cx, |e, cx| e.save(cx).detach());
                                    }
                                },
                            )),
                        )
                        .child(
                            icon_button(
                                "narrow-terminal",
                                IconName::Terminal,
                                "core.command.toggle-terminal",
                                cx,
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.toggle(DockPlacement::Bottom, window, cx)),
                            ),
                        )
                        .child(
                            icon_button("narrow-palette", IconName::Command, "core.command.command-palette", cx)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_palette(PaletteKind::Commands, window, cx)
                                })),
                        ),
                )
                .into_any_element();
        }
        TitleBar::new()
            .child(
                h_flex()
                    .id("title-buttons-998")
                    .occlude()
                    .gap_0p5()
                    .child(
                        div().pr_2().child(
                            Icon::new(IconName::Atom)
                                .size(px(18.))
                                .text_color(cx.token(Token::PrimaryBackground)),
                        ),
                    )
                    .child(self.render_menus(window, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .text_sm()
                    .text_color(cx.token(Token::MutedForeground))
                    .child(title),
            )
            .child(
                h_flex()
                    .id("title-buttons-1019")
                    .occlude()
                    .gap_1()
                    .pr_2()
                    // 新しい版があれば、いつも出しておく（押せば更新、乗せると版と説明）。
                    .children(self.ext_run_buttons(cx))
                    .children(app_update::title_button(cx).map(|(label, tip)| {
                        Button::new("app-update-title")
                            .small()
                            .primary()
                            .icon(IconName::ArrowUp)
                            .label(label)
                            .tooltip(tip)
                            .on_click(cx.listener(|this, _, window, cx| this.update_app(window, cx)))
                    }))
                    // 共同開発（デスクトップ版）。公開中は、つながっている人の数も出す。
                    .when(collab::Collab::available(cx), |d| {
                        let published = collab::Collab::published(cx).is_some();
                        let guests = collab::Collab::guests(cx);
                        d.child(
                            Button::new("collab-title")
                                .ghost()
                                .small()
                                .icon(Icon::new(IconName::UserGroup).text_color(if published {
                                    cx.token(Token::HighlightCreated)
                                } else {
                                    cx.token(Token::MutedForeground)
                                }))
                                .when(published && guests > 0, |b| b.label(guests.to_string()))
                                .tooltip(cx.t("core.collab.title"))
                                .on_click(cx.listener(|this, _, window, cx| this.open_collab(window, cx))),
                        )
                    })
                    .child(dock_button(
                        "toggle-left",
                        IconName::PanelLeft,
                        "core.dock.toggle-left",
                        DockPlacement::Left,
                        cx,
                    ))
                    .child(dock_button(
                        "toggle-bottom",
                        IconName::PanelBottom,
                        "core.dock.toggle-bottom",
                        DockPlacement::Bottom,
                        cx,
                    ))
                    .child(dock_button(
                        "toggle-right",
                        IconName::PanelRight,
                        "core.dock.toggle-right",
                        DockPlacement::Right,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        fn item(icon: Option<IconName>, label: impl Into<SharedString>, cx: &App) -> impl IntoElement {
            h_flex()
                .gap_1()
                .px_2()
                .text_xs()
                .text_color(cx.token(Token::MutedForeground))
                .children(icon.map(|i| Icon::new(i).xsmall().text_color(cx.token(Token::MutedForeground))))
                .child(label.into())
        }
        let mut bar = StatusBar::new();
        if let Some(editor) = self.active_editor(cx) {
            let e = editor.read(cx);
            let root = self.project.read(cx).root();
            let rel = root
                .as_deref()
                .and_then(|r| e.path().strip_prefix(r).ok())
                .unwrap_or(e.path())
                .display()
                .to_string();
            let pos = e.cursor(cx);
            let cursor = cx.t_args(
                "core.status.cursor",
                &[("line", (pos.line + 1).into()), ("column", (pos.character + 1).into())],
            );
            let language = match e.language().as_ref() {
                "text" => cx.t("core.status.language-text"),
                l => language_label(l, cx).into(),
            };
            bar = bar
                .when(!self.narrow, |b| b.left(item(None, rel, cx)))
                .left(item(None, cursor, cx))
                .right(item(None, e.line_ending().label(), cx))
                .right(item(None, e.encoding().label(), cx))
                .right(item(None, language, cx));
        }
        for (name, status) in &self.lsp.status {
            let (icon, label) = match status {
                language_support::ServerStatus::Starting => (IconName::RefreshCw, format!("{name}…")),
                language_support::ServerStatus::Ready => (IconName::Check, name.clone()),
                language_support::ServerStatus::Busy(m) => {
                    let m: String = m.chars().take(32).collect();
                    (IconName::RefreshCw, format!("{name}: {m}"))
                }
                language_support::ServerStatus::Failed => (IconName::CircleX, name.clone()),
            };
            bar = bar.right(item(Some(icon), label, cx));
        }
        // Extension の更新があれば、押すと拡張機能の画面を開く印を出す。
        let updates = cx
            .try_global::<extensions_page::ExtensionUpdates>()
            .map_or(0, |u| u.available.len());
        if updates > 0 {
            bar = bar.right(
                div()
                    .id("extension-updates")
                    .cursor_pointer()
                    .child(
                        h_flex()
                            .gap_1()
                            .px_2()
                            .text_xs()
                            .text_color(cx.token(Token::PrimaryBackground))
                            .child(Icon::new(IconName::Puzzle).xsmall())
                            .child(cx.t_args("core.status.extension-updates", &[("count", updates.into())])),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.open_extensions(window, cx))),
            );
        }
        if self.trust == trust::Trust::Restricted {
            bar = bar.left(
                div()
                    .id("restricted-mode")
                    .cursor_pointer()
                    .child(
                        h_flex()
                            .gap_1()
                            .px_2()
                            .text_xs()
                            .text_color(cx.token(Token::WarningBackground))
                            .child(Icon::new(IconName::TriangleAlert).xsmall())
                            .child(cx.t("core.trust.status")),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.ask_trust(window, cx))),
            );
        }
        bar = self.ext_status_items(bar, cx);
        let (mut errors, mut warnings) = self.lsp.counts();
        // 拡張機能とタスクの問題も数える。
        for (_, list) in self.ext_lang.diagnostics.values().flatten() {
            for d in list {
                match d.severity {
                    Some(lsp_types::DiagnosticSeverity::ERROR) | None => errors += 1,
                    Some(lsp_types::DiagnosticSeverity::WARNING) => warnings += 1,
                    _ => {}
                }
            }
        }
        bar.left(item(
            Some(IconName::CircleX),
            cx.t_args("core.status.errors", &[("count", errors.into())]),
            cx,
        ))
        .left(item(
            Some(IconName::TriangleAlert),
            cx.t_args("core.status.warnings", &[("count", warnings.into())]),
            cx,
        ))
        .right(item(Some(IconName::Bell), "", cx))
    }
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// 言語の名前（言語の拡張機能の `title`）。
pub(crate) fn language_label(name: &str, cx: &App) -> String {
    editor::language_info(name, cx).map_or_else(|| name.to_string(), |l| l.title)
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_extension_root(cx);
        let s = settings::ActiveSettings::get(cx);
        // window.zoom_level: 画面全体の大きさ（rem）を変える。
        let rem = gpui_kit::px(16.0 * s.window.zoom());
        if window.rem_size() != rem {
            window.set_rem_size(rem);
        }
        // 狭い画面（スマホなど）では、パネルを隠して、☰ で開く形にする（Acode のように）。
        let narrow = window.viewport_size().width < px(NARROW_WIDTH);
        if narrow != self.narrow {
            self.narrow = narrow;
            cx.defer_in(window, move |this, window, cx| this.set_narrow(narrow, window, cx));
        }
        v_flex()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &ToggleLeftDock, window, cx| this.toggle(DockPlacement::Left, window, cx)))
            .on_action(
                cx.listener(|this, _: &ToggleBottomDock, window, cx| this.toggle(DockPlacement::Bottom, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ToggleRightDock, window, cx| this.toggle(DockPlacement::Right, window, cx)),
            )
            .on_action(cx.listener(|this, _: &OpenFolder, window, cx| this.prompt_open_folder(window, cx)))
            .on_action(cx.listener(|this, _: &CommandPalette, window, cx| {
                this.toggle_palette(PaletteKind::Commands, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &FindFile, window, cx| this.toggle_palette(PaletteKind::Files, window, cx)),
            )
            .on_action(cx.listener(|this, _: &CloseActiveEditor, window, cx| this.close_active_editor(window, cx)))
            .on_action(cx.listener(|this, _: &SaveActiveEditor, window, cx| {
                // 拡張機能のタブ（GUI エディタなど）が前にあれば、保存を頼む（`$save`）。
                if let Some(p) = this.focused_ext_tab(window, cx) {
                    p.update(cx, |p, cx| p.request_save(cx));
                    return;
                }
                if let Some(e) = this.active_editor(cx) {
                    e.update(cx, |e, cx| e.save(cx)).detach();
                }
            }))
            .on_action(cx.listener(|this, _: &SearchInActiveEditor, window, cx| {
                if let Some(e) = this.active_editor(cx) {
                    e.update(cx, |e, cx| e.open_search(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| this.toggle_theme(window, cx)))
            .on_action(
                cx.listener(|this, _: &SelectTheme, window, cx| this.toggle_palette(PaletteKind::Themes, window, cx)),
            )
            .on_action(cx.listener(|this, _: &SelectIconTheme, window, cx| {
                this.toggle_palette(PaletteKind::IconThemes, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectSyntaxTheme, window, cx| {
                this.toggle_palette(PaletteKind::SyntaxThemes, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectLanguage, window, cx| {
                this.toggle_palette(PaletteKind::Languages, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| this.quit(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings_page(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettingsJson, window, cx| this.open_user_settings(window, cx)))
            .on_action(cx.listener(|this, _: &NewTerminal, window, cx| this.new_terminal(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleTerminal, window, cx| this.toggle_terminal(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleAgentPanel, window, cx| this.toggle_agent_panel(window, cx)))
            .on_action(cx.listener(|this, _: &NavigateBack, window, cx| this.navigate(false, window, cx)))
            .on_action(cx.listener(|this, _: &NavigateForward, window, cx| this.navigate(true, window, cx)))
            .on_action(cx.listener(|this, _: &ProjectSearch, window, cx| this.open_project_search(window, cx)))
            .on_action(cx.listener(|this, _: &OpenExtensions, window, cx| this.open_extensions(window, cx)))
            .on_action(cx.listener(|this, _: &UpdateApp, window, cx| this.update_app(window, cx)))
            .on_action(cx.listener(|this, _: &OpenCollab, window, cx| this.open_collab(window, cx)))
            .on_action(cx.listener(|this, _: &GoToLine, window, cx| this.go_to_line(window, cx)))
            .on_action(cx.listener(|this, _: &RenameSymbol, window, cx| this.rename_symbol(window, cx)))
            .on_action(cx.listener(|this, _: &GoToSymbol, window, cx| this.show_outline(window, cx)))
            .on_action(cx.listener(|this, _: &testing::RunAllTests, window, cx| {
                this.run_tests(testing::panel::Scope::All, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &testing::RunTestsInFile, window, cx| {
                    this.run_tests_in_active(false, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &testing::RunTestAtCursor, window, cx| {
                    this.run_tests_in_active(true, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &debug::StartOrContinue, window, cx| {
                this.debug_command(debug::panel::Command::Continue, window, cx)
            }))
            .on_action(cx.listener(|this, _: &debug::StopDebugging, window, cx| {
                this.debug_command(debug::panel::Command::Stop, window, cx)
            }))
            .on_action(cx.listener(|this, _: &debug::RestartDebugging, window, cx| {
                this.debug_command(debug::panel::Command::Restart, window, cx)
            }))
            .on_action(cx.listener(|this, _: &debug::PauseDebugging, window, cx| {
                this.debug_command(debug::panel::Command::Pause, window, cx)
            }))
            .on_action(cx.listener(|this, _: &debug::StepOver, window, cx| {
                this.debug_command(debug::panel::Command::StepOver, window, cx)
            }))
            .on_action(cx.listener(|this, _: &debug::StepInto, window, cx| {
                this.debug_command(debug::panel::Command::StepIn, window, cx)
            }))
            .on_action(cx.listener(|this, _: &debug::StepOut, window, cx| {
                this.debug_command(debug::panel::Command::StepOut, window, cx)
            }))
            .on_action(cx.listener(|this, _: &debug::ToggleBreakpoint, _, cx| this.toggle_breakpoint_at_cursor(cx)))
            .on_action(cx.listener(|this, _: &FormatDocument, window, cx| this.format_document(window, cx)))
            .on_action(cx.listener(|this, _: &FindWorkspaceSymbol, window, cx| this.find_workspace_symbol(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleWordWrap, window, cx| {
                let mut editor = crate::settings_page::current("editor", cx);
                let now = settings::ActiveSettings::get(cx).editor.soft_wrap;
                if let Some(map) = editor.as_object_mut() {
                    map.insert("soft_wrap".into(), serde_json::json!(!now));
                }
                this.choose_setting("editor", editor, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextProblem, window, cx| this.jump_to_problem(true, window, cx)))
            .on_action(cx.listener(|this, _: &SaveAs, window, cx| this.save_as(window, cx)))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.cycle_tab(true, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| this.cycle_tab(false, window, cx)))
            .on_action(cx.listener(|this, _: &OpenPreview, window, cx| this.open_preview(window, cx)))
            .on_action(cx.listener(|this, _: &SaveAll, _, cx| {
                for e in this.dirty_editors(cx) {
                    e.update(cx, |e, cx| e.save(cx).detach());
                }
                let tabs: Vec<_> = this.ext_tabs.values().filter_map(WeakEntity::upgrade).collect();
                for p in tabs {
                    if p.read(cx).is_dirty() {
                        p.update(cx, |p, cx| p.request_save(cx));
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &PreviousProblem, window, cx| this.jump_to_problem(false, window, cx)))
            .on_action(cx.listener(|this, _: &FindReferences, window, cx| this.find_references(window, cx)))
            .on_action(cx.listener(|this, _: &RunCodeLens, window, cx| this.run_code_lens(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleZenMode, window, cx| this.toggle_zen_mode(window, cx)))
            .on_action(cx.listener(|this, _: &ManageWorkspaceTrust, window, cx| this.ask_trust(window, cx)))
            .on_action(cx.listener(|this, _: &ShowLocalHistory, window, cx| this.show_local_history(window, cx)))
            .on_action(cx.listener(|this, _: &RunTask, window, cx| this.run_task_picker(None, window, cx)))
            .on_action(
                cx.listener(|this, _: &RunBuildTask, window, cx| this.run_task_picker(Some("build"), window, cx)),
            )
            .on_action(cx.listener(|this, _: &RunTestTask, window, cx| this.run_task_picker(Some("test"), window, cx)))
            .on_action(cx.listener(|this, _: &RerunLastTask, window, cx| this.rerun_last_task(window, cx)))
            .on_action(cx.listener(|this, _: &TerminateTask, window, cx| this.terminate_task(window, cx)))
            .on_action(cx.listener(|this, _: &ConfigureTasks, window, cx| this.configure_tasks(window, cx)))
            .on_action(cx.listener(|this, _: &ShowIncomingCalls, window, cx| {
                this.show_hierarchy(lsp_hierarchy::Hierarchy::Incoming, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowOutgoingCalls, window, cx| {
                this.show_hierarchy(lsp_hierarchy::Hierarchy::Outgoing, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowSupertypes, window, cx| {
                this.show_hierarchy(lsp_hierarchy::Hierarchy::Supertypes, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowSubtypes, window, cx| {
                this.show_hierarchy(lsp_hierarchy::Hierarchy::Subtypes, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CloseAllEditors, window, cx| this.close_editors(false, window, cx)))
            .on_action(cx.listener(|this, _: &CloseOtherEditors, window, cx| this.close_editors(true, window, cx)))
            .on_action(cx.listener(|this, _: &ReopenClosedEditor, window, cx| {
                if let Some(path) = this.closed_tabs.pop() {
                    this.open_file(path, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenKeybindings, window, cx| this.open_keybindings(window, cx)))
            .on_action(cx.listener(|this, a: &extension_bridge::ExtensionUiEvent, _, cx| {
                // 選び直したら、返事を待たずに表示を変えておく。
                if a.view == "$run"
                    && let Some(v) = &a.value
                    && let Some(r) = this.run_configs.iter_mut().find(|r| r.0 == a.extension)
                {
                    r.2 = v.clone();
                    cx.notify();
                }
                a.send(cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| this.zoom(Some(1.0), window, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| this.zoom(Some(-1.0), window, cx)))
            .on_action(cx.listener(|this, _: &ZoomReset, window, cx| this.zoom(None, window, cx)))
            .on_action(cx.listener(|this, _: &menus::NewFile, window, cx| this.new_file(window, cx)))
            .on_action(cx.listener(|this, _: &menus::CloneRepository, window, cx| this.clone_repository(window, cx)))
            .on_action(cx.listener(|this, a: &menus::OpenRecent, window, cx| this.open_recent(a, window, cx)))
            .on_action(cx.listener(|this, _: &menus::About, window, cx| this.show_about(window, cx)))
            .on_action(
                cx.listener(|this, _: &menus::ShowKeyboardShortcuts, window, cx| this.show_shortcuts(window, cx)),
            )
            .on_action(cx.listener(|this, _: &menus::OpenDocumentation, _, cx| this.open_documentation(cx)))
            .on_action(cx.listener(|this, _: &menus::ReportIssue, _, cx| this.report_issue(cx)))
            .on_action(
                cx.listener(|this, a: &extension_bridge::RunExtensionCommand, window, cx| {
                    this.run_extension_command(a, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &OpenWorkspaceSettings, window, cx| this.open_workspace_settings(window, cx)),
            )
            .relative()
            .size_full()
            .bg(cx.token(Token::Background))
            .text_color(cx.token(Token::Foreground))
            .font_family(cx.global::<theme::ActiveTheme>().resolved.fonts.ui.clone())
            .child(self.render_title_bar(window, cx))
            .child(div().flex_1().min_h_0().child(self.dock_area.clone()))
            .when(s.workbench.status_bar && !self.in_zen_mode(), |d| {
                d.child(self.render_status_bar(cx))
            })
            .children(self.render_palette(cx))
    }
}

/// Windows の `canonicalize` が付ける `\\?\` を外す（`\\?\C:\work` → `C:\work`）。
/// 付いたままだと、表示が読みにくく、ターミナル（PowerShell）や外部のプログラムがそのフォルダを使えない。
pub fn simplify_path(path: PathBuf) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        let b = rest.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            return PathBuf::from(rest);
        }
        if let Some(unc) = rest.strip_prefix(r"UNC\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
    }
    path
}

/// 主サイドバー（ファイルツリーと検索）と副サイドバー（アウトラインや Git）の場所
/// （`workbench.side_bar_location`。VSCode と同じく、主を右にすると副は左になる）。
pub(crate) fn side_bars(cx: &App) -> (DockPlacement, DockPlacement) {
    match settings::ActiveSettings::get(cx).workbench.side_bar_location {
        settings::SideBarLocation::Left => (DockPlacement::Left, DockPlacement::Right),
        settings::SideBarLocation::Right => (DockPlacement::Right, DockPlacement::Left),
    }
}

impl Workspace {
    /// 左右のドックの中身を入れ替える（`workbench.side_bar_location` が変わったとき）。
    pub(crate) fn swap_side_bars(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dock_area.update(cx, |area, cx| {
            let take = |area: &DockArea, p: DockPlacement| -> Vec<_> {
                area.layout(p)
                    .map(|t| t.panels().filter_map(|id| area.panel(id).cloned()).collect())
                    .unwrap_or_default()
            };
            let (left, right) = (take(area, DockPlacement::Left), take(area, DockPlacement::Right));
            let sizes = (
                area.dock_size(DockPlacement::Left),
                area.dock_size(DockPlacement::Right),
            );
            let open = (
                area.is_dock_open(DockPlacement::Left),
                area.is_dock_open(DockPlacement::Right),
            );
            for (placement, panels, size, was_open) in [
                (DockPlacement::Left, right, sizes.1, open.1),
                (DockPlacement::Right, left, sizes.0, open.0),
            ] {
                let mut layout = DockLayout::tabs();
                for p in panels {
                    layout = layout.panel_view(p, cx);
                }
                area.set_dock(placement, layout, window, cx);
                if let Some(size) = size {
                    area.set_dock_size(placement, size, window, cx);
                }
                if area.is_dock_open(placement) != was_open {
                    area.toggle_dock(placement, window, cx);
                }
            }
        });
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn verbatim_prefixes_are_removed() {
        assert_eq!(
            simplify_path(PathBuf::from(r"\\?\A:\Project\x")),
            PathBuf::from(r"A:\Project\x")
        );
        assert_eq!(
            simplify_path(PathBuf::from(r"\\?\UNC\srv\share")),
            PathBuf::from(r"\\srv\share")
        );
        assert_eq!(simplify_path(PathBuf::from("/home/a")), PathBuf::from("/home/a"));
    }
}
