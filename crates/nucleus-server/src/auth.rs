//! ログイン: パスワードを確かめ、ブラウザにセッションのクッキーを渡す。WebSocket もクッキーで確かめる。

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use rand::Rng as _;
use sha2::{Digest as _, Sha256};

pub const COOKIE: &str = "nucleus_session";

/// 読みやすい、まぎらわしい文字を除いたパスワード（20 文字）。
pub fn generate_password() -> String {
    const CHARS: &[u8] = b"abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::rngs::OsRng;
    (0..20).map(|_| CHARS[rng.gen_range(0..CHARS.len())] as char).collect()
}

#[derive(Clone)]
pub struct Auth {
    password: [u8; 32],
    sessions: Arc<Mutex<HashSet<String>>>,
    /// 続けて間違えた回数（当て推量を遅くする。正しく入れると 0 に戻る）。
    failures: Arc<std::sync::atomic::AtomicU32>,
}

impl Auth {
    pub fn new(password: &str) -> Auth {
        Auth {
            password: Sha256::digest(password.as_bytes()).into(),
            sessions: Arc::default(),
            failures: Arc::default(),
        }
    }

    /// パスワードが合えば、新しいセッションの印を返す。
    pub fn login(&self, password: &str) -> Option<String> {
        let given: [u8; 32] = Sha256::digest(password.as_bytes()).into();
        // 比べるのにかかる時間で中身が分からないように、全部を比べる。
        let same = given
            .iter()
            .zip(self.password.iter())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0;
        if !same {
            self.failures.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return None;
        }
        self.failures.store(0, std::sync::atomic::Ordering::Relaxed);
        let mut bytes = [0u8; 32];
        rand::Rng::fill(&mut rand::rngs::OsRng, &mut bytes);
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        self.sessions.lock().unwrap().insert(token.clone());
        Some(token)
    }

    /// 間違えたあとに待たせる時間（続けて間違えるほど長く。1 秒から倍々で、最大 60 秒）。
    pub fn penalty(&self) -> std::time::Duration {
        let n = self.failures.load(std::sync::atomic::Ordering::Relaxed).clamp(1, 7);
        std::time::Duration::from_secs((1u64 << (n - 1)).min(60))
    }

    /// `Cookie` ヘッダーに、有効なセッションの印があるか。
    pub fn check(&self, cookie_header: Option<&str>) -> bool {
        let Some(header) = cookie_header else { return false };
        let sessions = self.sessions.lock().unwrap();
        header.split(';').any(|c| {
            c.trim()
                .strip_prefix(COOKIE)
                .and_then(|v| v.strip_prefix('='))
                .is_some_and(|t| sessions.contains(t))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_in_only_with_the_password() {
        let a = Auth::new("secret");
        assert!(a.login("wrong").is_none());
        let t = a.login("secret").unwrap();
        assert!(a.check(Some(&format!("x=1; {COOKIE}={t}"))));
        assert!(!a.check(Some(&format!("{COOKIE}=nope"))));
        assert!(!a.check(None));
        assert_eq!(generate_password().len(), 20);
    }

    #[test]
    fn wrong_passwords_wait_longer_each_time() {
        use std::time::Duration;
        let a = Auth::new("secret");
        let mut waits = Vec::new();
        for _ in 0..9 {
            a.login("wrong");
            waits.push(a.penalty());
        }
        assert_eq!(waits[0], Duration::from_secs(1));
        assert_eq!(waits[1], Duration::from_secs(2));
        assert_eq!(waits[2], Duration::from_secs(4));
        assert_eq!(*waits.last().unwrap(), Duration::from_secs(60));
        // 正しく入れたら、もとに戻る。
        a.login("secret").unwrap();
        a.login("wrong");
        assert_eq!(a.penalty(), Duration::from_secs(1));
    }
}
