//! エディタ（docs/ARCHITECTURE.md §7）。テキストの正本は gpui-kit の EditorState が持つ Rope だけ。

mod bookmarks;
pub use bookmarks::{ClearBookmarks, NextBookmark, PreviousBookmark, ToggleBookmark};
mod annotations;
mod structure;
pub use structure::{OutlineSymbol, ProjectRoot};
mod brackets;
mod conflicts;
pub use conflicts::{AcceptBothChanges, AcceptCurrentChange, AcceptIncomingChange, NextConflict, PreviousConflict};
pub mod editorconfig;
pub use editorconfig::EditorConfig;
mod signature;
pub use annotations::Annotation;
pub use brackets::{ExpandSelection, JumpToBracket, SelectToBracket, SelectionRanges, ShrinkSelection};
pub use signature::{HideSignatureHelp, ShowSignatureHelp, SignatureHelp, SignatureInfo};
mod coedit;
mod debug_marks;
mod decor;
pub use decor::EditorDecor;
mod line_ops;
pub use coedit::peer_color;
use line_ops::Case;
pub use line_ops::{
    DeleteDuplicateLines, DeleteLine, DuplicateLine, JoinLines, MoveLineDown, MoveLineUp, SortLinesAscending,
    SortLinesDescending, ToggleComment, TransformToLowercase, TransformToTitleCase, TransformToUppercase,
};
pub mod diff;
pub mod diff_view;
pub mod fields;
pub mod file;
mod find_panel;
mod quick_diff;

pub use find_panel::{FindNext, FindPrevious};
use find_panel::{FindPanel, FindPanelEvent};

use std::path::{Path, PathBuf};

use std::{ops::Range, rc::Rc, time::Duration};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, EntityInputHandler as _, EventEmitter, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, KeyBinding, ParentElement, Render, SharedString, Styled,
    Subscription, Task, Window, actions,
    assets::IconName,
    component::{
        Icon, Sizable as _,
        dock::{BasePanel, Panel, PanelEvent},
        h_flex,
        input::{
            Editor, EditorState, GoToDefinition, GutterStyle, InputEvent, Position, Replace, RopeExt as _, Search,
            TabSize, WhitespaceMode, WrappingIndent,
        },
    },
    div, px, relative,
};
use settings::{AutoSave, CursorBlinking, Eol, MultiCursorModifier, RenderWhitespace};
use theme::{Token, TokenColors as _};

pub use file::{LineEnding, LoadError, Loaded, TextEncoding};
use remote::RemoteExt as _;

pub mod languages;
pub use languages::{LanguageInfo, LanguageOverrides, PLAIN_TEXT};

/// ファイルの言語名（本体の一覧と言語の拡張機能の対応。無ければ [`PLAIN_TEXT`]）。
pub fn language_for(path: &Path, cx: &App) -> String {
    match cx.try_global::<LanguageOverrides>() {
        Some(o) => o.language_for(path).unwrap_or(PLAIN_TEXT).to_string(),
        None => LanguageOverrides::builtin()
            .language_for(path)
            .unwrap_or(PLAIN_TEXT)
            .to_string(),
    }
}

/// 言語の情報（本体の一覧と言語の拡張機能）。
pub fn language_info(language: &str, cx: &App) -> Option<LanguageInfo> {
    cx.try_global::<LanguageOverrides>()?.languages.get(language).cloned()
}

/// 言語の行コメントの印。
pub fn line_comment(language: &str, cx: &App) -> Option<String> {
    language_info(language, cx)?.line_comment
}

actions!(editor, [Save, AddNextOccurrence, SelectAllOccurrences]);

/// 保存の前の整形（`editor.format_on_save`）。言語サーバーを持つ Workspace が入れる。
/// 返すのは置き換え（バイトの範囲と新しい文字列）。言語サーバーがなければ None。
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub struct FormatOnSave(pub Rc<dyn Fn(&Path, &mut App) -> Option<Task<anyhow::Result<Vec<(Range<usize>, String)>>>>>);

impl gpui_kit::Global for FormatOnSave {}

const CONTEXT: &str = "EditorPanel";

