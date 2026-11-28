//! HTTPS の証明書。持っていなければ自分で作り（自己署名）、データの置き場に保存して次からも使う。

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use sha2::{Digest as _, Sha256};

/// 証明書と鍵（PEM）の場所。なければ作る。
pub fn self_signed(host: &str) -> anyhow::Result<(PathBuf, PathBuf)> {
    let dir = dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("nucleus")
        .join("server");
    let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
    if cert.is_file() && key.is_file() {
        return Ok((cert, key));
    }
    std::fs::create_dir_all(&dir)?;
    let mut names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    if host != "0.0.0.0" && host != "::" && !names.contains(&host.to_string()) {
        names.push(host.to_string());
    }
    let made = rcgen::generate_simple_self_signed(names).context("証明書を作れない")?;
    std::fs::write(&cert, made.cert.pem())?;
    write_private(&key, made.key_pair.serialize_pem().as_bytes())?;
    log::info!("証明書を作った: {}", cert.display());
    Ok((cert, key))
}

/// 鍵は持ち主だけが読めるようにする。
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// 証明書の SHA-256 の指紋（`AB:CD:…`）。ブラウザの警告画面の証明書と見比べられる。
pub fn fingerprint(cert_pem: &Path) -> anyhow::Result<String> {
    let text = std::fs::read_to_string(cert_pem)?;
    let b64: String = text
        .lines()
        .skip_while(|l| !l.starts_with("-----BEGIN CERTIFICATE"))
        .skip(1)
        .take_while(|l| !l.starts_with("-----END"))
        .collect();
    let der = decode_base64(&b64).context("証明書を読めない")?;
    let digest = Sha256::digest(&der);
    Ok(digest.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":"))
}

fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let bytes: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n |= val(*c)? << (18 - 6 * i);
        }
        let take = chunk.len() * 6 / 8;
        out.extend_from_slice(&n.to_be_bytes()[1..1 + take]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        assert_eq!(decode_base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(decode_base64("aGk=").unwrap(), b"hi");
    }
}
