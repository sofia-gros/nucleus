## Nucleus core strings (English, required).
## Keys are written with "-" in Fluent; code uses "." (core.menu.file → core-menu-file).

core-app-name = Nucleus
core-window-title = { $file } — { $project }
core-window-title-empty = Nucleus

## Menus
core-menu-file = File
core-menu-edit = Edit
core-menu-view = View
core-menu-selection = Selection
core-menu-find = Find
core-menu-extensions = Extensions
core-menu-help = Help

## Docks and panels
core-panel-project = Project
core-panel-search = Search
core-panel-git = Git
core-panel-outline = Outline
core-panel-terminal = Terminal
core-panel-problems = Problems
core-panel-output = Output
core-dock-toggle-left = Toggle Left Dock
core-dock-toggle-bottom = Toggle Bottom Dock
core-dock-toggle-right = Toggle Right Dock

## Project panel
core-project-empty-title = No project open
core-project-empty-body = Open a folder to browse its files here.
core-project-open-folder = Open Folder

## Welcome
core-welcome-tab = Welcome
core-welcome-tagline = A hackable, blazing fast editor — built with Rust & gpui-kit
core-welcome-start = Start
core-welcome-recent = Recent Projects
core-welcome-open-folder = Open Folder…
core-welcome-new-file = New File
core-welcome-clone = Clone Repository…
core-welcome-command-palette = Command Palette
core-welcome-no-recent = No recent projects yet
core-welcome-show-on-startup = Show welcome page on startup
core-welcome-tip-find-file = Find file
core-welcome-tip-search = Search project
core-welcome-tip-terminal = Toggle terminal
core-welcome-tip-settings = Settings

## Status bar
core-status-cursor = { $line }:{ $column }
core-status-errors = { $count }
core-status-warnings = { $count }
core-status-extensions-loading =
    { $count ->
        [one] Loading { $count } extension…
       *[other] Loading { $count } extensions…
    }

## Placeholders for panels that are not implemented yet

## Project tree and files
core-project-loading = Loading…
core-project-read-error = Could not read this folder: { $error }
core-dialog-open-folder = Open Folder
core-notify-open-failed = Could not open { $file }: { $error }
core-notify-binary = { $file } looks like a binary file and was not opened.
core-notify-too-large = { $file } is too large to open.
core-notify-save-failed = Could not save { $file }: { $error }
core-status-language-text = Plain Text

## Commands
core-command-find-file = Go to File
core-command-open-folder = Open Folder…
core-command-save = Save
core-command-find-in-file = Find in File
core-command-close-tab = Close Tab
core-command-toggle-left-dock = Toggle Left Dock
core-command-toggle-bottom-dock = Toggle Bottom Dock
core-command-toggle-right-dock = Toggle Right Dock
core-command-toggle-theme = Theme: Toggle Light / Dark
core-command-command-palette = Show All Commands
core-command-quit = Quit

## Palette
core-palette-commands-placeholder = Type a command…
core-palette-files-placeholder = Search files by name…
core-palette-no-results = No matching results
core-palette-no-project = Open a folder to search its files.
core-palette-indexing = Indexing files…

## Unsaved changes
core-prompt-unsaved-one = Do you want to save the changes you made to { $file }?
core-prompt-unsaved-many = You have unsaved changes in { $count } files. Save them before closing?
core-prompt-unsaved-detail = Your changes will be lost if you don't save them.
core-prompt-save = Save
core-prompt-save-all = Save All
core-prompt-dont-save = Don't Save
core-prompt-cancel = Cancel

## Settings
core-command-open-settings = Preferences: Open Settings
core-command-open-settings-json = Preferences: Open Settings (JSON)
core-command-open-workspace-settings = Preferences: Open Folder Settings (JSON)
core-notify-settings-error = Settings were not applied: { $error }
core-notify-keymap-restart = Keymap changes take effect after restarting Nucleus.

## Find & replace (editor)
core-find-title = Find in Current Buffer
core-find-hint = Type to search. Enter: next, Shift+Enter: previous, Esc: close
core-find-results = { $current } of { $count } for “{ $query }”
core-find-no-results = No results for “{ $query }”
core-find-find-placeholder = Find in current buffer
core-find-replace-placeholder = Replace in current buffer
core-find-find = Find
core-find-replace = Replace
core-find-replace-all = Replace All
core-find-case-sensitive = Match case

## Terminal
core-terminal-exited = Process exited. Press Enter to restart.
core-terminal-spawn-failed = Could not start the terminal: { $error }
core-command-new-terminal = Terminal: New Terminal
core-command-toggle-terminal = Terminal: Toggle Terminal
core-command-toggle-agent = AI: Toggle AI Panel

