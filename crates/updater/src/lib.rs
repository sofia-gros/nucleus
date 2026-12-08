//! Nucleus 本体の更新（デスクトップ版）。
//!
//! 1. `check`: GitHub Releases の一覧から、いまより新しい版を探す（`v0.1.0-alpha.5` のようなタグ）。
//! 2. `install`: その版の配布物（この OS 用）を取ってきて、SHA256SUMS で確かめ、いまの実行ファイル
//!    （macOS は .app）と入れ替える。動いている実行ファイルは名前を変えて残し、次に起動したときに消す。
//! 3. `restart`: 新しい版を起動して、いまのものを終える。
//!
//! いまの版は、リリースのビルドで `NUCLEUS_VERSION`（タグ）として埋め込む。開発版は Cargo.toml の版。

use std::{
    io::Read as _,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, anyhow, bail};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

/// 版を探す場所（GitHub の API）。
pub const RELEASES_URL: &str = "https://api.github.com/repos/sofia-gros/nucleus/releases?per_page=20";

/// 配布物の上限（バイト）。
const MAX_ASSET: u64 = 512 << 20;

/// いま動いている版。
pub fn current_version() -> Version {
    let raw = option_env!("NUCLEUS_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
    parse_tag(raw).unwrap_or_else(|| Version::new(0, 0, 0))
}

/// `v0.1.0-alpha.5` → 0.1.0-alpha.5
pub fn parse_tag(tag: &str) -> Option<Version> {
    Version::parse(tag.trim().trim_start_matches('v')).ok()
}

/// 新しい版。
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub tag: String,
    /// 版の名前（例: `Nucleus v0.1.0-alpha.5`）。
    pub name: String,
    /// 説明（リリースノートの初めの数行）。
    pub summary: String,
    pub url: String,
    pub prerelease: bool,
    /// この OS 用の配布物。
    asset: Option<String>,
    sums: Option<String>,
}

impl Release {
    /// この OS 用の配布物があるか（なければ、ページを開いてもらう）。
    pub fn installable(&self) -> bool {
        self.asset.is_some()
    }
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
}

/// この OS の配布物の名前（release.yml と同じ）。
pub fn asset_name() -> Option<&'static str> {
    if cfg!(target_os = "windows") {
        Some("nucleus-windows-x86_64.zip")
    } else if cfg!(target_os = "macos") {
        Some("nucleus-macos-universal.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("nucleus-linux-x86_64.tar.gz")
    } else {
        None
    }
}

fn agent() -> ureq::Agent {
    // OS の証明書を使う（社内のプロキシなどの証明書も通る）。
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(std::time::Duration::from_secs(120)))
        .user_agent("nucleus-editor")
        .build()
        .new_agent()
}

fn get(url: &str, limit: u64) -> anyhow::Result<Vec<u8>> {
    let mut resp = agent()
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .with_context(|| url.to_string())?;
    Ok(resp.body_mut().with_config().limit(limit).read_to_vec()?)
}

/// Microsoft Store から入れた版か（MSIX のパッケージは `…\WindowsApps\…` に置かれる）。
/// そのときは Store が更新するので、自分では更新しない（パッケージの中は書き換えられない）。
pub fn managed_by_store() -> bool {
    cfg!(target_os = "windows")
        && std::env::current_exe()
            .map(|p| in_windows_apps(&p.to_string_lossy()))
            .unwrap_or(false)
}

fn in_windows_apps(path: &str) -> bool {
    path.to_ascii_lowercase().replace('/', "\\").contains("\\windowsapps\\")
}

/// いまより新しい版を探す。`prerelease` が false なら、プレリリースは見ない。
/// Store から入れた版では探さない（[`managed_by_store`]）。
pub fn check(prerelease: bool) -> anyhow::Result<Option<Release>> {
    if managed_by_store() {
        return Ok(None);
    }
    check_github(prerelease)
}

fn check_github(prerelease: bool) -> anyhow::Result<Option<Release>> {
    let body = get(RELEASES_URL, 8 << 20)?;
    let list: Vec<ApiRelease> = serde_json::from_slice(&body)?;
    Ok(newest(list, &current_version(), prerelease))
}

fn newest(list: Vec<ApiRelease>, current: &Version, prerelease: bool) -> Option<Release> {
    list.into_iter()
        .filter(|r| !r.draft && (prerelease || !r.prerelease))
        .filter_map(|r| Some((parse_tag(&r.tag_name)?, r)))
        .filter(|(v, _)| v > current)
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(version, r)| {
            let find = |name: &str| {
                r.assets
                    .iter()
                    .find(|a| a.name == name)
                    .map(|a| a.browser_download_url.clone())
            };
            Release {
                summary: summary(r.body.as_deref().unwrap_or("")),
                name: r.name.clone().unwrap_or_else(|| r.tag_name.clone()),
                asset: asset_name().and_then(find),
                sums: find("SHA256SUMS.txt"),
                version,
                tag: r.tag_name,
                url: r.html_url,
                prerelease: r.prerelease,
            }
        })
}

