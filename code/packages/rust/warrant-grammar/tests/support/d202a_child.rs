//! Small bounded private-child runner for the D202a generated run_main test.

use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_CAPTURE: usize = 1024 * 1024;
const CHILD_LIMIT: Duration = Duration::from_secs(30);
const CLEANUP_LIMIT: Duration = Duration::from_secs(5);
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

pub struct Scratch {
    pub root: PathBuf,
    pub src: PathBuf,
    pub manifest: PathBuf,
}

impl Scratch {
    pub fn new(subject: &[u8]) -> Self {
        let base = fs::canonicalize(std::env::temp_dir())
            .expect("canonicalize trusted temporary directory");
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_nanos();
        for _ in 0..100 {
            let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let root = base.join(format!("vos-d202a-{}-{nanos}-{serial}", std::process::id()));
            match fs::create_dir(&root) {
                Ok(()) => {
                    let src = root.join("src");
                    let evidence = root.join("evidence");
                    fs::create_dir(&src).expect("create private source directory");
                    fs::create_dir(&evidence).expect("create private evidence directory");
                    fs::write(src.join("lib.rs"), subject)
                        .expect("write exact compiled subject bytes");
                    let manifest = evidence.join("test-manifest.json");
                    assert!(!manifest.exists(), "private output starts absent");
                    return Self {
                        root,
                        src,
                        manifest,
                    };
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create private scratch directory: {error}"),
            }
        }
        panic!("could not allocate a fresh D202a scratch directory")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub struct Captured {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub elapsed: Duration,
}

struct ChildKillOnDrop(Child);

impl Drop for ChildKillOnDrop {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
    }
}

struct StreamResult {
    bytes: Vec<u8>,
    exceeded: bool,
    read_error: Option<String>,
}

struct Drain {
    result: mpsc::Receiver<StreamResult>,
    join: thread::JoinHandle<()>,
}

fn drain<R: Read + Send + 'static>(
    mut reader: R,
    exceeded: Arc<AtomicBool>,
    read_failed: Arc<AtomicBool>,
) -> Drain {
    let (tx, result) = mpsc::channel();
    let join = thread::spawn(move || {
        let mut bytes = Vec::with_capacity(64 * 1024);
        let mut chunk = [0u8; 8192];
        let mut over_limit = false;
        let mut read_error = None;
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    let keep = MAX_CAPTURE.saturating_sub(bytes.len()).min(read);
                    bytes.extend_from_slice(&chunk[..keep]);
                    if keep < read {
                        over_limit = true;
                        exceeded.store(true, Ordering::Release);
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => {
                    read_failed.store(true, Ordering::Release);
                    read_error = Some(error.to_string());
                    break;
                }
            }
        }
        let _ = tx.send(StreamResult {
            bytes,
            exceeded: over_limit,
            read_error,
        });
    });
    Drain { result, join }
}

type Joined = Result<StreamResult, String>;

fn reap_readers(stdout: Drain, stderr: Drain) -> mpsc::Receiver<(Joined, Joined)> {
    let (ack_tx, ack_rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let out = stdout
            .join
            .join()
            .map_err(|_| "stdout reader panicked".to_string())
            .and_then(|()| {
                stdout
                    .result
                    .recv()
                    .map_err(|_| "stdout result channel closed".to_string())
            });
        let err = stderr
            .join
            .join()
            .map_err(|_| "stderr reader panicked".to_string())
            .and_then(|()| {
                stderr
                    .result
                    .recv()
                    .map_err(|_| "stderr result channel closed".to_string())
            });
        let _ = ack_tx.send((out, err));
    });
    ack_rx
}

fn terminate_bounded(child: &mut Child, deadline: Instant) {
    let _ = child.kill();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) | Err(_) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(2));
            }
            Ok(None) | Err(_) => panic!("D202a child could not be reaped within cleanup bound"),
        }
    }
}

pub fn run(executable: &Path, source: &Path, manifest: &Path, marker: &str) -> Captured {
    let started = Instant::now();
    let child = Command::new(executable)
        .current_dir(source.parent().expect("source parent"))
        .env(marker, "1")
        .env("D202A_RUN_MAIN_SRC", source)
        .env("RUST_TEST_NOCAPTURE", "1")
        .env("RUST_TEST_THREADS", "1")
        .env("WARRANT_EVIDENCE_OUT", manifest)
        .env_remove("WARRANT_EVIDENCE_FAULT")
        .env_remove("WARRANT_EVIDENCE_FILTER")
        .env_remove("WARRANT_EVIDENCE_ATTACK")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn generated run_main child");
    let mut child = ChildKillOnDrop(child);
    let stdout = child.0.stdout.take().expect("child stdout pipe");
    let stderr = child.0.stderr.take().expect("child stderr pipe");
    let over = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(AtomicBool::new(false));
    let stdout = drain(stdout, Arc::clone(&over), Arc::clone(&failed));
    let stderr = drain(stderr, Arc::clone(&over), Arc::clone(&failed));
    let ack = reap_readers(stdout, stderr);
    let deadline = started + CHILD_LIMIT;
    let (status, cleanup_deadline, mut failure) = loop {
        if over.load(Ordering::Acquire) {
            let cleanup = Instant::now() + CLEANUP_LIMIT;
            terminate_bounded(&mut child.0, cleanup);
            break (
                child.0.try_wait().expect("reaped status").expect("status"),
                cleanup,
                Some("output cap exceeded"),
            );
        }
        if failed.load(Ordering::Acquire) {
            let cleanup = Instant::now() + CLEANUP_LIMIT;
            terminate_bounded(&mut child.0, cleanup);
            break (
                child.0.try_wait().expect("reaped status").expect("status"),
                cleanup,
                Some("stream read failed"),
            );
        }
        if Instant::now() >= deadline {
            let cleanup = Instant::now() + CLEANUP_LIMIT;
            terminate_bounded(&mut child.0, cleanup);
            break (
                child.0.try_wait().expect("reaped status").expect("status"),
                cleanup,
                Some("child deadline expired"),
            );
        }
        match child.0.try_wait() {
            Ok(Some(status)) => break (status, deadline, None),
            Ok(None) => thread::sleep(Duration::from_millis(2)),
            Err(_) => {
                let cleanup = Instant::now() + CLEANUP_LIMIT;
                terminate_bounded(&mut child.0, cleanup);
                break (
                    child
                        .0
                        .try_wait()
                        .expect("reaped after poll error")
                        .expect("status"),
                    cleanup,
                    Some("child polling failed"),
                );
            }
        }
    };
    let joined = ack
        .recv_timeout(cleanup_deadline.saturating_duration_since(Instant::now()))
        .expect("reader reaper did not acknowledge both joins");
    let stdout = joined.0.expect("stdout reader join and result");
    let stderr = joined.1.expect("stderr reader join and result");
    if stdout.exceeded || stderr.exceeded {
        failure.get_or_insert("output cap exceeded");
    }
    if stdout.read_error.is_some() || stderr.read_error.is_some() {
        failure.get_or_insert("stream read failed");
    }
    assert!(
        failure.is_none(),
        "D202a bounded child refused: {failure:?}"
    );
    let elapsed = started.elapsed();
    assert!(
        elapsed <= CHILD_LIMIT,
        "healthy child/capture decision exceeded deadline"
    );
    Captured {
        status,
        stdout: stdout.bytes,
        stderr: stderr.bytes,
        elapsed,
    }
}