## Extensions, themes and languages
core-status-extensions-starting = Loading extensions…
core-notify-extension-failed = An extension could not be loaded: { $error }
core-extension-view-failed = This view could not be shown.
core-notify-extension-not-running = The extension { $id } is not running.
core-notify-extension-command-failed = The command { $command } failed: { $error }
core-command-select-theme = Theme: Select Theme…
core-command-select-language = Display Language: Select…
core-palette-themes-placeholder = Select a theme…
core-command-select-icon-theme = Theme: Select File Icon Theme…
core-palette-icon-themes-placeholder = Select a file icon theme…
core-palette-builtin-icons = Nucleus (built-in)
core-command-select-syntax-theme = Theme: Select Syntax Theme…
core-palette-syntax-themes-placeholder = Select a syntax theme (the colors of code)…
core-palette-theme-syntax = Same as the color theme
core-palette-languages-placeholder = Select the display language…
core-palette-current = current

## Language servers
core-notify-lsp-failed = Could not start the language server { $server }: { $error }
core-notify-lsp-missing-install = { $server } was not found. Install it, then open the file again: { $install }
core-notify-lsp-missing = { $server } was not found. Install it, then open the file again.
core-lsp-server-name = { $language } language server
core-problems-none = No problems have been detected.
core-output-none = Output from tasks started by extensions appears here.
core-output-running = Running…
core-output-done = Finished
core-output-failed = Exited with code { $code }
core-output-follow = Follow output
core-output-clear = Clear output
core-run-start = Run

# Project search
core-command-project-search = Search in Project
core-search-placeholder = Search
core-search-replace-placeholder = Replace
core-search-include-placeholder = Files to include (e.g. src/**/*.rs)
core-search-searching = Searching…
core-search-no-folder = Open a folder to search in it.
core-search-no-results = No results.
core-search-summary = { $count ->
        [one] 1 result
       *[other] { $count } results
    } in { $files ->
        [one] 1 file
       *[other] { $files } files
    }
core-search-summary-truncated = More than { $count } results in { $files ->
        [one] 1 file
       *[other] { $files } files
    } (showing the first ones)
core-search-regex = Use Regular Expression
core-search-whole-word = Match Whole Word
core-search-replace-all = Replace All
core-search-confirm-replace = Replace { $count ->
        [one] 1 occurrence
       *[other] { $count } occurrences
    } in { $files ->
        [one] 1 file
       *[other] { $files } files
    } with “{ $replacement }”?
core-search-replaced = Replaced { $count ->
        [one] 1 occurrence
       *[other] { $count } occurrences
    } in { $files ->
        [one] 1 file
       *[other] { $files } files
    }.

# Diff
core-diff-no-changes = No changes.
core-diff-previous-hunk = Previous Change
core-diff-next-hunk = Next Change
core-diff-side-by-side = Side by side
core-diff-open-file = Open File
core-diff-hunks = { $count ->
        [one] 1 hunk
       *[other] { $count } hunks
    }
core-diff-stage-hunk = Stage Hunk
core-diff-revert-hunk = Revert Hunk

# Extensions
core-command-open-extensions = Extensions: Manage Extensions
core-extensions-title = Extensions
core-extensions-tab-installed = Installed
core-extensions-tab-browse = Browse
core-extensions-search = Search extensions
core-extensions-builtin = Built-in
core-extensions-installed = Installed
core-extensions-disabled = Disabled
core-extensions-restart-required = Restart to apply
core-extensions-enable = Enable
core-extensions-disable = Disable
core-extensions-install = Install
core-extensions-installing = Installing…
core-extensions-update = Update to { $version }
core-extensions-uninstall = Uninstall
core-extensions-loading = Loading the extension list…
core-extensions-load-failed = Could not load the extension list: { $error }
core-extensions-retry = Reload
core-extensions-empty = No extensions found.
core-extensions-confirm-install = Install { $name } { $version }?
core-extensions-permissions = This extension asks for:
core-extensions-no-permissions = • No permissions
core-extensions-strong-note = ⚠ marks strong permissions (editing files, running programs, network).
core-extensions-installed-notify = { $name } was installed.
core-extensions-install-failed = Could not install { $name }: { $error }
core-extensions-confirm-uninstall = Uninstall { $name }? It is removed when Nucleus restarts.
core-extensions-uninstalled-notify = { $name } was uninstalled. Restart Nucleus to finish.
core-extensions-settings = Settings
core-extensions-on = On
core-extensions-off = Off
core-extensions-open = Open Extensions
core-extensions-updates-available = { $count ->
        [one] An extension update is available
       *[other] { $count } extension updates are available
    }: { $list }
core-status-extension-updates = { $count ->
        [one] 1 update
       *[other] { $count } updates
    }
core-extensions-updated-notify = { $name } was updated to { $version }.
core-extensions-number-invalid = Enter a number ({ $range })
core-extensions-color-invalid = Enter a color like #rrggbb or #rrggbbaa
core-extensions-view-list = List view
core-extensions-view-grid = Grid view
core-extensions-group-all = All
core-extensions-group-language = Languages
core-extensions-group-language-server = Language servers
core-extensions-group-formatter = Formatters
core-extensions-group-snippets = Snippets
core-extensions-group-debugger = Debuggers
core-extensions-group-ai = AI agents
core-extensions-group-testing = Testing
core-extensions-group-theme = Themes
core-extensions-group-icons = Icons
core-extensions-group-locale = Language packs
core-extensions-details-open-repository = View on { $site }
core-extensions-details-id = Identifier
core-extensions-details-version = Version
core-extensions-details-publisher = Publisher
core-extensions-details-installed = Installed version
core-extensions-details-size = Size
core-extensions-details-categories = Categories