/// リリースノートの初めの方（見出しや自動の変更一覧を除いて、最大 6 行）。
fn summary(body: &str) -> String {
    body.lines()
        .map(str::trim)
        .take_while(|l| !l.starts_with("**Full Changelog**") && !l.starts_with("## What's Changed"))
        .filter(|l| !l.is_empty())
        .map(|l| l.trim_start_matches('#').trim())
        .take(6)
        .collect::<Vec<_>>()
        .join("\n")
}

/// 入れ替えの結果。
#[derive(Debug)]
pub struct Installed {
    /// 次に起動するもの。
    pub executable: PathBuf,
}

/// 新しい版を取ってきて、いまのものと入れ替える。時間がかかるので、バックグラウンドで呼ぶこと。
pub fn install(release: &Release) -> anyhow::Result<Installed> {
    if managed_by_store() {
        bail!("Microsoft Store から入れた版は、Store が更新する");
    }
    let url = release
        .asset
        .as_ref()
        .ok_or_else(|| anyhow!("この OS 用の配布物がない"))?;
    let name = asset_name().expect("asset exists only when the OS has a name");
    let bytes = get(url, MAX_ASSET)?;
    if let Some(sums) = &release.sums {
        let sums = String::from_utf8_lossy(&get(sums, 1 << 20)?).into_owned();
        verify(&bytes, name, &sums)?;
    }
    let exe = std::env::current_exe()?;
    // 置き換えるもの: macOS は .app ごと、ほかは実行ファイル。
    let target = if cfg!(target_os = "macos") {
        exe.ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .map(Path::to_path_buf)
            .ok_or_else(|| anyhow!(".app の中で動いていない"))?
    } else {
        exe.clone()
    };
    let parent = target.parent().ok_or_else(|| anyhow!("置き場所が分からない"))?;
    let staging = parent.join(".nucleus-update");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).context("更新を置く場所を作れない（書き込みの権限がない？）")?;
    if name.ends_with(".zip") {
        unzip(&bytes, &staging)?;
    } else {
        untar(&bytes, &staging)?;
    }
    let new = find_new(&staging, &target)?;
    let old = old_path(&target);
    let _ = remove_any(&old);
    std::fs::rename(&target, &old).context("いまの版を退かせない")?;
    if let Err(e) = std::fs::rename(&new, &target) {
        // 元に戻す。
        let _ = std::fs::rename(&old, &target);
        return Err(e).context("新しい版を置けない");
    }
    // 共同開発でブラウザに出す画面（実行ファイルの隣の web/）も入れ替える。macOS は .app の中にある。
    if let Some(new_web) = new.parent().map(|d| d.join("web")).filter(|d| d.is_dir()) {
        replace_web(&new_web, &parent.join("web"));
    }
    let _ = std::fs::remove_dir_all(&staging);
    Ok(Installed { executable: exe })
}

fn verify(bytes: &[u8], name: &str, sums: &str) -> anyhow::Result<()> {
    let want = sums
        .lines()
        .find_map(|l| {
            let (hash, file) = l.split_once(char::is_whitespace)?;
            (file.trim().trim_start_matches('*') == name).then(|| hash.to_lowercase())
        })
        .ok_or_else(|| anyhow!("SHA256SUMS に {name} がない"))?;
    let got = format!("{:x}", Sha256::digest(bytes));
    if got != want {
        bail!("{name} の中身が壊れている（SHA-256 が合わない）");
    }
    Ok(())
}

fn safe(rel: &Path) -> bool {
    rel.components().all(|c| matches!(c, std::path::Component::Normal(_)))
}

fn unzip(bytes: &[u8], dest: &Path) -> anyhow::Result<()> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let Some(rel) = f.enclosed_name() else { continue };
        if !safe(&rel) {
            continue;
        }
        let out = dest.join(&rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p)?;
        }
        // macOS の .app の中にはシンボリックリンクがある（ditto で作った zip）。
        #[cfg(unix)]
        if f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            let mut target = String::new();
            f.read_to_string(&mut target)?;
            std::os::unix::fs::symlink(target, &out)?;
            continue;
        }
        let mut data = Vec::new();
        f.read_to_end(&mut data)?;
        std::fs::write(&out, data)?;
        #[cfg(unix)]
        if let Some(mode) = f.unix_mode() {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode & 0o777))?;
        }
    }
    Ok(())
}

fn untar(bytes: &[u8], dest: &Path) -> anyhow::Result<()> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    for entry in tar.entries()? {
        let mut e = entry?;
        let rel = e.path()?.into_owned();
        if !safe(&rel) {
            continue;
        }
        e.unpack(dest.join(rel))?;
    }
    Ok(())
}

