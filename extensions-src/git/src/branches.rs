//! ブランチの切り替え・作成（VS Code の「Checkout to…」と同じ）。ステータスバーのブランチ名を押すと、
//! 候補から選ぶ画面（`host.quick-pick`）に「新しいブランチを作る」・ローカルのブランチ・リモートのブランチを出す。
//! 新しいブランチの名前は、文字を打ってもらう欄（`host.input-box`、API 1.8.0）で聞く。

/// `git for-each-ref` に渡す形。項目は NUL で区切る。
pub const FORMAT: &str = "--format=%(refname)%00%(HEAD)%00%(committerdate:relative)%00%(subject)";

#[derive(Debug, PartialEq)]
pub struct Branch {
    /// `main`・`origin/main` など。
    pub name: String,
    pub remote: bool,
    pub current: bool,
    /// 最後のコミットの「いつ・何」。
    pub detail: String,
}

/// `git for-each-ref <FORMAT> refs/heads refs/remotes` の出力を読む。`origin/HEAD` は除く。
pub fn parse(out: &str) -> Vec<Branch> {
    out.lines()
        .filter_map(|line| {
            let mut parts = line.split('\0');
            let refname = parts.next()?;
            let head = parts.next().unwrap_or_default();
            let when = parts.next().unwrap_or_default();
            let subject = parts.next().unwrap_or_default();
            let (name, remote) = if let Some(n) = refname.strip_prefix("refs/heads/") {
                (n, false)
            } else {
                (refname.strip_prefix("refs/remotes/")?, true)
            };
            if remote && name.ends_with("/HEAD") {
                return None;
            }
            let detail = match (when.is_empty(), subject.is_empty()) {
                (false, false) => format!("{when} · {subject}"),
                (false, true) => when.to_string(),
                _ => subject.to_string(),
            };
            Some(Branch {
                name: name.to_string(),
                remote,
                current: head == "*",
                detail,
            })
        })
        .collect()
}

/// リモートのブランチ `origin/feature` を切り替えたときの、ローカルの名前（`feature`）。
pub fn local_name(remote: &str) -> &str {
    remote.split_once('/').map_or(remote, |(_, n)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_branches() {
        let out = "refs/heads/main\0*\x002 hours ago\0Fix it\n\
                   refs/heads/dev\0 \x003 days ago\0Try\n\
                   refs/remotes/origin/HEAD\0 \0\0\n\
                   refs/remotes/origin/feature/x\0 \x001 week ago\0Add x\n";
        let b = parse(out);
        assert_eq!(b.len(), 3);
        assert_eq!(
            b[0],
            Branch {
                name: "main".into(),
                remote: false,
                current: true,
                detail: "2 hours ago · Fix it".into()
            }
        );
        assert!(!b[1].current);
        assert!(b[2].remote);
        assert_eq!(local_name(&b[2].name), "feature/x");
    }
}
