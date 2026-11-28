//! Nucleus の起動（docs/ARCHITECTURE.md §5）。
//!
//! 最初のフレームは拡張を待たずに描く: テーマはキャッシュ（なければ同梱テーマ）、
//! 文言は同梱の Core 文言で即座に有効にしてからウィンドウを開く。

// Windows のリリース版では、黒いコンソール画面を一緒に出さない（開発版はログを見るために出す）。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui_kit::App;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    gpui_kit::application()
        .with_assets(workspace::Assets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            // デスクトップ版は、ホストを同じプロセスの中で動かしてつなぐ。
            let host = host::Host::new();
            let client = host::local(&host);
            // 同じプロセスのホストなので、すぐに答えが返る。
            let info = match futures::executor::block_on(client.bootstrap()) {
                Ok(i) => i,
                Err(e) => {
                    log::error!("ホストにつなげなかった: {e}");
                    Default::default()
                }
            };
            remote::set_global(client, info, cx);
            if let Err(e) = cx.text_system().add_fonts(workspace::fonts()) {
                log::error!("同梱フォントを読み込めなかった: {e}");
            }
            theme::init(theme::Mode::Dark, cx);
            i18n::init(i18n::detect_language(), cx);
            workspace::init(cx);
            for e in workspace::init_settings(cx) {
                log::error!("設定を反映できなかった: {e}");
            }
            // Extension は起動後にバックグラウンドで読み込み、終わったものから反映する（最初のフレームは待たない）。
            workspace::start_extensions(cx);

            let paths = std::env::args_os().skip(1).map(std::path::PathBuf::from).collect();
            if let Err(e) = workspace::open_main_window(paths, cx) {
                log::error!("ウィンドウを開けなかった: {e}");
                cx.quit();
            }
            cx.activate(true);
        });
}