# Menus
core-menu-item-new-file = New File
core-menu-item-open-recent = Open Recent
core-menu-item-undo = Undo
core-menu-item-redo = Redo
core-menu-item-cut = Cut
core-menu-item-copy = Copy
core-menu-item-paste = Paste
core-menu-item-indent = Indent
core-menu-item-outdent = Outdent
core-menu-item-select-all = Select All
core-menu-item-select-to-line-start = Select to Start of Line
core-menu-item-select-to-line-end = Select to End of Line
core-menu-item-find = Find
core-menu-item-replace = Replace
core-menu-item-find-next = Find Next
core-menu-item-find-previous = Find Previous
core-menu-item-find-replace = Find / Replace in File
core-menu-item-find-next-previous = Find Next / Previous
core-menu-item-go-to-definition = Go to Definition
core-menu-item-toggle-docks = Toggle Left / Bottom / Right Dock
core-menu-item-documentation = Documentation
core-menu-item-keyboard-shortcuts = Keyboard Shortcuts
core-menu-item-report-issue = Report an Issue
core-menu-item-about = About Nucleus
core-clone-choose-folder = Choose Folder…
core-clone-hint = The repository is cloned into a new folder inside the folder you choose next.
core-clone-started = Cloning { $url }…
core-clone-failed = Could not clone: { $error }
core-recent-missing = { $path } no longer exists.

