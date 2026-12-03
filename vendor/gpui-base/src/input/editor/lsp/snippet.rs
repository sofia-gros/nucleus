//! Nucleus: LSP / VS Code のスニペット（`$1`・`${1:名前}`・`${1|a,b|}`・`$0`・`$TM_FILENAME`）を
//! ふつうの文字にして、最初に打つところ（いちばん小さい番号のタブストップ。無ければ `$0`）を返す。
//!
//! 2 行目からは今の行のインデントを付け、`\t` はエディタのインデント（タブかスペース）にする。
//! タブストップの間を Tab で移る機能はまだ無いので、最初のところだけを選ぶ。

use std::ops::Range;

/// 展開した文字と、最初に選ぶ範囲（展開した文字の中のバイトの位置）。
pub(crate) struct Expanded {
    pub text: String,
    pub select: Option<Range<usize>>,
}

/// `indent`: 今の行の頭の空白。`unit`: インデント 1 つ分（`\t` か、スペースの並び）。
pub(crate) fn expand(body: &str, indent: &str, unit: &str) -> Expanded {
    let mut p = Parser {
        chars: body.chars().collect(),
        pos: 0,
        out: String::new(),
        stops: Vec::new(),
        indent,
        unit,
    };
    p.run(None);
    // いちばん小さい 1 以上の番号、無ければ 0（最初に出てきたもの）。
    let first = p
        .stops
        .iter()
        .filter(|(n, _)| *n > 0)
        .min_by_key(|(n, _)| *n)
        .or_else(|| p.stops.iter().find(|(n, _)| *n == 0))
        .map(|(_, r)| r.clone());
    Expanded {
        text: p.out,
        select: first,
    }
}

struct Parser<'a> {
    chars: Vec<char>,
    pos: usize,
    out: String,
    stops: Vec<(u32, Range<usize>)>,
    indent: &'a str,
    unit: &'a str,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn push(&mut self, c: char) {
        match c {
            '\n' => {
                self.out.push('\n');
                self.out.push_str(self.indent);
            }
            '\t' => self.out.push_str(self.unit),
            c => self.out.push(c),
        }
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
        }
        (self.pos > start).then(|| {
            self.chars[start..self.pos]
                .iter()
                .collect::<String>()
                .parse()
                .unwrap_or(u32::MAX)
        })
    }

    fn name(&mut self) -> Option<String> {
        let start = self.pos;
        if !self.peek().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') {
            return None;
        }
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            self.pos += 1;
        }
        Some(self.chars[start..self.pos].iter().collect())
    }

    /// `until` が来るまで（`}` の中）、または最後まで読む。
    fn run(&mut self, until: Option<char>) {
        while let Some(c) = self.peek() {
            if Some(c) == until {
                return;
            }
            self.pos += 1;
            match c {
                '\\' => match self.peek() {
                    Some(n @ ('$' | '}' | '\\' | ',' | '|')) => {
                        self.pos += 1;
                        self.push(n);
                    }
                    _ => self.push('\\'),
                },
                '$' => self.dollar(),
                c => self.push(c),
            }
        }
    }

    fn dollar(&mut self) {
        let at = self.out.len();
        if let Some(n) = self.number() {
            self.stops.push((n, at..at));
            return;
        }
        if let Some(name) = self.name() {
            self.variable(&name, None);
            return;
        }
        if self.peek() != Some('{') {
            self.push('$');
            return;
        }
        let open = self.pos;
        self.pos += 1;
        if let Some(n) = self.number() {
            match self.peek() {
                Some('}') => {
                    self.pos += 1;
                    self.stops.push((n, at..at));
                }
                Some(':') => {
                    self.pos += 1;
                    self.run(Some('}'));
                    self.pos += 1;
                    self.stops.push((n, at..self.out.len()));
                }
                Some('|') => {
                    // 選ぶもの: 最初のものを入れる。
                    self.pos += 1;
                    let mut first = String::new();
                    let mut done = false;
                    while let Some(c) = self.peek() {
                        self.pos += 1;
                        match c {
                            '\\' => {
                                if let Some(n) = self.peek() {
                                    self.pos += 1;
                                    if !done {
                                        first.push(n);
                                    }
                                }
                            }
                            ',' => done = true,
                            '|' if self.peek() == Some('}') => {
                                self.pos += 1;
                                break;
                            }
                            c if !done => first.push(c),
                            _ => {}
                        }
                    }
                    for c in first.chars() {
                        self.push(c);
                    }
                    self.stops.push((n, at..self.out.len()));
                }
                _ => self.literal_from(open),
            }
            return;
        }
        if let Some(name) = self.name() {
            match self.peek() {
                Some('}') => {
                    self.pos += 1;
                    self.variable(&name, None);
                }
                Some(':') => {
                    self.pos += 1;
                    let start = self.out.len();
                    self.run(Some('}'));
                    self.pos += 1;
                    let default: String = self.out[start..].to_string();
                    self.out.truncate(start);
                    self.variable(&name, Some(default));
                }
                _ => {
                    // 変換（`${TM_FILENAME/(.*)/$1/}`）などは扱わない: 閉じ括弧まで飛ばして、名前を入れる。
                    let mut depth = 1;
                    while let Some(c) = self.peek() {
                        self.pos += 1;
                        match c {
                            '\\' => self.pos += 1,
                            '{' => depth += 1,
                            '}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    self.variable(&name, None);
                }
            }
            return;
        }
        self.literal_from(open);
    }

    /// 読めなかった `${`: そのまま文字にする。
    fn literal_from(&mut self, open: usize) {
        self.pos = open;
        self.push('$');
    }

    /// 変数。日付などは今の値、知らないものは既定の値か名前（VS Code と同じく、選ぶところにする）。
    fn variable(&mut self, name: &str, default: Option<String>) {
        let at = self.out.len();
        let value = match name {
            "CURRENT_YEAR" | "CURRENT_MONTH" | "CURRENT_DATE" | "CURRENT_HOUR" | "CURRENT_MINUTE"
            | "CURRENT_SECOND" | "CURRENT_YEAR_SHORT" => Some(now(name)),
            "TM_SELECTED_TEXT" | "CLIPBOARD" | "TM_CURRENT_WORD" => Some(default.clone().unwrap_or_default()),
            "UUID" => Some(uuid()),
            _ => None,
        };
        match value {
            Some(v) => self.out.push_str(&v),
            None => {
                let text = default.unwrap_or_else(|| name.to_string());
                self.out.push_str(&text);
                self.stops.push((u32::MAX, at..self.out.len()));
            }
        }
    }
}

fn now(name: &str) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // 1970-01-01 からの日数を年月日に（UTC）。
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    match name {
        "CURRENT_YEAR" => format!("{y}"),
        "CURRENT_YEAR_SHORT" => format!("{:02}", y % 100),
        "CURRENT_MONTH" => format!("{m:02}"),
        "CURRENT_DATE" => format!("{d:02}"),
        "CURRENT_HOUR" => format!("{:02}", rem / 3600),
        "CURRENT_MINUTE" => format!("{:02}", rem / 60 % 60),
        _ => format!("{:02}", rem % 60),
    }
}