pub fn init(cx: &mut App) {
    find_panel::init(cx);
    if !cx.has_global::<LanguageOverrides>() {
        cx.set_global(LanguageOverrides::builtin());
    }
    cx.bind_keys([
        KeyBinding::new("ctrl-s", Save, Some(CONTEXT)),
        KeyBinding::new("f12", GoToDefinition, Some(CONTEXT)),
        KeyBinding::new("ctrl-d", AddNextOccurrence, Some(CONTEXT)),
        // Ctrl+Y に加えて、Ctrl+Shift+Z でもやり直す（VS Code と同じ）。
        KeyBinding::new("ctrl-shift-z", gpui_kit::component::input::Redo, Some("Input")),
        KeyBinding::new("alt-up", MoveLineUp, Some(CONTEXT)),
        KeyBinding::new("alt-down", MoveLineDown, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-d", DuplicateLine, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-k", DeleteLine, Some(CONTEXT)),
        KeyBinding::new("ctrl-/", ToggleComment, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-l", SelectAllOccurrences, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-\\", JumpToBracket, Some(CONTEXT)),
        // Shift を押すと `\` は `|` として届くことがある（`ctrl-~` と同じ）。
        KeyBinding::new("ctrl-|", JumpToBracket, Some(CONTEXT)),
        KeyBinding::new("shift-alt-right", ExpandSelection, Some(CONTEXT)),
        KeyBinding::new("shift-alt-left", ShrinkSelection, Some(CONTEXT)),
        // ブックマーク（VS Code の Bookmarks と同じキー）。
        KeyBinding::new("ctrl-alt-k", ToggleBookmark, Some(CONTEXT)),
        KeyBinding::new("ctrl-alt-l", NextBookmark, Some(CONTEXT)),
        KeyBinding::new("ctrl-alt-j", PreviousBookmark, Some(CONTEXT)),
        // 引数のヒント（VS Code と同じ）。
        KeyBinding::new("ctrl-shift-space", ShowSignatureHelp, Some(CONTEXT)),
        KeyBinding::new("escape", HideSignatureHelp, Some(CONTEXT)),
    ]);
    // macOS だけ Cmd でも。ほかの OS で足すと、メニューに「Win+/」と出てしまう。
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-/", ToggleComment, Some(CONTEXT)),
        KeyBinding::new("cmd-d", AddNextOccurrence, Some(CONTEXT)),
        KeyBinding::new("cmd-shift-l", SelectAllOccurrences, Some(CONTEXT)),
    ]);
}

/// ワークスペースに伝えるイベント。
#[derive(Clone, Debug)]
pub enum EditorEvent {
    /// フォーカスを得た（アクティブなエディタになった）。
    Activated,
    /// 未保存かどうか、またはカーソルが変わった。
    Changed,
    /// テキストが編集された。
    Edited,
    Saved,
    SaveFailed(String),
    /// 未保存の変更があるうちに、ディスク上のファイルがほかで変わった。
    ChangedOnDisk,
    /// タブが隠れた（ほかのタブが前に出た）。
    Deactivated,
    /// 未保存のタブの × が押された（保存するかを聞いてから閉じる）。
    CloseRequested,
    /// 行番号の左（ブレークポイントの列）が押された（0 から数えた行）。
    BreakpointClicked(usize),
}

pub struct EditorPanel {
    path: PathBuf,
    language: SharedString,
    line_ending: LineEnding,
    /// 文字コード（読んだときのもので保存する）。
    encoding: TextEncoding,
    state: Entity<EditorState>,
    focus: FocusHandle,
    version: u64,
    saved_version: u64,
    saving: bool,
    find_panel: Option<Entity<FindPanel>>,
    /// テキストが変わるたびに増える番号（言語サーバーとの同期に使う。共有して読む）。
    edit_version: std::rc::Rc<std::cell::Cell<u64>>,
    /// エディタの右側に置くビュー（Extension の MiniMap など）。
    side: Vec<gpui_kit::AnyView>,
    /// 行番号の横の変更の印。
    quick_diff: quick_diff::QuickDiff,
    /// デバッグの印（止まっている行）。
    debug_marks: debug_marks::DebugMarks,
    /// 中身から推し量ったインデント（`editor.detect_indentation`）。設定より優先する。
    detected_indent: Option<TabSize>,
    /// 自動保存の待ち。
    auto_save: Option<Task<()>>,
    window: AnyWindowHandle,
    /// カーソルのある行（1 始まり。行番号の相対表示が読む）。
    cursor_line: Rc<std::cell::Cell<usize>>,
    /// 同時編集（共同開発のあいだ）。
    coedit: Option<coedit::CoEdit>,
    coedit_starting: bool,
    /// 書き換えられない（共同開発で、閲覧のみ）。
    readonly: bool,
    /// ディスク上の中身として知っているもの（最後に読んだか保存したもの）の印。ほかで変わったかを見分ける。
    disk_hash: u64,
    /// 対応する括弧の枠と、最後に調べた (版, カーソル)。
    bracket_marks: Option<gpui_kit::component::input::RangeDecorationCollection>,
    bracket_key: Option<(u64, usize)>,
    /// 選択を広げた履歴（狭めるときに戻る）。
    selection_stack: Vec<Range<usize>>,
    bookmarks: bookmarks::Bookmarks,
    /// 引数のヒント。
    signature: signature::SignatureState,
    /// 行の横の注釈（インレイヒントなど）。
    annotations: annotations::Annotations,
    /// パンくずとスティッキースクロールの記号。
    structure: structure::Structure,
    /// `.editorconfig` の値（設定より優先する）。
    editorconfig: EditorConfig,
    /// マージの衝突。
    conflicts: conflicts::Conflicts,
    _subscriptions: Vec<Subscription>,
}