# Settings
core-settings-title = Settings
core-settings-general = General
core-settings-editor = Text Editor
core-settings-extensions = Extensions
core-settings-search = Search settings
core-settings-open-json = Open settings.json
core-settings-invalid = This value is not allowed.
core-settings-system-language = System
core-settings-more-in-json = Key bindings and per-language settings ("[rust]": {"{"} "editor.tab_size": 2 {"}"}) can be edited in settings.json.
core-settings-item-theme = Color Theme
core-settings-item-theme-description = The colors of the whole window. Extensions can add themes.
core-settings-item-syntax-theme = Syntax Theme
core-settings-item-syntax-theme-description = The colors of code, chosen separately from the color theme (for example GitHub Dark code colors with any window colors). Syntax themes come from extensions.
core-settings-item-language = Display Language
core-settings-item-language-description = The language of menus and messages. Language packs add more.
core-settings-item-restore-session = Restore Session
core-settings-item-restore-session-description = Reopen the last folder and files when Nucleus starts.
core-settings-item-editor-font-family = Font Family
core-settings-item-editor-font-family-description = The font used in editors.
core-settings-item-editor-font-size = Font Size
core-settings-item-editor-font-size-description = In pixels (8–40).
core-settings-item-editor-tab-size = Tab Size
core-settings-item-editor-tab-size-description = The number of spaces a tab is shown as (1–16).
core-settings-item-editor-hard-tabs = Insert Tabs
core-settings-item-editor-hard-tabs-description = Insert a tab character instead of spaces.
core-settings-item-editor-soft-wrap = Word Wrap
core-settings-item-editor-soft-wrap-description = Wrap long lines at the edge of the editor.
core-settings-item-editor-line-numbers = Line Numbers
core-settings-item-editor-line-numbers-description = Show line numbers in the gutter.
core-settings-item-editor-indent-guides = Indent Guides
core-settings-item-editor-indent-guides-description = Draw vertical lines at each indentation level.
core-settings-item-check-extension-updates = Check for Extension Updates
core-settings-item-check-extension-updates-description = When Nucleus starts, look for newer versions of the extensions you installed.
core-settings-item-recommend-extensions = Recommend Extensions
core-settings-item-recommend-extensions-description = When you open a file that no installed extension supports, offer to install one that does.
core-settings-item-extensions-registry = Extension Registry
core-settings-item-extensions-registry-description = The index.json to browse extensions from. Leave empty for the official registry.
core-settings-files = Files
core-settings-workbench = Workbench
core-settings-explorer = Explorer
core-settings-search-category = Search
core-settings-terminal = Terminal
core-settings-list-add = Add a pattern and press Enter
core-settings-list-add-number = Add a column and press Enter
core-settings-value-ctrl-cmd = Ctrl (Cmd on macOS)
core-settings-value-alt = Alt
core-settings-value-left = Left
core-settings-value-right = Right
core-settings-item-editor-relative-line-numbers = Relative Line Numbers
core-settings-item-editor-relative-line-numbers-description = Show line numbers as the distance from the cursor's line. The cursor's line keeps its own number.
core-settings-item-editor-rulers = Rulers
core-settings-item-editor-rulers-description = Draw vertical lines at these columns (for example 80 and 120).
core-settings-item-editor-multi-cursor-modifier = Multi-Cursor Modifier
core-settings-item-editor-multi-cursor-modifier-description = The key to hold while clicking to add a cursor. The other key goes to the definition. Ctrl+D adds the next match, Ctrl+Shift+L selects every match, and Ctrl+Alt+Up/Down adds a cursor above or below.
core-settings-item-workbench-side-bar-location = Side Bar Location
core-settings-item-workbench-side-bar-location-description = Where the file tree and search go. The outline and extension views (Git and others) go on the other side.
core-settings-value-none = None
core-settings-value-same = Same as the line
core-settings-value-all = All
core-settings-value-boundary = Boundary (leading, trailing and repeated spaces)
core-settings-value-selection = Selection
core-settings-value-trailing = Trailing
core-settings-value-blink = Blink
core-settings-value-solid = Solid
core-settings-value-off = Off
core-settings-value-after-delay = After a delay
core-settings-value-on-focus-change = When focus changes
core-settings-value-auto = Auto (by OS)
core-settings-value-lf = LF
core-settings-value-crlf = CRLF
core-settings-value-default = Folders first
core-settings-value-mixed = Mixed
core-settings-value-files-first = Files first
core-settings-value-type = By type
core-settings-item-window-zoom-level = Zoom Level
core-settings-item-window-zoom-level-description = The size of the whole window. 0 is the default; each step up or down is 20% larger or smaller.
core-settings-item-editor-line-height = Line Height
core-settings-item-editor-line-height-description = The height of each line, as a multiple of the font size (1–3).
core-settings-item-editor-detect-indentation = Detect Indentation
core-settings-item-editor-detect-indentation-description = When a file opens, set the tab size and whether to use tabs from its contents.
core-settings-item-editor-wrapping-indent = Wrapping Indent
core-settings-item-editor-wrapping-indent-description = Where wrapped lines start.
core-settings-item-editor-render-whitespace = Render Whitespace
core-settings-item-editor-render-whitespace-description = Show spaces (·) and tabs (→) as symbols. Like VS Code, the default is in the selection only.
core-settings-item-editor-folding = Folding
core-settings-item-editor-folding-description = Allow folding blocks of code.
core-settings-item-editor-auto-closing-brackets = Auto Closing Brackets
core-settings-item-editor-auto-closing-brackets-description = When you type an opening bracket or quote, add the closing one.
core-settings-item-editor-auto-indent = Auto Indent
core-settings-item-editor-auto-indent-description = Indent new lines to suit the language when you press Enter.
core-settings-item-editor-scroll-beyond-last-line = Scroll Beyond Last Line
core-settings-item-editor-scroll-beyond-last-line-description = Allow scrolling past the last line.
core-settings-item-editor-cursor-surrounding-lines = Cursor Surrounding Lines
core-settings-item-editor-cursor-surrounding-lines-description = The number of lines kept visible above and below the cursor (0 uses the default).
core-settings-item-editor-cursor-blinking = Cursor Blinking
core-settings-item-editor-cursor-blinking-description = Whether the cursor blinks.
core-settings-item-editor-highlight-line-only-when-focused = Highlight Line Only When Focused
core-settings-item-editor-highlight-line-only-when-focused-description = Highlight the cursor's line only while you are in that editor.
core-settings-item-editor-format-on-save = Format On Save
core-settings-item-editor-format-on-save-description = Format the file with its language server when saving.
core-settings-item-editor-hover = Hover
core-settings-item-editor-hover-description = Show information from the language server when the mouse rests on code.
core-settings-item-editor-semantic-highlighting = Semantic highlighting
core-settings-item-editor-semantic-highlighting-description = Color variables, parameters, types and more by meaning, when the language server supports it.
core-settings-item-editor-inlay-hints = Inlay hints
core-settings-item-editor-inlay-hints-description = Show types of variables and chained calls, dimmed at the end of the line, when the language server supports it.
core-settings-item-editor-code-lens = CodeLens
core-settings-item-editor-code-lens-description = Show counts such as implementations and references at the end of the line, when the language server supports it. Run them with “Run CodeLens on this line”.
core-settings-item-editor-breadcrumbs = Breadcrumbs
core-settings-item-editor-breadcrumbs-description = Show the file path and the symbols around the cursor above the editor. Click a symbol to go to it.
core-settings-item-editor-sticky-scroll = Sticky scroll
core-settings-item-editor-sticky-scroll-description = Keep the first lines of the functions and classes you are scrolling through pinned at the top of the editor.
core-settings-item-files-auto-save = Auto Save
core-settings-item-files-auto-save-description = Save files without pressing Ctrl+S.
core-settings-item-files-auto-save-delay = Auto Save Delay
core-settings-item-files-auto-save-delay-description = With "After a delay", how long to wait after the last change, in milliseconds.
core-settings-item-files-trim-trailing-whitespace = Trim Trailing Whitespace
core-settings-item-files-trim-trailing-whitespace-description = Remove spaces and tabs at the end of lines when saving.
core-settings-item-files-insert-final-newline = Insert Final Newline
core-settings-item-files-insert-final-newline-description = Add a newline at the end of the file when saving, if there is none.
core-settings-item-files-trim-final-newlines = Trim Final Newlines
core-settings-item-files-trim-final-newlines-description = Keep only one newline at the end of the file when saving.
core-settings-item-files-eol = End of Line
core-settings-item-files-eol-description = The line ending for new files. Existing files keep their own.
core-settings-item-files-exclude = Exclude
core-settings-item-files-exclude-description = Glob patterns for files and folders to hide from the file tree, Ctrl+P and search (for example **/node_modules).
core-settings-item-workbench-status-bar = Status Bar
core-settings-item-workbench-status-bar-description = Show the status bar at the bottom of the window.
core-settings-item-workbench-tree-indent = Tree Indent
core-settings-item-workbench-tree-indent-description = The indentation of each level in the file tree, in pixels (4–40).
core-settings-item-workbench-tree-indent-guides = Tree Indent Guides
core-settings-item-workbench-tree-indent-guides-description = Draw vertical lines for each level in the file tree.
core-settings-item-workbench-startup-welcome = Welcome Page on Startup
core-settings-item-workbench-startup-welcome-description = Show the welcome page when Nucleus starts.
core-settings-item-workbench-icon-theme = File Icon Theme
core-settings-item-workbench-icon-theme-description = Icons in the file tree. Icon themes come from extensions.
core-settings-item-explorer-confirm-delete = Confirm Delete
core-settings-item-explorer-confirm-delete-description = Ask before moving a file or folder to the trash.
core-settings-item-explorer-sort-order = Sort Order
core-settings-item-explorer-sort-order-description = How files and folders are ordered in the file tree.
core-settings-item-explorer-auto-reveal = Auto Reveal
core-settings-item-explorer-auto-reveal-description = Select the active editor's file in the file tree, opening its folders.
core-settings-item-search-exclude = Exclude
core-settings-item-search-exclude-description = Glob patterns for files and folders not to search, in addition to Files: Exclude.
core-settings-item-search-use-ignore-files = Use Ignore Files
core-settings-item-search-use-ignore-files-description = Do not search files listed in .gitignore and similar files.
core-settings-item-search-smart-case = Smart Case
core-settings-item-search-smart-case-description = Match case only when the search contains capital letters.
core-settings-item-search-max-results = Max Results
core-settings-item-search-max-results-description = Stop searching after this many matches.
core-settings-item-terminal-shell = Shell
core-settings-item-terminal-shell-description = The program to run in new terminals (for example pwsh, cmd or bash). Leave empty for the system default.
core-settings-item-terminal-shell-args = Shell Arguments
core-settings-item-terminal-shell-args-description = Arguments passed to the shell.
core-settings-item-terminal-font-family = Font Family
core-settings-item-terminal-font-family-description = The terminal's font. Leave empty to use the editor's.
core-settings-item-terminal-font-size = Font Size
core-settings-item-terminal-font-size-description = In pixels (6–72). Leave empty to use the editor's.
core-settings-item-terminal-line-height = Line Height
core-settings-item-terminal-line-height-description = The height of each line, as a multiple of the font size (1–3).
core-settings-item-terminal-scrollback = Scrollback
core-settings-item-terminal-scrollback-description = The number of lines you can scroll back to. Applies to new terminals.

