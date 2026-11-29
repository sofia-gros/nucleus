//! 記録（ログ）の出し方。アプリと nucleus-server の両方で使う。

/// 記録は、画面（端末）と、データの置き場の `logs/<name>.log` の両方に書く。Windows のリリース版は端末を
/// 出さないので、困ったときはこのファイルを見る（起動のたびに書き直す。前回の分は `<name>.old.log`）。
pub fn init(name: &str) {
    struct Tee(Option<std::fs::File>);
    impl std::io::Write for Tee {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let _ = std::io::stderr().write_all(buf);
            if let Some(f) = &mut self.0 {
                let _ = f.write_all(buf);
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            if let Some(f) = &mut self.0 {
                f.flush()?;
            }
            Ok(())
        }
    }
    let dir = remote::unwire(&host::fs::host_info().data_dir).join("logs");
    let file = std::fs::create_dir_all(&dir).ok().and_then(|_| {
        let path = dir.join(format!("{name}.log"));
        let _ = std::fs::rename(&path, dir.join(format!("{name}.old.log")));
        std::fs::File::create(path).ok()
    });
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .target(env_logger::Target::Pipe(Box::new(Tee(file))))
        .init();
}