impl EditorPanel {
    pub fn new(path: PathBuf, loaded: Loaded, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language: SharedString = language_for(&path, cx).into();
        let detected_indent =
            file::detect_indentation(&loaded.text).map(|(tab_size, hard_tabs)| TabSize { tab_size, hard_tabs });
        // 改行のないファイル（新しいファイルなど）は、設定の改行コードにする。
        let line_ending = if loaded.text.contains('\n') {
            loaded.line_ending
        } else {
            match settings::ActiveSettings::get(cx).files_for(&language).eol {
                Eol::Lf => LineEnding::Lf,
                Eol::Crlf => LineEnding::Crlf,
                Eol::Auto if cfg!(windows) => LineEnding::Crlf,
                Eol::Auto => LineEnding::Lf,
            }
        };
        let disk_hash = coedit::text_hash(&loaded.text);
        let encoding = loaded.encoding;
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language.clone())
                .line_number(true)
                .indent_guides(true)
                // 組み込みの検索バーは使わない（Ctrl+F は EditorPanel の Atom 式パネルが受け取る）。
                .searchable(false)
                .tab_size(TabSize {
                    tab_size: 4,
                    hard_tabs: false,
                })
                .default_value(loaded.text)
        });
        let subs = vec![
            cx.subscribe(&state, |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let was_dirty = this.is_dirty();
                    this.version += 1;
                    this.edit_version.set(this.edit_version.get() + 1);
                    this.quick_diff_changed(cx);
                    this.conflicts_on_change(cx);
                    cx.emit(EditorEvent::Edited);
                    if !was_dirty {
                        cx.notify();
                    }
                    cx.emit(EditorEvent::Changed);
                    this.schedule_auto_save(cx);
                }
                InputEvent::Focus => cx.emit(EditorEvent::Activated),
                InputEvent::Blur if this.files_settings(cx).auto_save == AutoSave::OnFocusChange => {
                    this.save_if_dirty(cx);
                }
                _ => {}
            }),
            // 引数のヒント: `(`・`,` で開き、`)` で閉じる。フォーカスが外れたら閉じる。
            cx.subscribe(&state, |this, _, event: &InputEvent, cx| {
                if let InputEvent::Blur = event {
                    this.hide_signature(cx)
                }
            }),
            // 文字が変わった知らせはカーソルが動く前に来るので、状態が落ち着いてから見る。
            cx.observe_in(&state, window, |this: &mut Self, _, window, cx| {
                this.signature_on_update(window, cx)
            }),
            // 行番号の左（ブレークポイントの列）が押された。
            cx.subscribe(
                &state,
                |_, _, event: &gpui_kit::component::input::GutterClickEvent, cx| {
                    cx.emit(EditorEvent::BreakpointClicked(event.line))
                },
            ),
            // 同時編集: 自分の編集をホストへ。
            cx.subscribe(
                &state,
                |this, _, event: &gpui_kit::component::input::InputEditsEvent, cx| this.coedit_local(event, cx),
            ),
            // カーソル移動も含め、エディタの状態が変わったらステータスバーへ伝える。
            cx.observe(&state, |this: &mut Self, state, cx| {
                this.cursor_line.set(state.read(cx).cursor_position().line as usize + 1);
                this.send_cursor(cx);
                this.update_bracket_match(cx);
                this.structure_on_update(cx);
                this.annotations_on_cursor(cx);
                cx.emit(EditorEvent::Changed)
            }),
            // 設定が変わったら、開いているエディタにもすぐ反映する。
            cx.observe_global_in::<settings::ActiveSettings>(window, |this, window, cx| {
                this.apply_settings(window, cx)
            }),
            // テーマや拡張機能（Rainbow Indent など）が変わったら、縦線と括弧の色を付け直す。
            cx.observe_global_in::<EditorDecor>(window, |this, window, cx| this.apply_settings(window, cx)),
        ];
        let mut this = EditorPanel {
            path,
            language,
            line_ending,
            encoding,
            state,
            focus: cx.focus_handle(),
            version: 0,
            saved_version: 0,
            saving: false,
            find_panel: None,
            edit_version: Default::default(),
            side: Vec::new(),
            quick_diff: Default::default(),
            debug_marks: Default::default(),
            detected_indent,
            auto_save: None,
            window: window.window_handle(),
            cursor_line: Rc::new(std::cell::Cell::new(1)),
            coedit: None,
            coedit_starting: false,
            readonly: false,
            disk_hash,
            bracket_marks: None,
            bracket_key: None,
            selection_stack: Vec::new(),
            bookmarks: Default::default(),
            signature: Default::default(),
            annotations: Default::default(),
            structure: Default::default(),
            editorconfig: Default::default(),
            conflicts: Default::default(),
            _subscriptions: subs,
        };
        this.apply_settings(window, cx);
        this.load_editorconfig(cx);
        this.conflicts_on_change(cx);
        // 変更の印の帯を先に用意する（印が届いたときに行番号の欄が広がって、文が右へずれないように）。
        this.reserve_quick_diff(cx);
        this
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// ディスク上のファイルが変わったかもしれない（フォルダの見張りから）。ほかで変わっていて、未保存の変更が
    /// なければ、その中身にする（元に戻すで戻せる）。未保存の変更があれば [`EditorEvent::ChangedOnDisk`] で知らせる。
    /// 同時編集で入っている人は読み直さない（持ち主のアプリが読み直して、その変更が届く）。
    pub fn check_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let guest = remote::RemoteExt::host_info(&**cx).me.is_some();
        if self.coedit.is_some() && (guest || cfg!(target_family = "wasm")) {
            return;
        }
        let load = file::load(cx.remote(), self.path.clone());
        cx.spawn_in(window, async move |this, cx| {
            let Ok(loaded) = load.await else { return };
            this.update_in(cx, |this, window, cx| {
                let hash = coedit::text_hash(&loaded.text);
                if hash == this.disk_hash {
                    return;
                }
                this.disk_hash = hash;
                let mine = this.state.read(cx).value().to_string();
                if mine == loaded.text {
                    return;
                }
                if this.is_dirty() {
                    cx.emit(EditorEvent::ChangedOnDisk);
                    return;
                }
                let (range, text) = coedit::minimal_edit(&mine, &loaded.text);
                this.apply_edits(vec![(range, text)], window, cx);
                // 編集の知らせ（版が上がる）のあとで、保存済みにする。
                cx.spawn(async move |this, cx| {
                    this.update(cx, |this, cx| {
                        this.saved_version = this.version;
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            })
            .ok();
        })
        .detach();
    }

    /// 書き換えられないようにする（共同開発で、閲覧のみのとき）。
    pub fn set_readonly(&mut self, readonly: bool, cx: &mut Context<Self>) {
        self.readonly = readonly;
        cx.notify();
    }

    pub fn file_name(&self) -> SharedString {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
            .into()
    }

    pub fn is_dirty(&self) -> bool {
        self.version != self.saved_version
    }

    pub fn language(&self) -> &SharedString {
        &self.language
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    pub fn encoding(&self) -> TextEncoding {
        self.encoding
    }

    pub fn cursor(&self, cx: &App) -> Position {
        self.state.read(cx).cursor_position()
    }

    /// 保存する。設定に従って整形・手直ししてから、Rope のスナップショット（O(1)）を書き出す。
    /// 返り値のタスクは保存が終わると完了する（未保存の確認ダイアログから待つため）。
    pub fn save(&mut self, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let (editor_s, files_s) = (self.editor_settings(cx), self.files_settings(cx));
        let format = editor_s
            .format_on_save
            .then(|| cx.try_global::<FormatOnSave>().cloned())
            .flatten()
            .and_then(|f| (f.0)(&self.path, cx));
        let ec = &self.editorconfig;
        let fixes = file::SaveFixes {
            trim_trailing_whitespace: ec.trim_trailing_whitespace.unwrap_or(files_s.trim_trailing_whitespace),
            insert_final_newline: ec.insert_final_newline.unwrap_or(files_s.insert_final_newline),
            trim_final_newlines: files_s.trim_final_newlines,
        };
        self.saving = true;
        self.auto_save = None;
        let window = self.window;
        cx.spawn(async move |this, cx| {
            if let Some(format) = format {
                match format.await {
                    Ok(edits) if !edits.is_empty() => {
                        cx.update_window(window, |_, window, cx| {
                            this.update(cx, |this, cx| this.apply_edits(edits, window, cx)).ok();
                        })
                        .ok();
                    }
                    Ok(_) => {}
                    // 整形できなくても保存はする。
                    Err(e) => log::warn!("保存前の整形ができなかった: {e}"),
                }
            }
            cx.update_window(window, |_, window, cx| {
                this.update(cx, |this, cx| {
                    let text = this.state.read(cx).value().to_string();
                    let edits = file::save_fixes(&text, fixes);
                    if !edits.is_empty() {
                        this.apply_edits(edits, window, cx);
                    }
                })
                .ok();
            })
            .ok();
            let encoding = this.update(cx, |this, _| this.encoding).unwrap_or_default();
            let Ok((rope, version, path, line_ending, client)) = this.update(cx, |this, cx| {
                // これから書く中身を、ディスク上の中身として覚える（自分の保存を、ほかでの変化と見なさない）。
                this.disk_hash = coedit::text_hash(&this.state.read(cx).value());
                (
                    this.state.read(cx).text().clone(),
                    this.version,
                    this.path.clone(),
                    this.line_ending,
                    cx.remote(),
                )
            }) else {
                return Err("closed".into());
            };
            let bytes = cx
                .background_spawn(async move { file::encode_as(rope.chunks(), line_ending, encoding) })
                .await;
            let result = client.write_file(&path, bytes).await.map_err(|e| e.to_string());
            this.update(cx, |this, cx| {
                this.saving = false;
                match &result {
                    Ok(()) => {
                        this.saved_version = this.saved_version.max(version);
                        if this.version == version {
                            let text = this.state.read(cx).value().to_string();
                            this.coedit_saved(&text);
                        }
                        cx.emit(EditorEvent::Saved);
                    }
                    Err(e) => {
                        log::error!("{} を保存できなかった: {e}", this.path.display());
                        cx.emit(EditorEvent::SaveFailed(e.clone()));
                    }
                }
                cx.notify();
            })
            .ok();
            result
        })
    }

    /// 未保存なら保存する（自動保存）。
    pub fn save_if_dirty(&mut self, cx: &mut Context<Self>) {
        if self.is_dirty() && !self.saving {
            self.save(cx).detach();
        }
    }

    /// `files.auto_save` が `after_delay` なら、最後の編集から少し待って保存する。
    fn schedule_auto_save(&mut self, cx: &mut Context<Self>) {
        let files = self.files_settings(cx);
        if files.auto_save != AutoSave::AfterDelay {
            return;
        }
        let delay = Duration::from_millis(files.auto_save_delay.max(100));
        self.auto_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| {
                this.auto_save = None;
                this.save_if_dirty(cx);
            })
            .ok();
        }));
    }

    /// テキストを置き換える（範囲はバイト。後ろのものから順に並べて渡す）。カーソルの行と列は保つ。
    pub fn apply_edits(&mut self, edits: Vec<(Range<usize>, String)>, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| {
            let cursor = state.cursor_position();
            for (range, text) in edits {
                let rope = state.text();
                let start = rope.offset_to_offset_utf16(range.start.min(rope.len()));
                let end = rope.offset_to_offset_utf16(range.end.min(rope.len()));
                state.replace_text_in_range(Some(start..end), &text, window, cx);
            }
            state.set_cursor_position(cursor, window, cx);
        });
    }

    /// `.editorconfig` を探して読み、インデントと保存のしかたに当てる。
    fn load_editorconfig(&mut self, cx: &mut Context<Self>) {
        let task = editorconfig::load(cx.remote(), self.path.clone());
        let window = self.window;
        cx.spawn(async move |this, cx| {
            let config = task.await;
            if config.is_empty() {
                return;
            }
            cx.update_window(window, |_, window, cx| {
                this.update(cx, |this, cx| this.set_editorconfig(config, window, cx))
                    .ok();
            })
            .ok();
        })
        .detach();
    }

    /// `.editorconfig` の値を当てる（改行コードは次の保存から）。
    pub fn set_editorconfig(&mut self, config: EditorConfig, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(eol) = config.end_of_line {
            self.line_ending = eol;
        }
        self.editorconfig = config;
        self.apply_settings(window, cx);
        cx.emit(EditorEvent::Changed);
    }

    /// この言語で使うエディタの設定（`"[言語]"` の上書きを重ねたもの）。
    fn editor_settings(&self, cx: &App) -> settings::EditorSettings {
        settings::ActiveSettings::get(cx).editor_for(&self.language)
    }

    /// この言語で使うファイルの設定（`"[言語]"` の上書きを重ねたもの）。
    fn files_settings(&self, cx: &App) -> settings::FilesSettings {
        settings::ActiveSettings::get(cx).files_for(&self.language)
    }

    /// Ctrl+D: 選んでいる文字（なければカーソルの単語）の、次に出てくる所も選ぶ。
    fn add_next_occurrence(&mut self, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| {
            let range = state.selected_range();
            let text = state.text().clone();
            if range.is_empty() {
                if let Some(word) = text.word_range(range.start) {
                    state.set_selected_range(word, cx);
                }
                return;
            }
            let needle = text.slice(range.clone()).to_string();
            let hay = text.to_string();
            let found = hay[range.end..]
                .find(&needle)
                .map(|i| range.end + i)
                .or_else(|| hay[..range.start].find(&needle));
            if let Some(start) = found {
                state.add_selection(start..start + needle.len(), cx);
            }
        });
    }

    /// Ctrl+Shift+L: 選んでいる文字（なければカーソルの単語）が出てくる所を、すべて選ぶ。
    fn select_all_occurrences(&mut self, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| {
            let text = state.text().clone();
            let mut range = state.selected_range();
            if range.is_empty() {
                match text.word_range(range.start) {
                    Some(word) => range = word,
                    None => return,
                }
            }
            let needle = text.slice(range.clone()).to_string();
            let hay = text.to_string();
            state.set_selected_range(range.clone(), cx);
            for (start, _) in hay.match_indices(&needle) {
                if start != range.start {
                    state.add_selection(start..start + needle.len(), cx);
                }
            }
        });
    }

    fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.editor_settings(cx);
        let mut tab = match self.detected_indent {
            Some(t) if s.detect_indentation => t,
            _ => TabSize {
                tab_size: s.tab_size,
                hard_tabs: s.hard_tabs,
            },
        };
        // `.editorconfig` に書かれていれば、それを使う。
        if let Some(hard_tabs) = self.editorconfig.hard_tabs {
            tab.hard_tabs = hard_tabs;
        }
        if let Some(size) = self.editorconfig.indent_size {
            tab.tab_size = size;
        }
        self.state.update(cx, |state, cx| {
            state.set_tab_size(tab, cx);
            state.set_soft_wrap(s.soft_wrap, window, cx);
            state.set_wrapping_indent(
                match s.wrapping_indent {
                    settings::WrappingIndent::None => WrappingIndent::None,
                    settings::WrappingIndent::Same => WrappingIndent::Same,
                },
                window,
                cx,
            );
            state.set_line_number(s.line_numbers, window, cx);
            state.set_indent_guides(s.indent_guides, window, cx);
            state.set_whitespace_mode(
                match s.render_whitespace {
                    RenderWhitespace::None => WhitespaceMode::None,
                    RenderWhitespace::Boundary => WhitespaceMode::Boundary,
                    RenderWhitespace::Selection => WhitespaceMode::Selection,
                    RenderWhitespace::Trailing => WhitespaceMode::Trailing,
                    RenderWhitespace::All => WhitespaceMode::All,
                },
                cx,
            );
            state.set_folding(s.folding, window, cx);
            state.set_auto_close(s.auto_closing_brackets, window, cx);
            state.set_smart_indent(s.auto_indent, window, cx);
            state.set_scroll_beyond_last_line((!s.scroll_beyond_last_line).then_some(0), window, cx);
            state.set_cursor_surrounding_lines(
                (s.cursor_surrounding_lines > 0).then_some(s.cursor_surrounding_lines),
                window,
                cx,
            );
            state.set_active_line_only_when_focused(s.highlight_line_only_when_focused, window, cx);
            state.set_rulers(s.rulers.clone(), cx);
            state.set_multi_cursor_with_ctrl(s.multi_cursor_modifier == MultiCursorModifier::CtrlCmd);
            if let Some(d) = cx.try_global::<EditorDecor>().cloned() {
                state.set_indent_style(d.indent, cx);
                state.set_bracket_colors(d.brackets, cx);
            }
        });
        let blink = match s.cursor_blinking {
            CursorBlinking::Blink => gpui_kit::component::input::CursorBlink::default(),
            CursorBlinking::Solid => gpui_kit::component::input::CursorBlink::steady(),
        };
        gpui_kit::component::Theme::global_mut(cx).cursor_blink = blink;
        cx.notify();
    }

    pub fn edit_version(&self) -> std::rc::Rc<std::cell::Cell<u64>> {
        self.edit_version.clone()
    }

    /// エディタの右側にビューを足す（Extension の `location: editor`）。
    pub fn add_side_view(&mut self, view: gpui_kit::AnyView, cx: &mut Context<Self>) {
        self.side.push(view);
        cx.notify();
    }

    pub fn state(&self) -> &Entity<EditorState> {
        &self.state
    }

    /// 言語サーバーの診断を表示する（波線と、ホバーでの内容）。
    pub fn set_diagnostics(&mut self, diagnostics: &[lsp_types::Diagnostic], cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            if let Some(set) = s.diagnostics_mut() {
                set.clear();
                for d in diagnostics {
                    set.push(d.clone());
                }
            }
            cx.notify();
        });
    }

    /// 指定した位置（行・文字。0 始まり）へ移動してフォーカスする。
    pub fn go_to(&mut self, position: lsp_types::Position, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            s.set_cursor_position(position, window, cx);
            s.focus(window, cx);
        });
    }

    /// いまの中身。
    pub fn text(&self, cx: &App) -> String {
        self.state.read(cx).value().to_string()
    }

    /// 控えの中身に戻す（全体を置き換える。未保存のまま、元に戻すで戻せる）。
    pub fn restore_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mine = self.text(cx);
        let (range, new) = coedit::minimal_edit(&mine, text);
        self.apply_edits(vec![(range, new)], window, cx);
    }

    /// 行の数。
    pub fn line_count(&self, cx: &App) -> usize {
        self.state.read(cx).text().lines_len()
    }

    pub fn is_saving(&self) -> bool {
        self.saving
    }

    /// ファイル内検索（Atom 式の下部パネル）を開く。
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(false, window, cx);
    }

    fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let panel = match &self.find_panel {
            Some(p) => p.clone(),
            None => {
                let state = self.state.clone();
                let p = cx.new(|cx| FindPanel::new(state, window, cx));
                self._subscriptions
                    .push(cx.subscribe(&p, |this, _, e: &FindPanelEvent, cx| match e {
                        FindPanelEvent::Closed => {
                            this.find_panel = None;
                            cx.notify();
                        }
                    }));
                self.find_panel = Some(p.clone());
                p
            }
        };
        panel.update(cx, |p, cx| p.activate(replace, window, cx));
        cx.notify();
    }
}

