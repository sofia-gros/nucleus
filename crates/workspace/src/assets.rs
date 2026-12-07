//! アプリの素材。gpui-kit 既定のアイコンに、Nucleus が使う Lucide アイコンを足す。

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString, assets::Assets as KitAssets, assets::icon_assets};

icon_assets!(pub NucleusIcons, [
    Atom, ListTree, GitBranch, Terminal, CircleX, Bell, Columns2, PanelLeft, PanelRight,
    FileCode, Folder, FolderOpen, Command, Keyboard, Settings2, Package, Search,
    TriangleAlert, ScrollText, GitPullRequest, Check, RefreshCw, Save, X, Palette, Languages, LogOut, Info, Puzzle, Replace, GitCompare, ArrowUp, ArrowDown, Share2, UserGroup, UserCheck, Copy, RadioTower,
    FileText, FileBraces, FileCog, FileImage, FileArchive, FileTerminal, FileSpreadsheet, FileMusic,
    FileVideoCamera, FileLock, FileBadge,
    // 画像ビューア（標準の拡張機能）が使うもの。
    Image, ZoomIn, ZoomOut, Maximize, Grid3x3, Grid2x2, LayoutGrid, Moon, Sun, Play, Pause, StepBack, StepForward,
    Crosshair, Pipette,
    // 出力パネル・タイトルバーの実行・拡張機能のフォーム（1.6.0）。
    ArrowDownToLine, Eraser, Hammer, Rocket, Blocks, Box, Sparkles, Code, WandSparkles, Layers, Plus, Trash,
    Square, MousePointer2, Type, ToggleLeft, SlidersHorizontal, LayoutTemplate, PanelTop, Bug, Circle, CircleDot,
    SquareCheck, FolderPlus, Hash, Braces, Undo2, Redo2, Eye, Smartphone, Monitor,
    // デバッグ。
    BugPlay, RotateCw, Redo, ArrowDownToDot, ArrowUpFromDot, CircleStop,
    // テスト。
    FlaskConical, LoaderCircle, CircleCheck, CircleSlash, CircleQuestionMark,
    // 拡張機能ストアのリスト表記。
    LayoutList, ExternalLink, Github,
    // AI パネル。
    Brain, Wrench, Pencil, ListTodo, SquareTerminal, LogIn, MessageSquarePlus, Globe,
    // 戻る・進む・ブックマーク。
    ArrowLeft, ArrowRight, Bookmark,
]);

/// gpui-kit 既定の素材 → Nucleus のアイコン の順に探す。
pub struct Assets;

/// gpui-kit 既定の素材。ブラウザ版では、ページと同じ場所（`/assets/icons/…`）から必要なときに取ってくる。
#[cfg(not(target_family = "wasm"))]
fn kit() -> KitAssets {
    KitAssets
}

#[cfg(target_family = "wasm")]
fn kit() -> &'static KitAssets {
    static KIT: std::sync::LazyLock<KitAssets> =
        std::sync::LazyLock::new(|| KitAssets::new(ASSET_ORIGIN.get().cloned().unwrap_or_default()));
    &KIT
}

/// ブラウザ版: 素材を取ってくるサーバー（ページの origin。`https://host:port`）。入口が最初に入れる。
#[cfg(target_family = "wasm")]
pub static ASSET_ORIGIN: std::sync::OnceLock<String> = std::sync::OnceLock::new();

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = NucleusIcons.load(path)? {
            return Ok(Some(bytes));
        }
        kit().load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut all = kit().list(path)?;
        all.extend(NucleusIcons.list(path)?);
        all.sort();
        all.dedup();
        Ok(all)
    }
}

/// 同梱フォント（デザインと同じ見た目にするため OS のフォントに頼らない）。
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-Regular.otf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-Medium.otf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-SemiBold.otf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/JetBrainsMono-Italic.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf").as_slice()),
    ]
}
