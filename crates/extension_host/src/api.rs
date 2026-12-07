//! UI とホストのあいだで使う型（ブラウザ版でも使う）。

use std::path::PathBuf;

use futures::channel::oneshot;
use serde::{Deserialize, Serialize};

/// Extension の ID → 設定のキー → 値。
pub type ExtensionSettings = std::collections::BTreeMap<String, serde_json::Map<String, serde_json::Value>>;

/// 色つきの 1 行（文字と `#rrggbbaa` の組の並び）。
pub type ColoredLine = Vec<(String, String)>;

/// UI スレッドにお願いすること。workspace が受け取って処理する。
pub enum UiRequest {
    Notify {
        extension: String,
        level: NoticeLevel,
        message: String,
    },
    ActiveDocument {
        reply: oneshot::Sender<Option<ActiveDocument>>,
    },
    ReplaceActiveText {
        text: String,
        reply: oneshot::Sender<Result<(), String>>,
    },
    /// ワークスペース内のファイルを開く（絶対パス）。
    OpenFile {
        path: PathBuf,
        line: Option<u32>,
    },
    /// エディタの表示の状態。
    EditorView {
        editor: u32,
        reply: oneshot::Sender<Option<EditorViewInfo>>,
    },
    EditorText {
        editor: u32,
        reply: oneshot::Sender<Option<String>>,
    },
    /// エディタの行を、描いている構文の色つきで（1.4.0）。色は `#rrggbbaa`。
    EditorLines {
        editor: u32,
        first: u32,
        last: u32,
        reply: oneshot::Sender<Option<Vec<ColoredLine>>>,
    },
    ScrollEditor {
        editor: u32,
        line: u32,
    },
    /// プロジェクトツリーの印を置き換える（この Extension の分、絶対パス）。
    DecorateFiles {
        extension: String,
        marks: Vec<(PathBuf, FileState)>,
    },
    /// 差分を開く（すでに開いていれば元を新しくする）。
    ShowDiff {
        extension: String,
        path: PathBuf,
        rel: String,
        base: String,
        base_label: String,
    },
    /// Extension の状態が変わった。そのビューを描き直す。
    Invalidate {
        extension: String,
    },
    /// タブのビュー（`location: tab`）を開く（1.5.0）。
    OpenTab {
        extension: String,
        view: String,
        instance: String,
        title: String,
    },
    /// タブの名前と未保存の印（1.5.0）。
    SetTab {
        extension: String,
        view: String,
        instance: String,
        title: String,
        dirty: bool,
    },
    /// クリップボードに入れる（1.5.0）。
    CopyText {
        text: String,
    },
    /// ステータスバーの、この Extension の項目（1.5.0）。
    SetStatus {
        extension: String,
        items: Vec<crate::ui::StatusItem>,
    },
    /// フォルダを選ぶ画面（1.6.0）。選ばれた絶対パスか、やめたら None。
    PickFolder {
        extension: String,
        title: String,
        reply: oneshot::Sender<Option<String>>,
    },
    /// 候補から選ぶ画面（1.6.0）。選ばれた key か、やめたら None。
    QuickPick {
        extension: String,
        placeholder: String,
        items: Vec<crate::ui::Choice>,
        /// Some なら、候補ではなく打った文字を返す欄（1.8.0 の input-box）。中身は欄の下の説明。
        input: Option<String>,
        reply: oneshot::Sender<Option<String>>,
    },
    /// フォルダを開く（1.6.0、確かめ済みの絶対パス）。
    OpenFolder {
        path: PathBuf,
    },
    /// 新しいターミナルで実行する（1.6.0）。
    RunInTerminal {
        extension: String,
        title: String,
        command: String,
        args: Vec<String>,
        cwd: PathBuf,
    },
    /// 裏で動かしているコマンドの出力（1.6.0）。`start` なら新しく始まった。
    TaskOutput {
        extension: String,
        id: String,
        title: String,
        text: String,
        start: bool,
    },
    /// 裏で動かしていたコマンドが終わった（1.6.0）。
    TaskDone {
        extension: String,
        id: String,
        code: i32,
    },
    /// ファイルの問題（1.6.0、この Extension の分、絶対パス）。
    SetDiagnostics {
        extension: String,
        path: PathBuf,
        items: Vec<crate::ui::Diagnostic>,
    },
    /// 行の終わりの注釈（1.7.0、この Extension の分、絶対パス）。
    SetAnnotations {
        extension: String,
        path: PathBuf,
        items: Vec<(u32, String)>,
        cursor_only: bool,
    },
    /// 前のエディタのカーソルに入れる（1.6.0）。
    InsertText {
        text: String,
        reply: oneshot::Sender<Result<(), String>>,
    },
    /// タイトルバーの実行の選択（1.6.0）。
    SetRunConfigs {
        extension: String,
        items: Vec<crate::ui::Choice>,
        selected: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoticeLevel {
    Info,
    Warning,
    Error,
}

/// プロジェクトツリーに出すファイルの状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileState {
    Modified,
    Added,
    Untracked,
    Deleted,
    Renamed,
    Conflicted,
    Ignored,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EditorViewInfo {
    pub version: u64,
    pub first_line: u32,
    pub last_line: u32,
    pub line_count: u32,
    pub cursor_line: u32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActiveDocument {
    /// ワークスペースからの相対パス（ワークスペースの外なら絶対パス）。
    pub path: String,
    pub language: String,
    pub text: String,
}