impl EventEmitter<PanelEvent> for EditorPanel {}
impl EventEmitter<EditorEvent> for EditorPanel {}

impl Focusable for EditorPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.read(cx).focus_handle(cx)
    }
}

impl BasePanel for EditorPanel {
    fn panel_name(&self) -> &'static str {
        "nucleus.editor"
    }

    /// Atom と同じく、未保存のタブには閉じるボタンの代わりに ● を出す。
    /// 未保存のまま閉じるときは Workspace の「タブを閉じる」で確認する。
    fn closable(&self, _: &App) -> bool {
        true
    }

    /// タブが見える側になった（タブを切り替えた）: いまのエディタにして、カーソルをここへ移す。
    /// 隠れた: ほかのエディタが「いまのエディタ」になるか、なければワークスペースが受ける。
    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        if active {
            self.state.update(cx, |s, cx| s.focus(window, cx));
            cx.emit(EditorEvent::Activated);
        } else {
            cx.emit(EditorEvent::Deactivated);
        }
    }

    /// タブの × : 未保存なら閉じずに、保存するかを聞いてもらう（ワークスペースが閉じる）。
    fn request_close(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_dirty() {
            cx.emit(EditorEvent::CloseRequested);
            return false;
        }
        true
    }
}

impl Panel for EditorPanel {
    // tab_name を返さないと、タブバーは title（アイコンと未保存マーク）を描く。

    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .child(
                Icon::new(IconName::FileCode)
                    .small()
                    .text_color(cx.token(Token::ListHighlightForeground)),
            )
            .child(self.file_name())
            .when(self.is_dirty(), |d| {
                // Atom 式: 未保存は modified 色の丸で示す。
                d.child(div().size(px(8.)).rounded_full().bg(cx.token(Token::HighlightModified)))
            })
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

use gpui_kit::prelude::FluentBuilder as _;

impl Render for EditorPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = &self.focus;
        let s = self.editor_settings(cx);
        let line_height = s.line_height.clamp(1.0, 3.0);
        // editor.relative_line_numbers: 行番号はカーソルの行からの距離（カーソルの行は本来の番号）。
        let gutter = if s.relative_line_numbers {
            GutterStyle::default().with_relative_line_numbers(self.cursor_line.clone())
        } else {
            GutterStyle::default()
        };
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Save, _, cx| this.save(cx).detach()))
            .on_action(cx.listener(|this, _: &AddNextOccurrence, _, cx| this.add_next_occurrence(cx)))
            .on_action(cx.listener(|this, _: &MoveLineUp, window, cx| this.move_line(false, window, cx)))
            .on_action(cx.listener(|this, _: &MoveLineDown, window, cx| this.move_line(true, window, cx)))
            .on_action(cx.listener(|this, _: &DuplicateLine, window, cx| this.duplicate_line(window, cx)))
            .on_action(cx.listener(|this, _: &DeleteLine, window, cx| this.delete_line(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleComment, window, cx| this.toggle_line_comment(window, cx)))
            .on_action(cx.listener(|this, _: &SelectAllOccurrences, _, cx| this.select_all_occurrences(cx)))
            .on_action(cx.listener(|this, _: &SortLinesAscending, window, cx| this.sort_lines(false, window, cx)))
            .on_action(cx.listener(|this, _: &SortLinesDescending, window, cx| this.sort_lines(true, window, cx)))
            .on_action(
                cx.listener(|this, _: &DeleteDuplicateLines, window, cx| this.delete_duplicate_lines(window, cx)),
            )
            .on_action(cx.listener(|this, _: &JumpToBracket, _, cx| this.jump_to_bracket(false, cx)))
            .on_action(cx.listener(|this, _: &SelectToBracket, _, cx| this.jump_to_bracket(true, cx)))
            .on_action(cx.listener(|this, _: &ExpandSelection, window, cx| this.expand_selection(window, cx)))
            .on_action(cx.listener(|this, _: &ShrinkSelection, _, cx| this.shrink_selection(cx)))
            .on_action(cx.listener(|this, _: &ToggleBookmark, _, cx| this.toggle_bookmark(cx)))
            .on_action(cx.listener(|this, _: &AcceptCurrentChange, window, cx| {
                this.resolve_conflict(conflicts::Choice::Current, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AcceptIncomingChange, window, cx| {
                this.resolve_conflict(conflicts::Choice::Incoming, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AcceptBothChanges, window, cx| {
                this.resolve_conflict(conflicts::Choice::Both, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextConflict, window, cx| this.jump_to_conflict(true, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousConflict, window, cx| this.jump_to_conflict(false, window, cx)))
            .on_action(cx.listener(|this, _: &NextBookmark, window, cx| this.jump_to_bookmark(true, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousBookmark, window, cx| this.jump_to_bookmark(false, window, cx)))
            .on_action(cx.listener(|this, _: &ClearBookmarks, _, cx| this.clear_bookmarks(cx)))
            .on_action(cx.listener(|this, _: &ShowSignatureHelp, window, cx| this.request_signature(window, cx)))
            .on_action(cx.listener(|this, _: &HideSignatureHelp, _, cx| {
                if this.signature_is_open() {
                    this.hide_signature(cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &JoinLines, window, cx| this.join_lines(window, cx)))
            .on_action(
                cx.listener(|this, _: &TransformToUppercase, window, cx| this.transform_case(Case::Upper, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &TransformToLowercase, window, cx| this.transform_case(Case::Lower, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &TransformToTitleCase, window, cx| this.transform_case(Case::Title, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Search, window, cx| this.open_find(false, window, cx)))
            .on_action(cx.listener(|this, _: &Replace, window, cx| this.open_find(true, window, cx)))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| match &this.find_panel {
                Some(p) => p.update(cx, |p, cx| p.find_next(cx)),
                None => this.open_find(false, window, cx),
            }))
            .on_action(
                cx.listener(|this, _: &FindPrevious, window, cx| match &this.find_panel {
                    Some(p) => p.update(cx, |p, cx| p.find_previous(cx)),
                    None => this.open_find(false, window, cx),
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.token(Token::HighlightEditorBackground))
            .children(self.render_breadcrumbs(cx))
            .children(self.render_conflict_bar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(
                                Editor::new(&self.state)
                                    .readonly(self.readonly)
                                    .gutter_style(gutter)
                                    .bordered(false)
                                    .h_full()
                                    .line_height(relative(line_height)),
                            )
                            .children(self.render_sticky(cx)),
                    )
                    .children(self.side.iter().cloned()),
            )
            .children(self.find_panel.clone())
            .children(self.render_signature(cx))
    }
}
