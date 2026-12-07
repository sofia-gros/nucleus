//! Extension の読み込みと、起動後の段階的な反映（docs/ARCHITECTURE.md §4, §5）。
//!
//! 画面側（ブラウザ版を含む）は、マニフェスト・画面部品の型・読み込んだものの一覧（[`ExtensionStore`]）と、
//! ホストへの窓口（[`WasmHost`]）を使う。WASM の実行・ファイルからの読み込み・ダウンロードは
//! `native` 機能（ホスト側）だけにある。

pub mod api;
pub mod icon_theme;
pub mod loader;
pub mod manifest;
pub mod registry;
#[cfg(feature = "native")]
pub mod runtime;
pub mod snippets;
mod store;
pub mod ui;
pub mod wire;

/// 制限モード（ワークスペースを信頼していない）。立っているあいだ、拡張機能はプロセスを動かせない
/// （Git の設定や言語のツールなど、フォルダの中身がプログラムを動かす道を断つ）。Workspace が切り替える。
static RESTRICTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_restricted(restricted: bool) {
    RESTRICTED.store(restricted, std::sync::atomic::Ordering::SeqCst);
}

pub fn is_restricted() -> bool {
    RESTRICTED.load(std::sync::atomic::Ordering::SeqCst)
}

pub use api::{ActiveDocument, EditorViewInfo, ExtensionSettings, FileState, NoticeLevel, UiRequest};
pub use loader::{FailedExtension, LoadedExtension};
#[cfg(feature = "native")]
pub use loader::{discover, user_extensions_dir};
pub use manifest::Manifest;
#[cfg(feature = "native")]
pub use runtime::HostContext;
pub use store::{
    ExtensionCommand, ExtensionStore, ExtensionView, RemoteExtension, Stage, WasmHost, add_installed, fetch_index,
    install, start, uninstall,
};
pub use ui::WorkspaceEvent;