# Project tree
core-tree-new-file = New File…
core-tree-new-folder = New Folder…
core-tree-rename = Rename…
core-tree-delete = Move to Trash
core-tree-copy-path = Copy Path
core-tree-copy-relative-path = Copy Relative Path
core-tree-open-in-terminal = Open in Terminal
core-tree-ok = OK
core-tree-exists = { $name } already exists.
core-tree-invalid-name = Enter a name without / or \\.
core-tree-confirm-delete = Move { $name } to the trash?
core-tree-delete-detail = You can restore it from the trash.
core-tree-exists-folder = A folder named { $name } already exists in { $dir }.
core-tree-exists-file = A file named { $name } already exists in { $dir }.
core-update-available = Nucleus { $version } is available (you have { $current }).
core-update-button = Update
core-update-title-button = Update to { $version }
core-update-tooltip = Update to Nucleus { $version } (now { $current }). Click to download and install it.
core-update-installing = Updating…
core-update-ready = Nucleus { $version } is installed. Restart to use it.
core-update-restart = Restart to Update
core-update-failed = Could not update Nucleus: { $error }
core-settings-item-update-check = Check for Updates
core-settings-item-update-check-description = When Nucleus starts, look for a newer version and show an Update button.
core-settings-item-update-prerelease = Include Pre-releases
core-settings-item-update-prerelease-description = Also offer pre-release versions (alpha, beta).

