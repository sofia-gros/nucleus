//! タスクの出力から問題を読む（VS Code の problemMatcher と同じ考え）。
//! 決まりは 1 行か、続く何行か（rustc の `error: …` の次の行の `--> file:line:col` など）。

use std::path::{Path, PathBuf};

use extension_host::manifest::{ProblemMatcher, ProblemPattern};
use lsp_types::DiagnosticSeverity;
use regex::Regex;

/// 読み取った 1 つの問題（行と列は 1 から、0 は「書いていない」）。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Problem {
    pub file: PathBuf,
    pub line: u32,
    pub column: u32,
    pub end_line: u32,
    pub end_column: u32,
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub code: Option<String>,
    pub source: Option<String>,
}

impl Problem {
    pub fn to_lsp(&self) -> lsp_types::Diagnostic {
        let line = self.line.saturating_sub(1);
        let column = self.column.saturating_sub(1);
        let (end_line, end_column) = if self.end_line > 0 {
            (self.end_line - 1, self.end_column.saturating_sub(1).max(column + 1))
        } else if self.column > 0 {
            (line, column + 1)
        } else {
            // 列が無ければ、行の頭から終わりまで（エディタが行の幅にそろえる）。
            (line, u32::MAX / 2)
        };
        lsp_types::Diagnostic {
            range: lsp_types::Range::new(
                lsp_types::Position::new(line, column),
                lsp_types::Position::new(end_line, end_column),
            ),
            severity: Some(self.severity),
            code: self.code.clone().map(lsp_types::NumberOrString::String),
            source: self.source.clone(),
            message: self.message.clone(),
            ..Default::default()
        }
    }
}

#[derive(Default, Clone)]
struct Captured {
    file: Option<String>,
    line: u32,
    column: u32,
    end_line: u32,
    end_column: u32,
    severity: Option<String>,
    code: Option<String>,
    message: Option<String>,
}

/// 1 つの決まりで、流れてくる行を読むもの。
pub(crate) struct LineMatcher {
    patterns: Vec<(Regex, ProblemPattern)>,
    /// 続く行の決まりの、次に試す番号（0 なら最初から）。
    next: usize,
    captured: Captured,
    root: PathBuf,
    /// `["relative", "<フォルダ>"]` のフォルダ。
    base: Option<PathBuf>,
    absolute: bool,
    severity: DiagnosticSeverity,
    source: Option<String>,
}

fn severity(s: &str) -> Option<DiagnosticSeverity> {
    match s.to_ascii_lowercase().as_str() {
        "error" | "err" | "fatal" | "fatal error" | "e" => Some(DiagnosticSeverity::ERROR),
        "warning" | "warn" | "w" => Some(DiagnosticSeverity::WARNING),
        "info" | "information" | "note" | "i" => Some(DiagnosticSeverity::INFORMATION),
        "hint" | "help" => Some(DiagnosticSeverity::HINT),
        _ => None,
    }
}

impl LineMatcher {
    /// 正規表現が読めなければ None。`root` はプロジェクトのフォルダ（相対パスの元）。
    pub fn new(m: &ProblemMatcher, root: &Path) -> Option<LineMatcher> {
        let patterns: Vec<_> = m
            .pattern
            .list()
            .into_iter()
            .filter_map(|p| Some((Regex::new(&p.regexp).ok()?, p)))
            .collect();
        if patterns.is_empty() || patterns.len() != m.pattern.list().len() {
            return None;
        }
        let (absolute, base) = match &m.file_location {
            Some(serde_json::Value::String(s)) => (s == "absolute", None),
            Some(serde_json::Value::Array(a)) => {
                let kind = a.first().and_then(|v| v.as_str()).unwrap_or("relative");
                let base = a.get(1).and_then(|v| v.as_str()).map(PathBuf::from);
                (kind == "absolute", base)
            }
            _ => (false, None),
        };
        Some(LineMatcher {
            patterns,
            next: 0,
            captured: Captured::default(),
            root: root.to_path_buf(),
            base,
            absolute,
            severity: m
                .severity
                .as_deref()
                .and_then(severity)
                .unwrap_or(DiagnosticSeverity::ERROR),
            source: m.source.clone().or_else(|| m.owner.clone()).filter(|s| !s.is_empty()),
        })
    }

    /// 1 行（改行なし）を読む。問題がそろったら返す。
    pub fn feed(&mut self, line: &str) -> Option<Problem> {
        if self.next > 0 {
            if let Some(p) = self.try_pattern(self.next, line) {
                return p;
            }
            // 続かなかった: 最初からやり直す。
            self.next = 0;
            self.captured = Captured::default();
        }
        self.try_pattern(0, line).flatten()
    }