fn uuid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut bytes = [0u8; 16];
    for chunk in bytes.chunks_mut(8) {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        chunk.copy_from_slice(&h.finish().to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(body: &str) -> (String, Option<String>) {
        let e = expand(body, "  ", "    ");
        let sel = e.select.map(|r| e.text[r].to_string());
        (e.text, sel)
    }

    #[test]
    fn placeholders_and_first_stop() {
        assert_eq!(
            run("fn ${1:name}(${2}) {\n\t$0\n}"),
            ("fn name() {\n      \n  }".into(), Some("name".into()))
        );
        assert_eq!(run("a$0b"), ("ab".into(), Some(String::new())));
        assert_eq!(run("${2:x} ${1:y}"), ("x y".into(), Some("y".into())));
        assert_eq!(run("plain"), ("plain".into(), None));
    }

    #[test]
    fn nested_choices_escapes_and_variables() {
        assert_eq!(run("${1:a ${2:b}}"), ("a b".into(), Some("a b".into())));
        assert_eq!(run("${1|one,two|}"), ("one".into(), Some("one".into())));
        assert_eq!(run(r"\$1 \} \\"), ("$1 } \\".into(), None));
        assert_eq!(run("${FOO:bar}$1"), ("bar".into(), Some(String::new())));
        assert_eq!(run("$TM_FILENAME"), ("TM_FILENAME".into(), Some("TM_FILENAME".into())));
        assert_eq!(run("${TM_FILENAME/(.*)/$1/}"), ("TM_FILENAME".into(), Some("TM_FILENAME".into())));
        assert_eq!(run("$ x ${"), ("$ x ${".into(), None));
        assert_eq!(run("${CURRENT_YEAR}").0.len(), 4);
        assert_eq!(uuid().len(), 36);
    }
}
