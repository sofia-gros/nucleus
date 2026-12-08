//! 画面とホストのあいだで送り合うもの。
//!
//! どちらの向きも [`Frame`] を postcard で符号化して送る。同じ PC の中（デスクトップ版）でも、
//! ネットワーク越し（ブラウザ版・リモート接続）でも、同じ形で送る（どちらでも同じように動くように）。
//!
//! パスは文字列で送る。区切りは常に `/`（Windows のホストでも。`C:/work/a.rs` のように送る）。
//!
//! **互換性**: 送る形を変えるときは、enum の最後に足すだけにする（途中に挿入・削除・並べ替えをしない）。
//! postcard は enum を番号で送るので、並びが変わると古い相手と話せなくなる。

use serde::{Deserialize, Serialize};

use project::{Entry, search::SearchOptions, search::SearchResult};

/// 取り決めの版。互換性のない変更をしたら上げる。
pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Frame {
    /// 画面 → ホスト。
    Request { id: u64, request: Request },
    /// 画面 → ホスト。途中で要らなくなった（検索の打ち切りなど）。
    Cancel { id: u64 },
    /// ホスト → 画面。
    Response {
        id: u64,
        result: Result<Response, RemoteError>,
    },
    /// ホスト → 画面。頼まれていない知らせ（ファイルの変更など）。
    Event(Event),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Request {
    /// ファイルを読む。`max_size` より大きければ [`ErrorKind::TooLarge`]。
    ReadFile {
        path: String,
        max_size: u64,
    },
    /// ファイルを書く。一時ファイルに書いてから置き換える（元の権限を保つ）。
    WriteFile {
        path: String,
        bytes: Vec<u8>,
    },
    /// フォルダの直下（`.gitignore` を反映し、`.git` は除く。フォルダが先）。
    ReadDir {
        path: String,
    },
    /// 空のファイルを作る。すでにあれば [`ErrorKind::AlreadyExists`]。
    CreateFile {
        path: String,
    },
    /// フォルダを作る（途中のフォルダも）。
    CreateDir {
        path: String,
    },
    /// 名前の変更・移動。移動先がすでにあれば [`ErrorKind::AlreadyExists`]。
    Rename {
        from: String,
        to: String,
    },
    /// ゴミ箱へ移す。
    Trash {
        path: String,
    },
    /// あるかどうか（ファイルでもフォルダでも）。
    Exists {
        path: String,
    },
    /// フォルダを（再帰せずに）見張る。変わったら [`Event::DirChanged`]。
    Watch {
        dir: String,
    },
    Unwatch {
        dir: String,
    },
    /// プロジェクト内のファイルの一覧（ルートからの相対パス、`/` 区切り）。
    ListFiles {
        root: String,
    },
    /// プロジェクト全体の検索。
    Search {
        root: String,
        options: SearchOptions,
        limit: usize,
    },
    /// プログラムを動かして、終わるのを待つ（git など）。端末の入力は求めない（`GIT_TERMINAL_PROMPT=0` など）。
    RunProcess(ProcessSpec),
    /// ターミナルを開く。返事は [`Response::Terminal`]。画面は [`Event::TerminalUpdate`] で届く。
    TerminalOpen(TerminalSpec),
    /// キー入力など（表示を最下部に戻してから送る）。
    TerminalInput {
        id: u64,
        bytes: Vec<u8>,
    },
    TerminalResize {
        id: u64,
        size: TermSize,
    },
    /// 表示を上下に動かす（行数。上が正）。
    TerminalScroll {
        id: u64,
        lines: i32,
    },
    TerminalClose {
        id: u64,
    },
    /// 言語サーバーを起動する。返事は [`Response::Server`]。サーバーからのメッセージは [`Event::LspMessage`]。
    LspStart {
        command: String,
        args: Vec<String>,
        cwd: String,
    },
    /// 言語サーバーへメッセージ（JSON）を送る。送った順に届く。
    LspSend {
        id: u64,
        body: Vec<u8>,
    },
    LspStop {
        id: u64,
    },
    /// 拡張機能への頼みごと（中身は extension_host::wire::Call）。返事は [`Response::Bytes`]（wire::Reply）。
    Extension(Vec<u8>),
    /// つないだときに 1 回: ホストの場所と、最初に要るファイルの中身。返事は [`Response::Bootstrap`]。
    Bootstrap,
    /// パスをホストで確かめる（正規の形にして、フォルダかどうか）。返事は [`Response::Resolved`]。
    Resolve {
        path: String,
    },
    /// 共同開発: 公開している人のところへ入る（[`Event::JoinChallenge`] に署名して返す）。
    /// 許されるまで返事は来ない。許されなければ [`ErrorKind::NotAllowed`]。
    Join {
        name: String,
        public: Vec<u8>,
        signature: Vec<u8>,
    },
    /// 同時編集: ファイルの文書を開く。ホストにまだなければ `text`（開いた人の中身）か、ファイルの中身で作る。
    /// 返事は [`Response::Doc`]（いまの全体）。ほかの人の変更は [`Event::DocUpdate`] で届く。
    DocOpen {
        path: String,
        text: Option<String>,
    },
    /// 自分の変更（coedit の update）。ホストは入れて、開いているほかの人へ送る。
    DocUpdate {
        path: String,
        update: Vec<u8>,
    },
    DocClose {
        path: String,
    },
    /// 自分のカーソルと選んでいるところ（バイト）。開いているほかの人へ [`Event::DocCursor`] で送る。
    DocCursor {
        path: String,
        ranges: Vec<(u32, u32)>,
    },
    /// 同時編集: 保存した（`hash` は保存した中身の印）。ほかの人も、同じ中身なら「保存済み」にする。
    DocSaved {
        path: String,
        hash: u64,
    },
    /// AI（ACP のエージェント）を起動する。返事は [`Response::Server`]。メッセージは 1 行に 1 つの JSON。
    /// 送るのは [`Request::LspSend`]、止めるのは [`Request::LspStop`]、届くのは [`Event::LspMessage`]
    /// （言語サーバーと同じ）。`env` はエージェントへ足す環境変数。
    AgentStart {
        command: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
        cwd: String,
    },
    /// タスク（ビルドなど）を動かす。返事は [`Response::Server`]（番号）。出力は [`Event::TaskOutput`] で
    /// 流れてきて（標準出力と標準エラーをまぜて行ごと）、終わると [`Event::TaskExited`]。`stdin` は使わない。
    TaskStart(ProcessSpec),
    /// タスクを止める（子のプロセスもまとめて）。
    TaskStop {
        id: u64,
    },
}

/// 共同開発で、入った人に許すこと。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Role {
    /// 見るだけ（開く・検索・拡張機能のビュー）。
    View,
    /// 編集（保存・作成・名前の変更・言語サーバー）。ターミナルやコマンドは使えない。
    Edit,
    /// すべて（ターミナル・Git などのプログラム・拡張機能のコマンド）。
    All,
}