    /// `ix` 番目の決まりに合えば Some（そろえば Some(Some(問題))）。
    fn try_pattern(&mut self, ix: usize, line: &str) -> Option<Option<Problem>> {
        let (re, p) = &self.patterns[ix];
        let caps = re.captures(line)?;
        let get = |n: Option<usize>| -> Option<String> {
            n.and_then(|n| caps.get(n))
                .map(|m| m.as_str().to_string())
                .filter(|s| !s.is_empty())
        };
        let num = |n: Option<usize>| get(n).and_then(|s| s.trim().parse::<u32>().ok());
        let c = &mut self.captured;
        if let Some(f) = get(p.file) {
            c.file = Some(f);
        }
        if let Some(loc) = get(p.location) {
            let parts: Vec<u32> = loc.split([',', ':']).filter_map(|x| x.trim().parse().ok()).collect();
            c.line = parts.first().copied().unwrap_or(c.line);
            c.column = parts.get(1).copied().unwrap_or(c.column);
            c.end_line = parts.get(2).copied().unwrap_or(c.end_line);
            c.end_column = parts.get(3).copied().unwrap_or(c.end_column);
        }
        c.line = num(p.line).unwrap_or(c.line);
        c.column = num(p.column).unwrap_or(c.column);
        c.end_line = num(p.end_line).unwrap_or(c.end_line);
        c.end_column = num(p.end_column).unwrap_or(c.end_column);
        if let Some(s) = get(p.severity) {
            c.severity = Some(s);
        }
        if let Some(s) = get(p.code) {
            c.code = Some(s);
        }
        if let Some(s) = get(p.message) {
            c.message = Some(s);
        }
        if ix + 1 < self.patterns.len() {
            self.next = ix + 1;
            return Some(None);
        }
        let c = std::mem::take(&mut self.captured);
        self.next = 0;
        let (Some(file), Some(message)) = (c.file, c.message) else {
            return Some(None);
        };
        Some(Some(Problem {
            file: self.resolve(&file),
            line: c.line.max(1),
            column: c.column,
            end_line: c.end_line,
            end_column: c.end_column,
            severity: c.severity.as_deref().and_then(severity).unwrap_or(self.severity),
            message,
            code: c.code,
            source: self.source.clone(),
        }))
    }

    fn resolve(&self, file: &str) -> PathBuf {
        let p = PathBuf::from(file.trim());
        if self.absolute || p.is_absolute() {
            return p;
        }
        match &self.base {
            Some(b) if b.is_absolute() => b.join(p),
            Some(b) => self.root.join(b).join(p),
            None => self.root.join(p),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use extension_host::manifest::Patterns;

    fn pattern(regexp: &str) -> ProblemPattern {
        ProblemPattern {
            regexp: regexp.into(),
            ..Default::default()
        }
    }

    #[test]
    fn reads_single_and_multi_line_problems() {
        // gcc の形: file:line:col: severity: message
        let gcc = ProblemMatcher {
            source: Some("gcc".into()),
            pattern: Patterns::One(ProblemPattern {
                file: Some(1),
                line: Some(2),
                column: Some(3),
                severity: Some(4),
                message: Some(5),
                ..pattern(r"^(.*?):(\d+):(\d*):?\s+(?:fatal\s+)?(warning|error):\s+(.*)$")
            }),
            ..Default::default()
        };
        let root = Path::new("/p");
        let mut m = LineMatcher::new(&gcc, root).unwrap();
        let p = m.feed("src/a.c:3:7: warning: unused x").unwrap();
        assert_eq!(p.file, Path::new("/p/src/a.c"));
        assert_eq!((p.line, p.column, p.severity), (3, 7, DiagnosticSeverity::WARNING));
        assert_eq!(p.message, "unused x");
        assert_eq!(p.to_lsp().range.start, lsp_types::Position::new(2, 6));
        assert!(m.feed("all good").is_none());

        // rustc の形: 2 行で 1 つ。
        let rustc = ProblemMatcher {
            pattern: Patterns::Many(vec![
                ProblemPattern {
                    severity: Some(1),
                    code: Some(3),
                    message: Some(4),
                    ..pattern(r"^(warning|error)(\[(\w+)\])?: (.*)$")
                },
                ProblemPattern {
                    file: Some(1),
                    line: Some(2),
                    column: Some(3),
                    ..pattern(r"^\s+--> (.*):(\d+):(\d+)$")
                },
            ]),
            ..Default::default()
        };
        let mut m = LineMatcher::new(&rustc, root).unwrap();
        assert!(m.feed("error[E0425]: cannot find value `x`").is_none());
        let p = m.feed("  --> src/main.rs:4:5").unwrap();
        assert_eq!(p.file, Path::new("/p/src/main.rs"));
        assert_eq!((p.line, p.column), (4, 5));
        assert_eq!(p.code.as_deref(), Some("E0425"));
        assert_eq!(p.severity, DiagnosticSeverity::ERROR);
        // 続かなければ捨てて、その行から読み直す。
        assert!(m.feed("warning: unused").is_none());
        assert!(m.feed("something else").is_none());
        assert!(m.feed("  --> src/x.rs:1:1").is_none());
        // 読めない正規表現の決まりは使わない。
        let bad = ProblemMatcher {
            pattern: Patterns::One(pattern("(")),
            ..Default::default()
        };
        assert!(LineMatcher::new(&bad, root).is_none());
    }
}
