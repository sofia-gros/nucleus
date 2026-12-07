//! 拡張機能について、画面とホストのあいだで送り合うもの。
//!
//! remote の取り決めの中では、ただのバイト列（`Request::Extension`、`Event::Extension`）として運ぶ。
//! 中身はここの型を postcard で符号化したもの。WASM を動かすのはホスト（host クレート）で、
//! 画面は [`Call`] を送り、ホストは [`Reply`] を返す。拡張機能から画面へのお願い（[`Ask`]）は
//! ホストから [`Notice`] で届き、画面は [`Call::Answer`] で答える。
//!
//! **互換性**: enum は最後に足すだけにする（postcard は番号で送る）。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{
    api::{ActiveDocument, ColoredLine, EditorViewInfo, FileState, NoticeLevel},
    ui::{
        CanvasImage, CanvasOptions, Choice, Diagnostic, FormField, Node, QueryResult, StatusItem, TextLine, UiEvent,
        WorkspaceEvent,
    },
};

/// 画面 → ホスト。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Call {
    /// 拡張機能を探して読み、WASM を起動し始める。返事は [`Reply::Packages`]。
    /// 起動の結果は 1 つずつ [`Notice::Started`] で届く。
    Start {
        disabled: Vec<String>,
    },
    /// 入れたばかりの拡張機能（フォルダ）を読んで起動する。返事は [`Reply::Package`]。
    AddInstalled {
        dir: String,
    },
    RunCommand {
        extension: String,
        command: String,
    },
    /// ビューを描いてもらう。返事は [`Reply::Rendered`]。
    Render {
        extension: String,
        view: String,
    },
    UiEvent {
        extension: String,
        view: String,
        key: String,
        event: UiEvent,
    },
    /// 動いているすべての拡張機能に知らせる。
    Broadcast(WorkspaceEvent),
    /// ワークスペースのルート（拡張機能のファイル関数の基準）。
    SetRoot(Option<String>),
    /// 利用者が変えた拡張機能の設定（JSON）。返事は [`Reply::Bool`]（変わったか）。
    SetSettings(String),
    Answer {
        ask: u64,
        answer: Answer,
    },
    /// 公開されている一覧（index.json）を読む。返事は [`Reply::Json`]。
    FetchIndex {
        url: String,
    },
    /// 一覧の 1 つ（JSON）を入れる。返事は [`Reply::Path`]（入れたフォルダ）。
    Install {
        entry: String,
        index_url: String,
    },
    Uninstall {
        id: String,
    },
    /// 1.6.0: 補完・ホバーを尋ねる（`view` は `$complete` か `$hover`）。返事は [`Reply::Query`]。
    Query {
        extension: String,
        view: String,
        key: String,
        json: String,
    },
}

/// ホスト → 画面（[`Call`] への返事）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Reply {
    Done,
    Bool(bool),
    Packages {
        packages: Vec<Package>,
        /// 読めなかったもの（場所と理由）。
        failed: Vec<(String, Vec<String>)>,
    },
    Package(Package),
    Rendered(Box<Rendered>),
    Json(String),
    Path(String),
    /// 1.6.0: 補完・ホバーの答え。
    Query(QueryResult),
}

/// ホスト → 画面（頼まれていない知らせ）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Notice {
    /// WASM の起動が終わった（かかったミリ秒、または失敗の理由）。
    Started { id: String, result: Result<u64, String> },
    /// 拡張機能から画面へのお願い。答えが要るものは [`Call::Answer`] で答える。
    Ask { ask: u64, request: Ask },
}

/// 拡張機能の中身（WASM を除く、画面で読むファイル）。画面側は `loader::load` で読む。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Package {
    pub builtin: bool,
    /// ユーザーのもののフォルダ。
    pub dir: Option<String>,
    /// 相対パスと中身（extension.yaml、テーマ、文言）。
    pub files: Vec<(String, Vec<u8>)>,
}

