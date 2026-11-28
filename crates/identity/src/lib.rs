//! 共同開発で使う、利用者の ID。
//!
//! - 利用者ごとに ed25519 の鍵を 1 つ持つ。**UUID は公開鍵から決まる**（SHA-256 の初めの 16 バイト）ので、
//!   ほかの人が同じ UUID を名乗るには秘密鍵が要る。名前は自由に変えられる（UUID は変わらない）。
//! - つなぐときは、相手（公開している側）が送ってきた合図（challenge）に署名して、自分の鍵であることを示す。
//! - 鍵の元（seed、32 バイトの乱数）は呼んだ側が用意する（デスクトップは OS、ブラウザは crypto.getRandomValues）。

use ed25519_dalek::{Signature, Signer as _, SigningKey, Verifier as _, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// 保存する形（identity.json）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Identity {
    /// 表示する名前（自由に変えられる）。
    pub name: String,
    /// 鍵の元（秘密。外に出さない）。
    seed: [u8; 32],
}

impl Identity {
    /// 新しく作る。`seed` は暗号に使える乱数。
    pub fn new(name: impl Into<String>, seed: [u8; 32]) -> Identity {
        Identity {
            name: name.into(),
            seed,
        }
    }

    fn key(&self) -> SigningKey {
        SigningKey::from_bytes(&self.seed)
    }

    /// 公開鍵（相手に渡す）。
    pub fn public(&self) -> [u8; 32] {
        self.key().verifying_key().to_bytes()
    }

    /// この利用者の UUID。
    pub fn uuid(&self) -> String {
        uuid_of(&self.public())
    }

    /// 合図に署名する。
    pub fn sign(&self, challenge: &[u8]) -> Vec<u8> {
        self.key().sign(&message(challenge)).to_bytes().to_vec()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("identity serializes")
    }

    pub fn from_json(text: &str) -> Option<Identity> {
        serde_json::from_str(text).ok()
    }
}

/// 署名するもの（Nucleus の合図だと分かる前置きを付ける。ほかの用途の署名と取り違えないように）。
fn message(challenge: &[u8]) -> Vec<u8> {
    let mut m = b"nucleus-join-v1:".to_vec();
    m.extend_from_slice(challenge);
    m
}

/// 公開鍵から決まる UUID（`xxxxxxxx-xxxx-8xxx-yxxx-xxxxxxxxxxxx`、RFC 9562 の版 8）。
pub fn uuid_of(public: &[u8; 32]) -> String {
    let h = Sha256::digest(public);
    let mut b = [0u8; 16];
    b.copy_from_slice(&h[..16]);
    b[6] = (b[6] & 0x0f) | 0x80; // 版 8（独自の決め方）
    b[8] = (b[8] & 0x3f) | 0x80; // RFC の変種
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// 署名を確かめる。正しければ、その人の UUID を返す。
pub fn verify(public: &[u8], challenge: &[u8], signature: &[u8]) -> Option<String> {
    let public: [u8; 32] = public.try_into().ok()?;
    let key = VerifyingKey::from_bytes(&public).ok()?;
    let sig = Signature::from_slice(signature).ok()?;
    key.verify(&message(challenge), &sig).ok()?;
    Some(uuid_of(&public))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_follows_the_key_and_signatures_prove_it() {
        let a = Identity::new("Alice", [7; 32]);
        let b = Identity::new("Mallory", [9; 32]);
        assert_eq!(
            a.uuid(),
            Identity::new("renamed", [7; 32]).uuid(),
            "names do not change the UUID"
        );
        assert_ne!(a.uuid(), b.uuid());
        assert_eq!(a.uuid().len(), 36);
        assert_eq!(&a.uuid()[14..15], "8");

        let challenge = b"random-challenge";
        let sig = a.sign(challenge);
        assert_eq!(verify(&a.public(), challenge, &sig), Some(a.uuid()));
        // 別の人の署名、別の合図、壊れた署名は通らない。
        assert_eq!(verify(&a.public(), challenge, &b.sign(challenge)), None);
        assert_eq!(verify(&a.public(), b"other", &sig), None);
        assert_eq!(verify(&a.public(), challenge, &sig[..10]), None);

        let back = Identity::from_json(&a.to_json()).unwrap();
        assert_eq!(back.uuid(), a.uuid());
        assert_eq!(back.name, "Alice");
    }
}
