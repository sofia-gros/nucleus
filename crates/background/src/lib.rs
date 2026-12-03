//! 外のプログラム（git、言語サーバー、拡張機能の `run-process` など）を起動する、ただ 1 つの入口。
//!
//! Nucleus は Windows ではコンソールを持たない GUI アプリなので、ふつうに起動すると
//! プログラムごとに黒いコンソール画面が開いては閉じる。ここで作る [`Command`] は画面を出さない。
//! `std::process::Command::new` を直接使うと clippy が止める（ルートの `clippy.toml`）。
//!
//! Windows では、npm などで入れたコマンド（`typescript-language-server.cmd`）も名前だけで起動できるように、
//! PATH を PATHEXT の拡張子（`.exe`・`.cmd` など）で探す（Rust の `Command` は `.exe` しか足さない）。

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::Command,
};

/// 画面を出さずに動かすプログラムのコマンド。
#[allow(clippy::disallowed_methods)]
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let program = program.as_ref();
        let found = find_in_path(
            program,
            std::env::var_os("PATH").as_deref(),
            std::env::var_os("PATHEXT").as_deref(),
            |p| p.is_file(),
        );
        let mut cmd = match found {
            Some(p) => Command::new(p),
            None => Command::new(program),
        };
        /// コンソール画面を作らない。
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(windows))]
    Command::new(program)
}

/// 名前だけのプログラム（拡張子もフォルダも無い）を PATH から PATHEXT の拡張子で探す（Windows の決まり）。
/// 名前に拡張子かフォルダがあるとき、見つからないときは None（そのまま起動する）。
#[cfg_attr(not(windows), allow(dead_code))]
fn find_in_path(
    program: &OsStr,
    path: Option<&OsStr>,
    pathext: Option<&OsStr>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let p = Path::new(program);
    if p.extension().is_some() || p.components().count() != 1 {
        return None;
    }
    let exts = pathext
        .and_then(OsStr::to_str)
        .unwrap_or(".COM;.EXE;.BAT;.CMD")
        .to_string();
    let path = path?.to_str()?;
    for dir in path.split(';').map(str::trim).filter(|d| !d.is_empty()) {
        let dir = dir.trim_matches('"');
        for ext in exts.split(';').map(str::trim).filter(|e| !e.is_empty()) {
            let mut name = OsString::from(program);
            name.push(ext.to_ascii_lowercase());
            let candidate = Path::new(dir).join(name);
            if exists(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_cmd_shims_on_path() {
        let files = ["C:/npm/tsserver.cmd", "C:/bin/git.exe", "C:/npm/git.cmd"];
        let exists = |p: &Path| files.iter().any(|f| Path::new(f) == p);
        let path = OsStr::new("C:/bin; \"C:/npm\"");
        let ext = OsStr::new(".COM;.EXE;.BAT;.CMD");
        let find = |name: &str| find_in_path(OsStr::new(name), Some(path), Some(ext), exists);
        assert_eq!(find("tsserver"), Some(PathBuf::from("C:/npm/tsserver.cmd")));
        // PATH の順が先、その中で PATHEXT の順。
        assert_eq!(find("git"), Some(PathBuf::from("C:/bin/git.exe")));
        assert_eq!(find("git.exe"), None);
        assert_eq!(find("C:/bin/git"), None);
        assert_eq!(find("nothing"), None);
        assert_eq!(
            find_in_path(OsStr::new("git"), Some(path), None, exists),
            Some(PathBuf::from("C:/bin/git.exe"))
        );
    }
}