core-command-open-collab = Collaborate
core-collab-title = Collaborate
core-collab-me = You
core-collab-name = Name
core-collab-copy = Copy
core-collab-me-hint = Others see your name. Your UUID comes from your key and never changes; others use it to check it is really you.
core-collab-publish = Share
core-collab-publish-hint = Run a server inside this app so others can join from a browser. When someone wants to join, you see their name and UUID and decide.
core-collab-address = Listen on
core-collab-start = Start sharing
core-collab-stop = Stop sharing
core-collab-publishing = Sharing
core-collab-url = Address
core-collab-fingerprint = Certificate fingerprint
core-collab-url-hint = When listening on 0.0.0.0, give others this machine's IP address instead of 127.0.0.1. The certificate is self-signed, so browsers will warn; check that the fingerprint matches.
core-collab-people = Connected people
core-collab-nobody = Nobody yet.
core-collab-owner = Owner
core-collab-kick = Disconnect
core-collab-role-view = View only
core-collab-role-edit = Edit
core-collab-role-all = All
core-collab-ask-title = Someone wants to join
core-collab-ask-body = { $name } wants to join this workspace.
core-collab-ask-hint = View only: read. Edit: change files. All: also run terminals and commands. Only allow a UUID you know, or confirm it with them first.
core-collab-remember = Allow this person with the same role next time
core-collab-deny = Deny
core-collab-joined = { $name } joined
core-collab-published = Sharing at { $url }
core-collab-publish-failed = Could not share: { $error }
core-collab-guest-settings = Settings can't be changed while you are in someone else's workspace.
core-terminal-guest-not-allowed = The terminal is not available with your collaboration role (View only or Edit). The owner can allow "All" to give you access.
core-collab-join = Join someone else
core-collab-join-hint = Enter the address they are sharing and the certificate fingerprint shown on their screen. It opens in a new window once they allow you in.
core-collab-join-button = Join
core-collab-joining = Asking to join. A new window opens once they allow you in.
core-collab-join-failed = Could not join: { $error }
core-collab-personal = Publish web server
core-collab-personal-hint = Run a web server inside this app so you can use it from a browser on another PC, phone or tablet, just like here (files, terminal, Git and everything). A password is required.
core-collab-personal-port = Port
core-collab-personal-password = Password
core-collab-personal-password-auto = Leave empty to generate one
core-collab-personal-start = Start
core-collab-personal-stop = Stop
core-collab-personal-open = Open in a browser
core-collab-personal-running-hint = Open the address above in a browser on the same LAN and enter the password. The certificate warning appears at first; continue if the fingerprint matches.
core-notify-changed-on-disk = { $file } was changed elsewhere. It has unsaved changes, so it was not reloaded (saving will overwrite it).
core-goto-title = Go to line
core-goto-placeholder = Line number (1 to { $lines }), or line:column
core-command-go-to-line = Go to line
core-command-toggle-comment = Toggle line comment
core-command-move-line-up = Move line up
core-command-move-line-down = Move line down
core-command-duplicate-line = Duplicate line
core-command-delete-line = Delete line
core-command-sort-lines-ascending = Sort lines ascending
core-command-sort-lines-descending = Sort lines descending
core-command-delete-duplicate-lines = Delete duplicate lines
core-command-join-lines = Join lines
core-command-navigate-back = Go back
core-command-navigate-forward = Go forward
core-command-show-signature-help = Trigger parameter hints
core-command-show-incoming-calls = Show incoming calls
core-command-show-outgoing-calls = Show outgoing calls
core-command-show-supertypes = Show supertypes
core-command-show-subtypes = Show subtypes
core-command-run-code-lens = Run CodeLens on this line
core-command-toggle-zen-mode = Toggle Zen mode
core-command-toggle-bookmark = Toggle bookmark
core-command-next-bookmark = Next bookmark
core-command-previous-bookmark = Previous bookmark
core-command-clear-bookmarks = Clear all bookmarks
core-command-jump-to-bracket = Go to bracket
core-command-select-to-bracket = Select to bracket
core-command-expand-selection = Expand selection
core-command-shrink-selection = Shrink selection
core-command-transform-uppercase = Transform to uppercase
core-command-transform-lowercase = Transform to lowercase
core-command-transform-titlecase = Transform to title case
core-command-zoom-in = Zoom in
core-command-zoom-out = Zoom out
core-command-zoom-reset = Reset zoom
core-command-open-keybindings = Open keyboard shortcuts (keybindings.json)
core-keymap-errors = Some key bindings could not be read: { $errors }
core-command-close-all-tabs = Close all tabs
core-command-close-other-tabs = Close other tabs
core-command-reopen-closed-tab = Reopen closed tab
core-collab-personal-visitors = Connected browsers: { $count }
core-command-rename-symbol = Rename symbol
core-command-find-references = Find references
core-lsp-not-available = The language server does not offer this for this file.
core-lsp-failed = The language server could not do it: { $error }
core-lsp-rename-title = New name
core-lsp-renamed = Renamed in { $files } files
core-lsp-references-title = References ({ $count })
core-lsp-no-references = No references found.
core-lsp-incoming-calls-title = Calls to { $name } ({ $count })
core-lsp-outgoing-calls-title = Calls from { $name } ({ $count })
core-lsp-supertypes-title = Supertypes of { $name } ({ $count })
core-lsp-subtypes-title = Subtypes of { $name } ({ $count })
core-lsp-no-hierarchy = Nothing found.
core-lsp-no-code-lens = There is no CodeLens on this line.
core-command-toggle-word-wrap = Toggle word wrap
core-command-next-problem = Go to next problem
core-command-previous-problem = Go to previous problem
core-command-save-all = Save all
core-command-save-as = Save as
core-notify-restored-backup = Restored unsaved changes to { $file } from last time (not saved yet). Undo them or close without saving if you do not need them.
core-command-preview = Open preview
core-preview-title = Preview: { $file }
core-preview-unavailable = No extension can preview this file (for Markdown, install the Markdown extension).
core-command-next-tab = Next tab
core-command-previous-tab = Previous tab
core-tree-reveal-in-os = Reveal in file manager
core-extensions-details-by = By { $publisher } ({ $id })
core-extensions-details-newer = A newer version { $version } is available.
core-extensions-details-repository = Repository
core-extensions-details-history = Version history
core-extensions-details-no-history = No version history has been written yet.
core-extensions-details-load-index = Open Browse to load the list and see the version history.
core-command-go-to-symbol = Go to symbol (outline)
core-command-find-workspace-symbol = Find symbol in workspace
core-outline-no-editor = Open a file to see its functions, types and more.
core-outline-unavailable = No symbols for this file (no language server, or it is not connected yet).
core-outline-loading = Loading…
core-outline-empty = No symbols.
core-outline-symbol-placeholder = Symbol name
core-outline-workspace-symbol-title = Find symbol in workspace
core-outline-no-symbols = Nothing found.
core-outline-results-title = Symbols found ({ $count })
core-command-format-document = Format document
core-command-code-actions = Code actions (quick fixes)

