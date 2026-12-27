//! Abstracción de procesos: todo lo que lanza Globbie pasa por `CommandRunner`.

use std::collections::HashMap;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::session::{CommandRecord, CommandSink, StepId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
    pub timed_out: bool,
}

impl CommandOutput {
    pub fn ok(stdout: &str) -> Self {
        Self {
            exit_code: Some(0),
            stdout: stdout.to_string(),
            stderr: String::new(),
            duration_ms: 0,
            timed_out: false,
        }
    }

    pub fn fail(code: i32, stderr: &str) -> Self {
        Self {
            exit_code: Some(code),
            stdout: String::new(),
            stderr: stderr.to_string(),
            duration_ms: 0,
            timed_out: false,
        }
    }
}

pub trait CommandRunner: Send + Sync {
    fn run(&self, program: &Path, args: &[String], timeout: Duration) -> io::Result<CommandOutput>;
}

/// Ejecuta procesos reales; los mata al vencer el tiempo límite.
pub struct RealRunner;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Lector que acumula lo leído en un búfer compartido y avisa al llegar a EOF.
/// Así se puede devolver lo recogido aunque un proceso nieto mantenga las tuberías abiertas.
fn drain<T: Read + Send + 'static>(mut pipe: T, done: mpsc::Sender<()>) -> Arc<Mutex<Vec<u8>>> {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let shared = Arc::clone(&buf);
    thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        while let Ok(n) = pipe.read(&mut chunk) {
            if n == 0 {
                break;
            }
            shared.lock().unwrap().extend_from_slice(&chunk[..n]);
        }
        let _ = done.send(());
    });
    buf
}

/// Tiempo máximo de espera a que se vacíen las tuberías tras terminar el proceso directo.
const DRAIN_GRACE: Duration = Duration::from_millis(500);

fn text_of(buf: &Arc<Mutex<Vec<u8>>>) -> String {
    String::from_utf8_lossy(&buf.lock().unwrap()).into_owned()
}

impl CommandRunner for RealRunner {
    fn run(&self, program: &Path, args: &[String], timeout: Duration) -> io::Result<CommandOutput> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let start = Instant::now();
        let mut child = cmd.spawn()?;
        let (done_tx, done_rx) = mpsc::channel();
        let out_buf = drain(child.stdout.take().expect("stdout piped"), done_tx.clone());
        let err_buf = drain(child.stderr.take().expect("stderr piped"), done_tx);
        let mut timed_out = false;
        let status = loop {
            if let Some(st) = child.try_wait()? {
                break st;
            }
            if start.elapsed() >= timeout {
                timed_out = true;
                let _ = child.kill();
                break child.wait()?;
            }
            thread::sleep(Duration::from_millis(10));
        };
        let grace_end = Instant::now() + DRAIN_GRACE;
        for _ in 0..2 {
            let left = grace_end.saturating_duration_since(Instant::now());
            if done_rx.recv_timeout(left).is_err() {
                break;
            }
        }
        let stdout = text_of(&out_buf);
        let stderr = text_of(&err_buf);
        Ok(CommandOutput {
            exit_code: if timed_out { None } else { status.code() },
            stdout,
            stderr,
            duration_ms: start.elapsed().as_millis() as u64,
            timed_out,
        })
    }
}

fn key_of(program: &Path, args: &[String]) -> String {
    format!("{} {}", program.display(), args.join(" "))
}

/// Falso para pruebas: respuestas por clave `"{program} {args}"`.
#[derive(Default)]
pub struct FakeRunner {
    responses: Mutex<HashMap<String, Vec<CommandOutput>>>,
    calls: Mutex<Vec<String>>,
}

impl FakeRunner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on(&self, key: &str, out: CommandOutput) -> &Self {
        self.responses
            .lock()
            .unwrap()
            .entry(key.to_string())
            .or_default()
            .push(out);
        self
    }

    pub fn on_ok(&self, key: &str, stdout: &str) -> &Self {
        self.on(key, CommandOutput::ok(stdout))
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl CommandRunner for FakeRunner {
    fn run(
        &self,
        program: &Path,
        args: &[String],
        _timeout: Duration,
    ) -> io::Result<CommandOutput> {
        let key = key_of(program, args);
        self.calls.lock().unwrap().push(key.clone());
        let mut map = self.responses.lock().unwrap();
        match map.get_mut(&key) {
            Some(list) if list.len() > 1 => Ok(list.remove(0)),
            Some(list) if list.len() == 1 => Ok(list[0].clone()),
            _ => Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("FakeRunner: sin respuesta para `{key}`"),
            )),
        }
    }
}

/// Envuelve otro ejecutor y registra cada llamada (también las que fallan).
pub struct LoggingRunner<R: CommandRunner> {
    inner: R,
    sink: Arc<dyn CommandSink>,
    step: Mutex<StepId>,
}

impl<R: CommandRunner> LoggingRunner<R> {
    pub fn new(inner: R, sink: Arc<dyn CommandSink>) -> Self {
        Self {
            inner,
            sink,
            step: Mutex::new(StepId::PreparePc),
        }
    }

    pub fn set_step(&self, step: StepId) {
        *self.step.lock().unwrap() = step;
    }
}

