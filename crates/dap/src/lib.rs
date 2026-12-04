//! DAP（Debug Adapter Protocol）のクライアント。どのデバッグアダプターをどう起動するかは拡張機能
//! （`contributes.debuggers`、`debug: [adapters]` 権限）が宣言し、通信は Core が行う。
//! アダプターを動かすのはホスト（言語サーバーと同じ `Content-Length` の区切り）で、
//! ここは要求と応答の対応付けとイベントの受け渡しだけを受け持つ（ブラウザ版でも動く）。

mod session;
mod types;

pub use session::{AdapterConfig, Event, Link, Session, Spawn};
pub use types::*;
