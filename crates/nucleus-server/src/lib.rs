//! Nucleus のサーバー（ライブラリ）。`nucleus-server` の実行ファイルと、デスクトップ版の「外部に公開」が使う。

pub mod auth;
pub mod cert;
pub mod client;
pub mod log;
pub mod serve;

use std::{future::Future, path::PathBuf, pin::Pin, sync::Arc};

pub use serve::{Running, start};

/// 入ってくる人をどう確かめるか。
#[derive(Clone)]
pub enum Gate {
    /// パスワードでログインする（`nucleus-server`）。ログインした人は持ち主と同じにすべてできる。
    Password(String),
    /// パスワードはなく、持ち主が名前と UUID を見て許す（デスクトップ版の「外部に公開」）。
    /// 返事は許す権限（None なら断る）。
    Approval(Approve),
}

/// 入りたい人。
#[derive(Clone, Debug)]
pub struct JoinRequest {
    pub name: String,
    pub uuid: String,
}

pub type Approve = Arc<dyn Fn(JoinRequest) -> Pin<Box<dyn Future<Output = Option<remote::Role>> + Send>> + Send + Sync>;

pub struct Options {
    pub host: String,
    pub port: u16,
    pub gate: Gate,
    pub tls: Tls,
    pub web_dir: PathBuf,
}

pub enum Tls {
    /// 自分の証明書を作って（または前に作ったものを）使う。
    SelfSigned,
    Files {
        cert: PathBuf,
        key: PathBuf,
    },
    Off,
}