/// `render` の結果: 要素の木と、canvas に足す文字（canvas の key ごと）。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Rendered {
    pub nodes: Vec<Node>,
    pub texts: HashMap<String, Vec<TextLine>>,
    /// canvas に描く画像（1.5.0）。パスは絶対パス。
    pub images: HashMap<String, Vec<CanvasImage>>,
    /// canvas の操作（1.5.0）。
    pub options: HashMap<String, CanvasOptions>,
    /// フォームの部品（1.6.0）。
    pub fields: HashMap<String, FormField>,
    /// 決まった幅の欄（1.6.0、section の key → px）。
    #[serde(default)]
    pub panes: HashMap<String, f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Ask {
    Notify {
        extension: String,
        level: NoticeLevel,
        message: String,
    },
    ActiveDocument,
    ReplaceActiveText {
        text: String,
    },
    OpenFile {
        path: String,
        line: Option<u32>,
    },
    EditorView {
        editor: u32,
    },
    EditorText {
        editor: u32,
    },
    EditorLines {
        editor: u32,
        first: u32,
        last: u32,
    },
    ScrollEditor {
        editor: u32,
        line: u32,
    },
    DecorateFiles {
        extension: String,
        marks: Vec<(String, FileState)>,
    },
    ShowDiff {
        extension: String,
        path: String,
        rel: String,
        base: String,
        base_label: String,
    },
    Invalidate {
        extension: String,
    },
    /// 1.5.0: タブのビューを開く。
    OpenTab {
        extension: String,
        view: String,
        instance: String,
        title: String,
    },
    /// 1.5.0: タブの名前と未保存の印。
    SetTab {
        extension: String,
        view: String,
        instance: String,
        title: String,
        dirty: bool,
    },
    /// 1.5.0: クリップボードに入れる。
    CopyText {
        text: String,
    },
    /// 1.5.0: ステータスバーの項目。
    SetStatus {
        extension: String,
        items: Vec<StatusItem>,
    },
    /// 1.6.0: フォルダを選ぶ。答えは [`Answer::Picked`]。
    PickFolder {
        extension: String,
        title: String,
    },
    /// 1.6.0: 候補から選ぶ。答えは [`Answer::Picked`]。
    QuickPick {
        extension: String,
        placeholder: String,
        items: Vec<Choice>,
        /// 1.8.0: 文字を打ってもらう欄（input-box）の説明。
        #[serde(default)]
        input: Option<String>,
    },
    /// 1.6.0
    OpenFolder {
        path: String,
    },
    /// 1.6.0
    RunInTerminal {
        extension: String,
        title: String,
        command: String,
        args: Vec<String>,
        cwd: String,
    },
    /// 1.6.0
    TaskOutput {
        extension: String,
        id: String,
        title: String,
        text: String,
        start: bool,
    },
    /// 1.6.0
    TaskDone {
        extension: String,
        id: String,
        code: i32,
    },
    /// 1.6.0
    SetDiagnostics {
        extension: String,
        path: String,
        items: Vec<Diagnostic>,
    },
    /// 1.7.0
    SetAnnotations {
        extension: String,
        path: String,
        items: Vec<(u32, String)>,
        cursor_only: bool,
    },
    /// 1.6.0: 答えは [`Answer::ReplaceActiveText`]。
    InsertText {
        text: String,
    },
    /// 1.6.0
    SetRunConfigs {
        extension: String,
        items: Vec<Choice>,
        selected: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Answer {
    ActiveDocument(Option<ActiveDocument>),
    ReplaceActiveText(Result<(), String>),
    EditorView(Option<EditorViewInfo>),
    EditorText(Option<String>),
    EditorLines(Option<Vec<ColoredLine>>),
    /// 1.6.0: 選ばれたもの（やめたら None）。
    Picked(Option<String>),
}

pub fn encode<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).expect("extension messages always encode")
}

pub fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, String> {
    postcard::from_bytes(bytes).map_err(|e| e.to_string())
}
