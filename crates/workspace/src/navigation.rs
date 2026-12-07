//! カーソルの履歴（戻る・進む）。ファイルをまたいだ移動と、同じファイルでも遠く（[`NEAR_LINES`] 行より先）への
//! 移動を覚える（VS Code と同じ考え方）。

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use gpui_kit::{Context, Window, actions};

use crate::Workspace;

actions!(workspace, [NavigateBack, NavigateForward]);

/// これより近い移動は、履歴に足さずにいまの位置を書き換える。
const NEAR_LINES: u32 = 10;
/// 覚えておく数。
const LIMIT: usize = 50;
/// ファイルを開いた直後は、カーソルが置き直されるのを待つ（その間の動きは履歴に足さない）。
const SETTLE: Duration = Duration::from_millis(400);

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Location {
    pub path: PathBuf,
    pub position: lsp_types::Position,
}

#[derive(Default)]
pub(crate) struct NavHistory {
    back: Vec<Location>,
    forward: Vec<Location>,
    current: Option<Location>,
    /// 開いた直後のファイルと、待つ期限。その間、そのファイルの動きは位置を書き換えるだけ、
    /// ほかのファイルの動き（離れるエディタの最後の知らせ）は無視する。
    settling: Option<(PathBuf, Instant)>,
}

impl NavHistory {
    /// アクティブなエディタのカーソルが動いた。
    pub(crate) fn moved(&mut self, to: Location, now: Instant) {
        let Some(current) = &self.current else {
            self.current = Some(to);
            return;
        };
        if *current == to {
            return;
        }
        if let Some((path, until)) = &self.settling {
            if now < *until {
                if *path == to.path {
                    self.current = Some(to);
                }
                return;
            }
            self.settling = None;
        }
        let near = current.path == to.path && current.position.line.abs_diff(to.position.line) < NEAR_LINES;
        if near {
            self.current = Some(to);
            return;
        }
        self.settling = Some((to.path.clone(), now + SETTLE));
        let prev = self.current.replace(to);
        self.back.extend(prev);
        if self.back.len() > LIMIT {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    /// 戻る（`forward` なら進む）。行き先を返す。
    pub(crate) fn step(&mut self, forward: bool, now: Instant) -> Option<Location> {
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        let target = from.pop()?;
        to.extend(self.current.replace(target.clone()));
        self.settling = Some((target.path.clone(), now + SETTLE));
        Some(target)
    }
}

impl Workspace {
    /// アクティブなエディタのカーソルを履歴に伝える。
    pub(crate) fn record_navigation(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.active.as_ref().and_then(|a| a.upgrade()) else {
            return;
        };
        let e = editor.read(cx);
        let to = Location {
            path: e.path().to_path_buf(),
            position: e.cursor(cx),
        };
        self.nav.moved(to, Instant::now());
    }

    pub(crate) fn navigate(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(to) = self.nav.step(forward, Instant::now()) {
            self.open_file_at(to.path, Some(to.position), window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &str, line: u32) -> Location {
        Location {
            path: PathBuf::from(path),
            position: lsp_types::Position::new(line, 0),
        }
    }

    #[test]
    fn remembers_far_moves_and_other_files() {
        let mut h = NavHistory::default();
        let t = Instant::now();
        let later = t + Duration::from_secs(1);
        h.moved(at("a", 1), t);
        h.moved(at("a", 5), t); // 近いので足さない
        h.moved(at("a", 40), t); // 遠い
        h.moved(at("b", 0), later); // ほかのファイル
        h.moved(at("b", 30), later); // 開いた直後のカーソルの置き直し
        assert_eq!(h.step(false, later + SETTLE * 2), Some(at("a", 40)));
        assert_eq!(h.step(false, later + SETTLE * 2), Some(at("a", 5)));
        assert_eq!(h.step(false, later + SETTLE * 2), None);
        assert_eq!(h.step(true, later + SETTLE * 2), Some(at("a", 40)));
        assert_eq!(h.step(true, later + SETTLE * 2), Some(at("b", 30)));
        // 戻った直後に、離れたファイルの最後の知らせが来ても、進む先は消えない。
        h.step(false, later + SETTLE * 2);
        h.moved(at("b", 31), later + SETTLE * 2);
        assert_eq!(h.step(true, later + SETTLE * 2), Some(at("b", 30)));
        // 新しく動くと、進む先は消える。
        h.step(false, later + SETTLE * 2);
        h.moved(at("c", 0), later + SETTLE * 4);
        assert_eq!(h.step(true, later + SETTLE * 6), None);
    }
}
