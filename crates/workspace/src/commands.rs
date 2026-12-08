//! コマンドパレットに出すコマンドの一覧。名前は i18n キー、実行はアクション。
//! Extension の `contributes.commands` も最後に加わる。

use gpui_kit::{Action, App, SharedString, assets::IconName};
use i18n::Translate as _;

use crate::extension_bridge::{RunExtensionCommand, command_title};

use crate::{
    CloseActiveEditor, CommandPalette, FindFile, NewTerminal, OpenExtensions, OpenFolder, OpenSettings,
    OpenWorkspaceSettings, ProjectSearch, Quit, SaveActiveEditor, SearchInActiveEditor, SelectIconTheme,
    SelectLanguage, SelectSyntaxTheme, SelectTheme, ToggleBottomDock, ToggleLeftDock, ToggleRightDock, ToggleTerminal,
    ToggleTheme,
};

pub struct CommandDef {
    pub title: SharedString,
    pub icon: IconName,
    pub action: Box<dyn Fn() -> Box<dyn Action>>,
}

pub fn all(cx: &App) -> Vec<CommandDef> {
    let c = |title_key: &'static str, icon: IconName, action: fn() -> Box<dyn Action>| CommandDef {
        title: cx.t(title_key),
        icon,
        action: Box::new(action),
    };
    let mut list = vec![
        c("core.command.find-file", IconName::FileCode, || Box::new(FindFile)),
        c("core.command.open-folder", IconName::FolderOpen, || {
            Box::new(OpenFolder)
        }),
        c("core.command.save", IconName::Save, || Box::new(SaveActiveEditor)),
        c("core.command.find-in-file", IconName::Search, || {
            Box::new(SearchInActiveEditor)
        }),
        c("core.command.project-search", IconName::Search, || {
            Box::new(ProjectSearch)
        }),
        c("core.command.open-extensions", IconName::Puzzle, || {
            Box::new(OpenExtensions)
        }),
        c("core.command.open-keybindings", IconName::Keyboard, || {
            Box::new(crate::OpenKeybindings)
        }),
        c("core.command.zoom-in", IconName::Search, || Box::new(crate::ZoomIn)),
        c("core.command.zoom-out", IconName::Search, || Box::new(crate::ZoomOut)),
        c("core.command.zoom-reset", IconName::Search, || {
            Box::new(crate::ZoomReset)
        }),
        c("core.command.format-document", IconName::FileCode, || {
            Box::new(crate::FormatDocument)
        }),
        c("core.command.code-actions", IconName::FileCode, || {
            Box::new(gpui_kit::component::input::ToggleCodeActions)
        }),
        c("core.command.go-to-symbol", IconName::ListTree, || {
            Box::new(crate::GoToSymbol)
        }),
        c("core.command.debug-start", IconName::Bug, || {
            Box::new(crate::debug::StartOrContinue)
        }),
        c("core.command.debug-stop", IconName::Bug, || {
            Box::new(crate::debug::StopDebugging)
        }),
        c("core.command.debug-restart", IconName::Bug, || {
            Box::new(crate::debug::RestartDebugging)
        }),
        c("core.command.debug-toggle-breakpoint", IconName::CircleDot, || {
            Box::new(crate::debug::ToggleBreakpoint)
        }),
        c("core.command.test-run-all", IconName::FlaskConical, || {
            Box::new(crate::testing::RunAllTests)
        }),
        c("core.command.test-run-file", IconName::FlaskConical, || {
            Box::new(crate::testing::RunTestsInFile)
        }),
        c("core.command.test-run-at-cursor", IconName::FlaskConical, || {
            Box::new(crate::testing::RunTestAtCursor)
        }),
        c("core.command.find-workspace-symbol", IconName::Search, || {
            Box::new(crate::FindWorkspaceSymbol)
        }),
        c("core.command.rename-symbol", IconName::Replace, || {
            Box::new(crate::RenameSymbol)
        }),
        c("core.command.find-references", IconName::Search, || {
            Box::new(crate::FindReferences)
        }),
        c("core.command.manage-workspace-trust", IconName::Info, || {
            Box::new(crate::ManageWorkspaceTrust)
        }),
        c("core.command.show-local-history", IconName::Inbox, || {
            Box::new(crate::ShowLocalHistory)
        }),
        c("core.command.run-task", IconName::SquareTerminal, || {
            Box::new(crate::RunTask)
        }),
        c("core.command.run-build-task", IconName::SquareTerminal, || {
            Box::new(crate::RunBuildTask)
        }),
        c("core.command.run-test-task", IconName::SquareTerminal, || {
            Box::new(crate::RunTestTask)
        }),
        c("core.command.rerun-last-task", IconName::SquareTerminal, || {
            Box::new(crate::RerunLastTask)
        }),
        c("core.command.terminate-task", IconName::SquareTerminal, || {
            Box::new(crate::TerminateTask)
        }),
        c("core.command.configure-tasks", IconName::Settings, || {
            Box::new(crate::ConfigureTasks)
        }),
        c("core.command.accept-current-change", IconName::GitBranch, || {
            Box::new(editor::AcceptCurrentChange)
        }),
        c("core.command.accept-incoming-change", IconName::GitBranch, || {
            Box::new(editor::AcceptIncomingChange)
        }),
        c("core.command.accept-both-changes", IconName::GitBranch, || {
            Box::new(editor::AcceptBothChanges)
        }),
        c("core.command.next-conflict", IconName::ArrowDown, || {
            Box::new(editor::NextConflict)
        }),
        c("core.command.previous-conflict", IconName::ArrowUp, || {
            Box::new(editor::PreviousConflict)
        }),
        c("core.command.toggle-zen-mode", IconName::Maximize, || {
            Box::new(crate::ToggleZenMode)
        }),
        c("core.command.run-code-lens", IconName::Play, || {
            Box::new(crate::RunCodeLens)
        }),
        c("core.command.show-incoming-calls", IconName::ArrowLeft, || {
            Box::new(crate::ShowIncomingCalls)
        }),
        c("core.command.show-outgoing-calls", IconName::ArrowRight, || {
            Box::new(crate::ShowOutgoingCalls)
        }),
        c("core.command.show-supertypes", IconName::ArrowUp, || {
            Box::new(crate::ShowSupertypes)
        }),
        c("core.command.show-subtypes", IconName::ArrowDown, || {
            Box::new(crate::ShowSubtypes)
        }),
        c("core.command.preview", IconName::FileCode, || {
            Box::new(crate::OpenPreview)
        }),
        c("core.command.next-tab", IconName::ArrowDown, || {
            Box::new(crate::NextTab)
        }),
        c("core.command.previous-tab", IconName::ArrowUp, || {
            Box::new(crate::PreviousTab)
        }),
        c("core.command.save-as", IconName::Save, || Box::new(crate::SaveAs)),
        c("core.command.save-all", IconName::Save, || Box::new(crate::SaveAll)),
        c("core.command.toggle-word-wrap", IconName::FileCode, || {
            Box::new(crate::ToggleWordWrap)
        }),
        c("core.command.next-problem", IconName::TriangleAlert, || {
            Box::new(crate::NextProblem)
        }),
        c("core.command.previous-problem", IconName::TriangleAlert, || {
            Box::new(crate::PreviousProblem)
        }),
        c("core.command.go-to-line", IconName::ArrowDown, || {
            Box::new(crate::GoToLine)
        }),
        c("core.command.toggle-comment", IconName::FileCode, || {
            Box::new(editor::ToggleComment)
        }),
        c("core.command.move-line-up", IconName::ArrowUp, || {
            Box::new(editor::MoveLineUp)
        }),
        c("core.command.move-line-down", IconName::ArrowDown, || {
            Box::new(editor::MoveLineDown)
        }),
        c("core.command.duplicate-line", IconName::FileCode, || {
            Box::new(editor::DuplicateLine)
        }),
        c("core.command.delete-line", IconName::X, || Box::new(editor::DeleteLine)),
        c("core.command.sort-lines-ascending", IconName::ArrowDown, || {
            Box::new(editor::SortLinesAscending)
        }),
        c("core.command.sort-lines-descending", IconName::ArrowUp, || {
            Box::new(editor::SortLinesDescending)
        }),
        c("core.command.delete-duplicate-lines", IconName::X, || {
            Box::new(editor::DeleteDuplicateLines)
        }),
        c("core.command.join-lines", IconName::FileCode, || {
            Box::new(editor::JoinLines)
        }),
        c("core.command.navigate-back", IconName::ArrowLeft, || {
            Box::new(crate::NavigateBack)
        }),
        c("core.command.navigate-forward", IconName::ArrowRight, || {
            Box::new(crate::NavigateForward)
        }),
        c("core.command.show-signature-help", IconName::Info, || {
            Box::new(editor::ShowSignatureHelp)
        }),
        c("core.command.toggle-bookmark", IconName::Bookmark, || {
            Box::new(editor::ToggleBookmark)
        }),
        c("core.command.next-bookmark", IconName::ArrowDown, || {
            Box::new(editor::NextBookmark)
        }),
        c("core.command.previous-bookmark", IconName::ArrowUp, || {
            Box::new(editor::PreviousBookmark)
        }),
        c("core.command.clear-bookmarks", IconName::X, || {
            Box::new(editor::ClearBookmarks)
        }),
        c("core.command.transform-uppercase", IconName::FileCode, || {
            Box::new(editor::TransformToUppercase)
        }),
        c("core.command.transform-lowercase", IconName::FileCode, || {
            Box::new(editor::TransformToLowercase)
        }),
        c("core.command.transform-titlecase", IconName::FileCode, || {
            Box::new(editor::TransformToTitleCase)
        }),
        c("core.command.open-collab", IconName::UserGroup, || {
            Box::new(crate::OpenCollab)
        }),
        c("core.command.close-all-tabs", IconName::X, || {
            Box::new(crate::CloseAllEditors)
        }),
        c("core.command.close-other-tabs", IconName::X, || {
            Box::new(crate::CloseOtherEditors)
        }),
        c("core.command.reopen-closed-tab", IconName::RefreshCw, || {
            Box::new(crate::ReopenClosedEditor)
        }),
        c("core.command.close-tab", IconName::X, || Box::new(CloseActiveEditor)),
        c("core.command.toggle-terminal", IconName::Terminal, || {
            Box::new(ToggleTerminal)
        }),
        c("core.command.new-terminal", IconName::Terminal, || {
            Box::new(NewTerminal)
        }),
        c("core.command.toggle-agent", IconName::Sparkles, || {
            Box::new(crate::ToggleAgentPanel)
        }),
        c("core.command.toggle-left-dock", IconName::PanelLeft, || {
            Box::new(ToggleLeftDock)
        }),
        c("core.command.toggle-bottom-dock", IconName::PanelBottom, || {
            Box::new(ToggleBottomDock)
        }),
        c("core.command.toggle-right-dock", IconName::PanelRight, || {
            Box::new(ToggleRightDock)
        }),
        c("core.command.open-settings", IconName::Settings2, || {
            Box::new(OpenSettings)
        }),
        c("core.command.open-settings-json", IconName::FileCode, || {
            Box::new(crate::OpenSettingsJson)
        }),
        c("core.command.open-workspace-settings", IconName::Settings2, || {
            Box::new(OpenWorkspaceSettings)
        }),
        c("core.command.toggle-theme", IconName::Palette, || Box::new(ToggleTheme)),
        c("core.command.select-theme", IconName::Palette, || Box::new(SelectTheme)),
        c("core.command.select-icon-theme", IconName::Folder, || {
            Box::new(SelectIconTheme)
        }),
        c("core.command.select-syntax-theme", IconName::Palette, || {
            Box::new(SelectSyntaxTheme)
        }),
        c("core.command.select-language", IconName::Languages, || {
            Box::new(SelectLanguage)
        }),
        c("core.command.command-palette", IconName::Command, || {
            Box::new(CommandPalette)
        }),
        c("core.command.quit", IconName::LogOut, || Box::new(Quit)),
    ];
    if let Some(store) = extension_host::ExtensionStore::get(cx) {
        for ec in store.commands() {
            let action = RunExtensionCommand {
                extension: ec.extension.clone(),
                command: ec.command.id.clone(),
            };
            list.push(CommandDef {
                title: command_title(&ec.extension, &ec.command.title, cx).into(),
                icon: IconName::Puzzle,
                action: Box::new(move || Box::new(action.clone())),
            });
        }
    }
    list
}