impl<R: CommandRunner> CommandRunner for LoggingRunner<R> {
    fn run(&self, program: &Path, args: &[String], timeout: Duration) -> io::Result<CommandOutput> {
        let started = Instant::now();
        let result = self.inner.run(program, args, timeout);
        let mut rec = CommandRecord {
            ts: crate::session::now_rfc3339(),
            step: *self.step.lock().unwrap(),
            program: program.display().to_string(),
            args: crate::wireless::redact_pair_args(args),
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            duration_ms: started.elapsed().as_millis() as u64,
            timed_out: false,
        };
        match &result {
            Ok(o) => {
                rec.exit_code = o.exit_code;
                rec.stdout = o.stdout.clone();
                rec.stderr = o.stderr.clone();
                rec.duration_ms = o.duration_ms;
                rec.timed_out = o.timed_out;
            }
            Err(e) => rec.stderr = e.to_string(),
        }
        self.sink.record(&rec);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{CommandRecord, CommandSink, StepId};
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    #[test]
    fn fake_runner_returns_in_order_and_repeats_last() {
        let f = FakeRunner::new();
        f.on_ok("adb devices", "uno");
        f.on_ok("adb devices", "dos");
        let run = || {
            f.run(
                Path::new("adb"),
                &["devices".to_string()],
                Duration::from_secs(1),
            )
            .unwrap()
            .stdout
        };
        assert_eq!(run(), "uno");
        assert_eq!(run(), "dos");
        assert_eq!(run(), "dos");
        assert_eq!(f.calls().len(), 3);
    }

    #[test]
    fn fake_runner_unknown_key_is_not_found() {
        let f = FakeRunner::new();
        let err = f
            .run(
                Path::new("adb"),
                &["nope".to_string()],
                Duration::from_secs(1),
            )
            .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
        assert!(err.to_string().contains("adb nope"));
    }

    #[derive(Default)]
    struct VecSink(Mutex<Vec<CommandRecord>>);
    impl CommandSink for VecSink {
        fn record(&self, rec: &CommandRecord) {
            self.0.lock().unwrap().push(rec.clone());
        }
    }

    #[test]
    fn logging_runner_records_step_and_failures() {
        let f = FakeRunner::new();
        f.on_ok("adb version", "v1");
        let sink = Arc::new(VecSink::default());
        let r = LoggingRunner::new(f, sink.clone());
        r.set_step(StepId::Connect);
        assert!(r
            .run(
                Path::new("adb"),
                &["version".to_string()],
                Duration::from_secs(1)
            )
            .is_ok());
        assert!(r
            .run(
                Path::new("adb"),
                &["otro".to_string()],
                Duration::from_secs(1)
            )
            .is_err());
        let recs = sink.0.lock().unwrap();
        assert_eq!(recs.len(), 2);
        assert!(recs.iter().all(|x| x.step == StepId::Connect));
        assert_eq!(recs[0].stdout, "v1");
        assert_eq!(recs[1].exit_code, None);
        assert!(recs[1].stderr.contains("adb otro"));
    }

    #[test]
    fn pairing_code_is_not_written_to_the_log() {
        let f = FakeRunner::new();
        f.on_ok(
            "adb pair 192.168.1.20:37123 123456",
            "Successfully paired\n",
        );
        let sink = Arc::new(VecSink::default());
        let r = LoggingRunner::new(f, sink.clone());
        r.set_step(StepId::Connect);
        assert!(r
            .run(
                Path::new("adb"),
                &[
                    "pair".to_string(),
                    "192.168.1.20:37123".to_string(),
                    "123456".to_string()
                ],
                Duration::from_secs(1)
            )
            .is_ok());
        let recs = sink.0.lock().unwrap();
        assert_eq!(recs[0].args, vec!["pair", "192.168.1.20:37123", "******"]);
        assert!(!recs[0].args.iter().any(|a| a == "123456"));
        assert!(!format!("{recs:?}").contains("123456"));
    }

    #[test]
    fn real_runner_times_out() {
        #[cfg(unix)]
        let (prog, args) = ("sleep", vec!["5".to_string()]);
        #[cfg(windows)]
        let (prog, args) = (
            "ping",
            vec!["-n".to_string(), "6".to_string(), "127.0.0.1".to_string()],
        );
        let t = Instant::now();
        let out = RealRunner
            .run(Path::new(prog), &args, Duration::from_millis(200))
            .unwrap();
        assert!(out.timed_out);
        assert!(t.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn grandchild_holding_pipes_does_not_block_after_exit() {
        let args = vec!["-c".to_string(), "sleep 5 & echo hi".to_string()];
        let t = Instant::now();
        let out = RealRunner
            .run(Path::new("sh"), &args, Duration::from_secs(3))
            .unwrap();
        assert!(!out.timed_out);
        assert!(out.stdout.contains("hi"));
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    #[cfg(unix)]
    #[test]
    fn grandchild_holding_pipes_does_not_block_timeout() {
        let args = vec!["-c".to_string(), "sleep 5 & wait".to_string()];
        let t = Instant::now();
        let out = RealRunner
            .run(Path::new("sh"), &args, Duration::from_millis(200))
            .unwrap();
        assert!(out.timed_out);
        assert!(t.elapsed() < Duration::from_secs(2));
    }
}
