//! 行ごとの Blame: カーソルのある行の終わりに「だれが・いつ・どのコミットで」を薄く出す（GitLens と同じ）。
//! `git blame --porcelain` を読み、行の注釈の API（1.7.0、`host.set-annotations` の cursor-only）で渡す。

use std::collections::HashMap;

/// 1 つのコミットの情報。
#[derive(Clone, Debug, Default, PartialEq)]
struct Commit {
    author: String,
    time: i64,
    summary: String,
}

/// `git blame --porcelain` の出力から、行（0 から）ごとの注釈の文字を作る。`now` は今の UNIX 時刻（秒）。
pub fn annotations(porcelain: &str, now: i64) -> Vec<(u32, String)> {
    let mut commits: HashMap<String, Commit> = HashMap::new();
    let mut out = Vec::new();
    let mut current: Option<(String, u32)> = None;
    for line in porcelain.lines() {
        if let Some(_content) = line.strip_prefix('\t') {
            // 行の中身。この前のヘッダーの行が、この行のもの。
            if let Some((sha, final_line)) = current.take() {
                let c = commits.get(&sha).cloned().unwrap_or_default();
                out.push((final_line.saturating_sub(1), label(&sha, &c, now)));
            }
            continue;
        }
        let mut words = line.split(' ');
        let first = words.next().unwrap_or_default();
        if first.len() == 40 && first.bytes().all(|b| b.is_ascii_hexdigit()) {
            let _orig = words.next();
            let final_line = words.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            commits.entry(first.to_string()).or_default();
            current = Some((first.to_string(), final_line));
            continue;
        }
        let Some((sha, _)) = &current else { continue };
        let Some(c) = commits.get_mut(sha) else { continue };
        let rest = line.split_once(' ').map_or("", |(_, r)| r);
        match first {
            "author" => c.author = rest.to_string(),
            "author-time" => c.time = rest.parse().unwrap_or(0),
            "summary" => c.summary = rest.to_string(),
            _ => {}
        }
    }
    out
}

fn label(sha: &str, c: &Commit, now: i64) -> String {
    if sha.bytes().all(|b| b == b'0') {
        return "You, uncommitted changes".into();
    }
    let mut summary: String = c.summary.chars().take(60).collect();
    if c.summary.chars().count() > 60 {
        summary.push('…');
    }
    format!("{}, {} · {}", c.author, ago(now - c.time), summary)
}

/// 「3 days ago」のような書き方。
fn ago(seconds: i64) -> String {
    let s = seconds.max(0);
    let (n, unit) = match s {
        0..60 => return "just now".into(),
        60..3600 => (s / 60, "minute"),
        3600..86_400 => (s / 3600, "hour"),
        86_400..2_592_000 => (s / 86_400, "day"),
        2_592_000..31_536_000 => (s / 2_592_000, "month"),
        _ => (s / 31_536_000, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_porcelain_output() {
        let a = "a".repeat(40);
        let z = "0".repeat(40);
        let text = format!(
            "{a} 1 1 2\nauthor Ann\nauthor-time 1000\nsummary Add the first lines\nfilename x\n\tone\n\
             {a} 2 2\n\ttwo\n{z} 3 3 1\nauthor Not Committed Yet\nauthor-time 5000\nsummary Version of x\n\tthree\n"
        );
        let out = annotations(&text, 1000 + 3 * 86_400);
        assert_eq!(
            out,
            vec![
                (0, "Ann, 3 days ago · Add the first lines".to_string()),
                (1, "Ann, 3 days ago · Add the first lines".to_string()),
                (2, "You, uncommitted changes".to_string()),
            ]
        );
        assert_eq!(ago(3600), "1 hour ago");
    }
}
