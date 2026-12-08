//! Windows 向けのビルドでは、実行ファイルにアイコン（packaging/icons/nucleus.ico）と版の情報を入れる。
//! エクスプローラー・タスクバー・「プログラムと機能」に出る。

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/icons/nucleus.ico");
    println!("cargo:rerun-if-env-changed=NUCLEUS_VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../packaging/icons/nucleus.ico")
        .set("ProductName", "Nucleus")
        .set("FileDescription", "Nucleus")
        .set("CompanyName", "Nucleus")
        .set("OriginalFilename", "nucleus.exe");
    if let Ok(tag) = std::env::var("NUCLEUS_VERSION") {
        res.set("ProductVersion", tag.trim_start_matches('v'));
    }
    if let Err(e) = res.compile() {
        // アイコンが入らないだけなので、ビルドは止めない。
        println!("cargo:warning=実行ファイルにアイコンを入れられなかった: {e}");
    }
}