core-tab-menu-close = Close
core-tab-menu-close-others = Close Others
core-tab-menu-close-right = Close to the Right
core-tab-menu-close-saved = Close Saved
core-tab-menu-close-all = Close All
core-tab-menu-reveal-in-tree = Reveal in File Tree

core-recommend-message = Install the { $name } extension for { $language } files?
core-recommend-install = Install
core-recommend-never = Don't show again

core-panel-debug = Debug
core-panel-agent = AI
core-command-debug-start = Debug: Start / Continue
core-command-debug-stop = Debug: Stop
core-command-debug-restart = Debug: Restart
core-command-debug-toggle-breakpoint = Debug: Toggle Breakpoint
core-debug-start = Start debugging (F5)
core-debug-continue = Continue (F5)
core-debug-pause = Pause (F6)
core-debug-step-over = Step over (F10)
core-debug-step-in = Step into (F11)
core-debug-step-out = Step out (Shift+F11)
core-debug-restart = Restart (Ctrl+Shift+F5)
core-debug-stop = Stop (Shift+F5)
core-debug-status-idle = Not running
core-debug-status-starting = Starting…
core-debug-status-running = Running
core-debug-status-stopped = Paused ({ $reason })
core-debug-call-stack = Call stack
core-debug-variables = Variables
core-debug-breakpoints = Breakpoints
core-debug-no-frames = The call stack shows up here when the program pauses.
core-debug-no-variables = Variables show up here when the program pauses.
core-debug-no-breakpoints = Click left of a line number, or press F9, to add a breakpoint.
core-debug-remove-breakpoint = Remove breakpoint
core-debug-evaluate-placeholder = Evaluate an expression (Enter)
core-debug-no-debugger = No debugger extension is installed. Install a language extension with a debugger (such as Python) to debug.
core-debug-no-config = No debug configuration. Create .nucleus/launch.json (or .vscode/launch.json), or open a file in a language that has a debugger.
core-debug-choose-config = Choose a debug configuration
core-debug-launch-json-error = Cannot read { $file }: { $error }
core-debug-failed = Could not start debugging: { $error }
core-debug-console-title = Debug: { $name }
core-debug-exited = The program exited (exit code { $code })

# Testing
core-panel-test = Testing
core-command-test-run-all = Test: Run All Tests
core-command-test-run-file = Test: Run Tests in Current File
core-command-test-run-at-cursor = Test: Run Test at Cursor
core-test-run-all = Run all
core-test-run = Run
core-test-refresh = Refresh tests
core-test-discovering = Looking for tests…
core-test-running = Running…
core-test-summary = { $passed } passed, { $failed } failed
core-test-no-runner = No testing extension is installed. Install a language extension with tests (such as Python) to find and run tests.
core-test-no-tests = No tests found.
core-test-no-tests-in-file = This file has no tests.
core-test-output-title = Tests

# 「…」メニュー（タブの並びの右）
core-panel-menu-save-all = Save All
core-panel-menu-reopen-closed = Reopen Closed Tab
core-panel-menu-word-wrap = Toggle Word Wrap
core-panel-menu-new-terminal = New Terminal
core-panel-menu-close-terminal = Close Terminal
core-panel-menu-close-panel = Close Panel
core-panel-menu-close-sidebar = Close Side Bar
core-panel-menu-collapse-all = Collapse All
core-panel-menu-refresh = Refresh
core-panel-menu-search-again = Search Again
core-panel-menu-maximize-editor = Maximize Editor
core-panel-menu-maximize-panel = Maximize Panel
core-panel-menu-restore = Restore Size