/// つながっている人。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    /// つながりの番号（このホストの中で）。
    pub id: u64,
    pub name: String,
    /// 公開鍵から決まる UUID（identity クレート）。持ち主のつながりで ID がなければ空。
    pub uuid: String,
    pub role: Role,
    /// 公開している本人（ホストの持ち主）。
    pub owner: bool,
}

/// ホストのこと（[`Request::Bootstrap`] の返事）。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HostInfo {
    /// ユーザー設定ファイル（settings.json）の場所。
    pub user_settings: String,
    /// Nucleus のデータの置き場（session.json、recent.json）。
    pub data_dir: String,
    pub home: Option<String>,
    /// `linux` / `macos` / `windows`。
    pub os: String,
    /// ユーザー設定ファイルの中身（なければ None）。
    pub user_settings_text: Option<String>,
    /// 前回のセッション（session.json）の中身。
    pub session: Option<String>,
    /// 最近のプロジェクト（recent.json）の中身。
    pub recent: Option<String>,
    /// このつながり（共同開発で入った人なら、その人と許されたこと）。
    pub me: Option<Peer>,
    /// 同時編集: つないだときに、誰がどのファイルにいたか（あとは [`Event::Presence`]）。
    pub presence: Vec<Presence>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TerminalSpec {
    pub cwd: Option<String>,
    /// null なら OS の既定のシェル。
    pub shell: Option<String>,
    pub args: Vec<String>,
    pub scrollback: usize,
    pub size: TermSize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermSize {
    pub cols: u16,
    pub lines: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

/// 画面の変わったところ。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TermUpdate {
    pub id: u64,
    pub cols: u16,
    pub lines: u16,
    /// 変わった行（行番号と、その行の文字。行末の空白は省く）。
    pub rows: Vec<(u16, Vec<TermCell>)>,
    pub cursor: Option<TermCursor>,
    /// [`term_mode`] の組み合わせ。
    pub mode: u32,
}

/// 端末のモード（[`TermUpdate::mode`]）。
pub mod term_mode {
    pub const APP_CURSOR: u32 = 1;
    pub const BRACKETED_PASTE: u32 = 2;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TermCell {
    /// 文字（結合文字を含む）。
    pub text: String,
    pub fg: TermColor,
    pub bg: TermColor,
    /// [`cell_flags`] の組み合わせ。
    pub flags: u16,
}

/// 文字の飾り（[`TermCell::flags`]）。
pub mod cell_flags {
    pub const BOLD: u16 = 1;
    pub const ITALIC: u16 = 2;
    pub const UNDERLINE: u16 = 4;
    pub const UNDERCURL: u16 = 8;
    pub const STRIKEOUT: u16 = 16;
    pub const DIM: u16 = 32;
    pub const INVERSE: u16 = 64;
    pub const HIDDEN: u16 = 128;
    /// 全角（2 マス）。
    pub const WIDE: u16 = 256;
}

/// 端末の色。名前の色（前景・背景・0〜15 など）は画面側がテーマの色にする。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TermColor {
    /// 0〜15 は ANSI の色。256 前景、257 背景、258 カーソル、259〜266 薄い 0〜7、267 明るい前景、268 薄い前景。
    Named(u16),
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermCursor {
    pub col: u16,
    pub row: u16,
    pub shape: CursorShape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CursorShape {
    Block,
    Underline,
    Beam,
    HollowBlock,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProcessSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
    /// 標準入力に渡すもの（なければ空の入力）。
    pub stdin: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProcessOutput {
    /// 終了コード（シグナルで終わったときは None）。
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl ProcessOutput {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Response {
    Done,
    Bytes(Vec<u8>),
    Entries(Vec<Entry>),
    Bool(bool),
    Paths(Vec<String>),
    Search(SearchResult),
    Output(ProcessOutput),
    Terminal(u64),
    Server(u64),
    Bootstrap(HostInfo),
    Resolved {
        path: String,
        is_dir: bool,
    },
    /// 同時編集の文書の全体（coedit の state）。
    Doc(Vec<u8>),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Event {
    /// 見張っているフォルダの中身が変わった。
    DirChanged(String),
    TerminalUpdate(TermUpdate),
    TerminalTitle {
        id: u64,
        title: Option<String>,
    },
    TerminalExited {
        id: u64,
    },
    TerminalBell {
        id: u64,
    },
    /// 端末の中のプログラムがクリップボードに書いた（OSC 52）。
    TerminalClipboard {
        id: u64,
        text: String,
    },
    /// 言語サーバーからのメッセージ（JSON）。
    LspMessage {
        id: u64,
        body: Vec<u8>,
    },
    /// 言語サーバーが終わった。
    LspExited {
        id: u64,
    },
    /// タスクの出力（1 行以上、改行を含む）。
    TaskOutput {
        id: u64,
        text: String,
    },
    /// タスクが終わった（シグナルで終わったときは None）。
    TaskExited {
        id: u64,
        code: Option<i32>,
    },
    /// 拡張機能からの知らせ（中身は extension_host::wire::Notice）。
    Extension(Vec<u8>),
    /// つながっている人が変わった（全員分）。
    Peers(Vec<Peer>),
    /// 公開している人のところへ入るときの合図（[`Request::Join`] で署名して返す）。
    JoinChallenge(Vec<u8>),
    /// 同時編集: ほかの人の変更。
    DocUpdate {
        path: String,
        update: Vec<u8>,
    },
    /// 同時編集: ほかの人（[`Peer::id`]）のカーソル。空なら閉じた。
    DocCursor {
        path: String,
        peer: u64,
        /// その人の名前（カーソルに出す）。
        name: String,
        ranges: Vec<(u32, u32)>,
    },
    /// 同時編集: ほかの人が保存した。
    DocSaved {
        path: String,
        hash: u64,
    },
    /// 同時編集: 誰がどのファイルを触っているか（カーソルのあるファイル）。全員に届く。
    Presence(Vec<Presence>),
}

/// 同時編集で、ある人がいまいるファイル。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    /// [`Peer::id`]（持ち主は 0）。
    pub peer: u64,
    pub name: String,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorKind {
    NotFound,
    AlreadyExists,
    PermissionDenied,
    /// ファイルが大きすぎる（バイト数）。
    TooLarge(u64),
    Cancelled,
    /// ホストとのつながりが切れた。
    Disconnected,
    /// この接続には許されていない操作（共同開発の権限など）。
    NotAllowed,
    /// 返事の形が合わない（取り決めの版違いなど）。
    Protocol,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteError {
    pub kind: ErrorKind,
    pub message: String,
}

impl RemoteError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> RemoteError {
        RemoteError {
            kind,
            message: message.into(),
        }
    }

    pub fn other(message: impl Into<String>) -> RemoteError {
        RemoteError::new(ErrorKind::Other, message)
    }
}

impl std::fmt::Display for RemoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RemoteError {}

impl From<std::io::Error> for RemoteError {
    fn from(e: std::io::Error) -> RemoteError {
        use std::io::ErrorKind as K;
        let kind = match e.kind() {
            K::NotFound => ErrorKind::NotFound,
            K::AlreadyExists => ErrorKind::AlreadyExists,
            K::PermissionDenied => ErrorKind::PermissionDenied,
            _ => ErrorKind::Other,
        };
        RemoteError::new(kind, e.to_string())
    }
}

pub fn encode(frame: &Frame) -> Vec<u8> {
    postcard::to_allocvec(frame).expect("frames always encode")
}

pub fn decode(bytes: &[u8]) -> Result<Frame, RemoteError> {
    postcard::from_bytes(bytes).map_err(|e| RemoteError::new(ErrorKind::Protocol, e.to_string()))
}