/// 取ってきたものの中から、置き換えるもの（同じ名前のもの）を探す。
fn find_new(staging: &Path, target: &Path) -> anyhow::Result<PathBuf> {
    let want = target.file_name().ok_or_else(|| anyhow!("名前がない"))?;
    let mut stack = vec![staging.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir)?.flatten() {
            let p = e.path();
            // macOS は .app（フォルダ）、ほかは実行ファイル（同じ名前のフォルダと取り違えない）。
            let kind_ok = if target.extension().is_some_and(|x| x == "app") {
                p.is_dir()
            } else {
                p.is_file()
            };
            if p.file_name() == Some(want) && kind_ok {
                return Ok(p);
            }
            if p.is_dir() && p.extension().is_none_or(|x| x != "app") {
                stack.push(p);
            }
        }
    }
    bail!("配布物の中に {} がない", want.to_string_lossy())
}

fn replace_web(new: &Path, target: &Path) {
    let old = old_path(target);
    let _ = remove_any(&old);
    if target.exists() && std::fs::rename(target, &old).is_err() {
        return;
    }
    if std::fs::rename(new, target).is_err() {
        let _ = std::fs::rename(&old, target);
    }
}

fn old_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".old");
    target.with_file_name(name)
}

fn remove_any(p: &Path) -> std::io::Result<()> {
    if p.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

/// 前回の更新で退かせた古い版を消す（起動したときに呼ぶ）。
pub fn clean_up() {
    let Ok(exe) = std::env::current_exe() else { return };
    let target = if cfg!(target_os = "macos") {
        exe.ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .map(Path::to_path_buf)
    } else {
        Some(exe)
    };
    if let Some(t) = target {
        let web = t.with_file_name("web");
        for old in [old_path(&t), old_path(&web)] {
            if old.exists() {
                let _ = remove_any(&old);
            }
        }
    }
}

/// 新しい版を起動する（呼んだ側はそのあとアプリを終える）。
pub fn restart(installed: &Installed) -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    background::command(&installed.executable).args(args).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_packages_live_in_windows_apps() {
        assert!(in_windows_apps(
            r"C:\Program Files\WindowsApps\Nucleus_1.4.0.0_x64__abc\nucleus.exe"
        ));
        assert!(in_windows_apps("C:/Program Files/windowsapps/x/nucleus.exe"));
        assert!(!in_windows_apps(r"C:\Users\me\Nucleus\nucleus.exe"));
    }

    fn rel(tag: &str, pre: bool) -> ApiRelease {
        ApiRelease {
            tag_name: tag.into(),
            name: Some(format!("Nucleus {tag}")),
            body: Some("## Notes\nFaster search.\n\nNew settings.\n\n**Full Changelog**: x".into()),
            html_url: format!("https://example/{tag}"),
            draft: false,
            prerelease: pre,
            assets: vec![],
        }
    }

    #[test]
    fn picks_the_newest_later_version() {
        let cur = parse_tag("v0.1.0-alpha.4").unwrap();
        let list = vec![
            rel("v0.1.0-alpha.3", true),
            rel("v0.1.0-alpha.10", true),
            rel("v0.1.0-alpha.5", true),
            rel("not-a-version", false),
        ];
        let r = newest(list, &cur, true).unwrap();
        assert_eq!(r.tag, "v0.1.0-alpha.10");
        assert_eq!(r.summary, "Notes\nFaster search.\nNew settings.");
        assert!(newest(vec![rel("v0.1.0-alpha.5", true)], &cur, false).is_none());
        assert!(newest(vec![rel("v0.1.0-alpha.4", true)], &cur, true).is_none());
        assert!(newest(vec![rel("v0.1.0", false)], &cur, false).is_some());
    }

    #[test]
    fn verifies_checksums() {
        let sums = format!("{:x}  a.zip\n", Sha256::digest(b"abc"));
        assert!(verify(b"abc", "a.zip", &sums).is_ok());
        assert!(verify(b"abd", "a.zip", &sums).is_err());
        assert!(verify(b"abc", "b.zip", &sums).is_err());
    }

    #[test]
    fn unpacks_zip_and_finds_the_executable() {
        let d = tempfile::tempdir().unwrap();
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            w.start_file("Nucleus/nucleus.exe", o).unwrap();
            std::io::Write::write_all(&mut w, b"new").unwrap();
            w.start_file("../evil", o).unwrap();
            w.finish().unwrap();
        }
        unzip(buf.get_ref(), d.path()).unwrap();
        let found = find_new(d.path(), Path::new("/somewhere/nucleus.exe")).unwrap();
        assert_eq!(std::fs::read(found).unwrap(), b"new");
        // Linux の配布物は nucleus/nucleus（フォルダと実行ファイルが同じ名前）。
        let l = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(l.path().join("nucleus")).unwrap();
        std::fs::write(l.path().join("nucleus/nucleus"), b"bin").unwrap();
        let found = find_new(l.path(), Path::new("/opt/nucleus")).unwrap();
        assert_eq!(found, l.path().join("nucleus/nucleus"));
        assert!(!d.path().parent().unwrap().join("evil").exists());
    }
}