# AI パネル（ACP のエージェント）
core-agent-placeholder = Ask the AI (Enter to send)
core-agent-hint = Shift+Enter for a new line
core-agent-send = Send
core-agent-stop = Stop
core-agent-new-thread = New conversation
core-agent-mode = Mode
core-agent-none = No AI
core-agent-no-agents = No AI extension is installed. Install Claude Code, Gemini CLI, Codex or another one from the "AI agents" group in Extensions.
core-agent-find-extensions = Find AI extensions
core-agent-empty = Ask { $name } anything about this project.
core-agent-no-folder = Open a folder first (the AI works in the project folder).
core-agent-needs-login = You need to log in. Use a button below, then send your message again.
core-agent-missing = The { $name } program was not found. Install it, then send your message again.
core-agent-cancelled = Stopped.
core-agent-refused = The AI declined to continue.
core-agent-limit = The AI stopped because it reached its usage limit.
core-agent-exited = The AI program exited. Send again to reconnect.
core-agent-thinking = Thinking
core-agent-plan = Plan
core-agent-tool = Tool
core-agent-permission = Allow this?
core-agent-login-command = Or log in from a terminal with the command below, then press Reconnect.
core-agent-retry = Reconnect
core-agent-connecting = Connecting…
core-agent-working = The AI is working…

# ローカルの履歴
core-settings-item-files-local-history = Local History
core-settings-item-files-local-history-description = Keep a copy of the file each time you save it. Use "Show Local History" in the command palette to compare with or restore an earlier version.
core-settings-item-files-local-history-max-entries = Local History Entries
core-settings-item-files-local-history-max-entries-description = How many versions to keep per file. The oldest go first.
core-command-show-local-history = Show Local History
core-local-history-title = Local History of { $file }
core-local-history-empty = No local history for this file yet (it is recorded when you save).
core-local-history-label = Local History ({ $when })
core-local-history-just-now = just now
core-local-history-seconds = { $count } s ago
core-local-history-minutes = { $count } min ago
core-local-history-hours = { $count } h ago
core-local-history-days = { $count } days ago
core-diff-restore-version = Restore This Version

# ワークスペースの信頼
core-settings-item-workbench-workspace-trust = Workspace Trust
core-settings-item-workbench-workspace-trust-description = Ask whether you trust the authors when opening an unknown folder. Until you do, it opens in Restricted Mode (no language servers, extension commands, debugging, AI or folder settings).
core-command-manage-workspace-trust = Manage Workspace Trust
core-trust-title = Do you trust the authors of the files in this folder?
core-trust-body = If you trust it, language servers, extension commands (such as Git), debugging, AI and the folder's settings (.nucleus/settings.json) run in this folder. They can run programs depending on what the folder contains. If you got this folder from someone you don't know, browse it in Restricted Mode.
core-trust-trust = Trust
core-trust-trust-parent = Trust the Parent Folder { $folder }
core-trust-restricted = Browse in Restricted Mode
core-trust-status = Restricted Mode
core-trust-blocked = Not available in Restricted Mode. Click "Restricted Mode" in the status bar to trust this folder.

# 整形
core-settings-item-editor-default-formatter = Default Formatter
core-settings-item-editor-default-formatter-description = "lsp" for the language server, or the name of a formatter from an extension (such as prettier). Empty: the language server, or else an extension's formatter. Use "[javascript]" and so on to choose per language.
core-format-not-available = Nothing can format this file. Install a language server or a formatter extension.

# マージの衝突
core-conflict-count = { $count ->
    [one] 1 conflict
   *[other] { $count } conflicts
}
core-conflict-current = (Current Change)
core-conflict-incoming = (Incoming Change)
core-conflict-accept-current = Accept Current
core-conflict-accept-incoming = Accept Incoming
core-conflict-accept-both = Accept Both
core-command-accept-current-change = Merge Conflict: Accept Current
core-command-accept-incoming-change = Merge Conflict: Accept Incoming
core-command-accept-both-changes = Merge Conflict: Accept Both
core-command-next-conflict = Next Merge Conflict
core-command-previous-conflict = Previous Merge Conflict

# Tasks
core-command-run-task = Run Task
core-command-run-build-task = Run Build Task
core-command-rerun-last-task = Rerun Last Task
core-command-run-test-task = Run Test Task
core-command-terminate-task = Terminate Task
core-command-configure-tasks = Configure Tasks
core-task-none = There are no tasks. Use "Configure Tasks" to create tasks.json.
core-task-choose = Select the task to run
core-task-choose-terminate = Select the task to terminate
core-task-not-running = No task is running.
core-task-missing-dependency = The task "{ $name }" to run first was not found.
