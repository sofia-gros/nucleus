//! プログラムを動かす。git などは終わるまで待って出力をまとめて返し（[`run`]）、
//! タスク（ビルドなど）は出力を流しながら動かす（[`HostTask`]）。

use std::{
    io::Write as _,
    process::{Child, Stdio},
    sync::{Arc, Mutex},
};

use remote::{Event, ProcessOutput, ProcessSpec};

/// 出力を流しながら動いているタスク。
pub struct HostTask {
    pid: u32,
    child: Arc<Mutex<Child>>,
}

impl HostTask {
    /// 起動する。`emit` に出力（行ごと）と終わりを届ける。
    pub fn start(
        id: u64,
        spec: ProcessSpec,
        emit: impl Fn(Event) + Send + Sync + 'static,
    ) -> std::io::Result<HostTask> {
        let mut cmd = background::command(&spec.program);
        cmd.args(&spec.args)
            .envs(spec.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("GIT_TERMINAL_PROMPT", "0");
        if let Some(cwd) = &spec.cwd {
            cmd.current_dir(cwd);
        }
        #[cfg(unix)]
        {
            // 子の子（cargo が動かすものなど）もまとめて止められるように、別のプロセスグループにする。
            use std::os::unix::process::CommandExt as _;
            cmd.process_group(0);
        }
        let mut child = cmd.spawn()?;
        let pid = child.id();
        let pipes: Vec<Box<dyn std::io::Read + Send>> = [
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        .collect();
        let child = Arc::new(Mutex::new(child));
        let emit = Arc::new(emit);
        let readers: Vec<_> = pipes
            .into_iter()
            .map(|pipe| {
                let emit = emit.clone();
                std::thread::spawn(move || {
                    use std::io::BufRead as _;
                    let mut r = std::io::BufReader::new(pipe);
                    let mut buf = Vec::new();
                    loop {
                        buf.clear();
                        match r.read_until(b'\n', &mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(_) => emit(Event::TaskOutput {
                                id,
                                text: String::from_utf8_lossy(&buf).into_owned(),
                            }),
                        }
                    }
                })
            })
            .collect();
        let waiter = child.clone();
        std::thread::Builder::new().name("host-task".into()).spawn(move || {
            for r in readers {
                let _ = r.join();
            }
            // 出力を読み終えてから待つ（閉じたあとは、すぐ終わる）。
            let code = loop {
                if let Ok(mut c) = waiter.lock() {
                    match c.try_wait() {
                        Ok(Some(status)) => break status.code(),
                        Ok(None) => {}
                        Err(_) => break None,
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            };
            emit(Event::TaskExited { id, code });
        })?;
        Ok(HostTask { pid, child })
    }

    /// 止める（子のプロセスもまとめて）。
    pub fn kill(&self) {
        #[cfg(unix)]
        {
            // 起動のときに作ったプロセスグループ（番号は子の pid）へ送る。0 や 1 には決して送らない。
            // 外の `kill` コマンドは使わない（負の番号の読み方が環境で違い、ほかのプロセスまで止めたことがある）。
            if let Ok(pgid) = libc::pid_t::try_from(self.pid)
                && pgid > 1
            {
                // SAFETY: 引数は数だけで、メモリには触れない。
                unsafe {
                    libc::kill(-pgid, libc::SIGTERM);
                }
            }
        }
        #[cfg(windows)]
        {
            let _ = background::command("taskkill")
                .args(["/T", "/F", "/PID", &self.pid.to_string()])
                .status();
        }
        if let Ok(mut c) = self.child.lock() {
            let _ = c.kill();
        }
    }
}

impl Drop for HostTask {
    fn drop(&mut self) {
        // つながりが切れた: 動いていれば止める。終わっていれば何もしない。
        let running = self
            .child
            .lock()
            .map(|mut c| matches!(c.try_wait(), Ok(None)))
            .unwrap_or(false);
        if running {
            self.kill();
        }
    }
}

pub fn run(spec: ProcessSpec) -> std::io::Result<ProcessOutput> {
    let mut cmd = background::command(&spec.program);
    cmd.args(&spec.args)
        .envs(spec.env.iter().map(|(k, v)| (k, v)))
        .stdin(if spec.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(cwd) = &spec.cwd {
        cmd.current_dir(cwd);
    }
    let mut child = cmd.spawn()?;
    if let Some(input) = spec.stdin
        && let Some(mut stdin) = child.stdin.take()
    {
        // 大きな入力でも詰まらないように、書くのは別のスレッドで。
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    let out = child.wait_with_output()?;
    Ok(ProcessOutput {
        code: out.status.code(),
        stdout: out.stdout,
        stderr: out.stderr,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn streams_task_output_and_exit_code() {
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let _task = HostTask::start(
            7,
            ProcessSpec {
                program: "sh".into(),
                args: vec!["-c".into(), "echo one; echo two >&2; exit 4".into()],
                ..Default::default()
            },
            move |e| {
                let _ = tx.lock().unwrap().send(e);
            },
        )
        .unwrap();
        let mut text = String::new();
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap() {
                Event::TaskOutput { id: 7, text: t } => text.push_str(&t),
                Event::TaskExited { id: 7, code } => {
                    assert_eq!(code, Some(4));
                    break;
                }
                _ => {}
            }
        }
        assert!(text.contains("one\n") && text.contains("two\n"));
    }

    #[test]
    fn kill_stops_the_whole_task() {
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let task = HostTask::start(
            8,
            ProcessSpec {
                program: "sh".into(),
                args: vec!["-c".into(), "echo start; sleep 60; echo never".into()],
                ..Default::default()
            },
            move |e| {
                let _ = tx.lock().unwrap().send(e);
            },
        )
        .unwrap();
        // 動き出すのを待ってから止める。
        loop {
            if let Event::TaskOutput { .. } = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap() {
                break;
            }
        }
        task.kill();
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap() {
                Event::TaskExited { id: 8, .. } => break,
                Event::TaskOutput { text, .. } => assert!(!text.contains("never")),
                _ => {}
            }
        }
    }

    #[test]
    fn runs_with_input_and_reports_failure() {
        let out = run(ProcessSpec {
            program: "sh".into(),
            args: vec!["-c".into(), "cat; echo err >&2; exit 3".into()],
            stdin: Some(b"hello".to_vec()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(out.stdout, b"hello");
        assert_eq!(out.stderr, b"err\n");
        assert_eq!(out.code, Some(3));
        assert!(!out.success());
        assert!(
            run(ProcessSpec {
                program: "no-such-program-xyz".into(),
                ..Default::default()
            })
            .is_err()
        );
    }
}
