#![cfg(unix)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "chief-daemon-smoke-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A spawned daemon that cannot outlive its test.
///
/// Dropping a [`Child`] does *not* stop the process. Without this guard, any
/// panic after the spawn (a startup line that never comes, a daemon that
/// ignores SIGTERM, a failed assertion) would leave a daemon running on the
/// machine. Rust runs `Drop` while a panic unwinds, so the cleanup lives
/// there.
///
/// The guard only cleans up; it never judges. A test still reads the daemon's
/// own exit status, and once that has been collected `try_wait` returns it
/// again, so `Drop` sends nothing.
struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            // Errors are ignored: panicking during an unwind would abort.
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// The daemon's standard error, read on its own thread so the daemon never
/// blocks on a full pipe and the test can wait for a line with a deadline.
///
/// Neither test picks a port. Reserving one (bind to 0, read the number, drop
/// the listener) leaves a window in which another process can take it before
/// the daemon binds. Instead the config says `port = 0` and the daemon reports
/// what it bound.
struct Stderr {
    lines: Receiver<String>,
    seen: String,
}

impl Stderr {
    fn new(pipe: ChildStderr) -> Self {
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            lines,
            seen: String::new(),
        }
    }

    /// Wait for the `<listener> listening on <address>` startup line.
    fn listening_address(&mut self, child: &mut Child, listener: &str) -> SocketAddr {
        let prefix = format!("{listener} listening on ");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let found = self
                .seen
                .lines()
                .find_map(|line| line.strip_prefix(&prefix));
            if let Some(address) = found {
                return address.parse().unwrap();
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(remaining) {
                Ok(line) => {
                    self.seen.push_str(&line);
                    self.seen.push('\n');
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let status = wait_for_exit(child);
                    panic!("daemon exited before binding ({status}): {}", self.seen);
                }
                Err(RecvTimeoutError::Timeout) => {
                    panic!("daemon did not bind in time: {}", self.seen)
                }
            }
        }
    }

    /// Everything the daemon wrote. Call only after it has exited.
    fn finish(mut self) -> String {
        for line in self.lines.iter() {
            self.seen.push_str(&line);
            self.seen.push('\n');
        }
        self.seen
    }
}

fn http_config(address: SocketAddr) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream
        .write_all(b"GET /api/config HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

fn wait_for_exit(child: &mut Child) -> std::process::ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < deadline, "daemon did not stop in time");
        thread::sleep(Duration::from_millis(20));
    }
}

fn write_config(home: &Path, port: u16, smart_home_port: u16) -> PathBuf {
    fs::create_dir(home.join("run")).unwrap();
    fs::create_dir(home.join("keys")).unwrap();
    let public_key = coding_adventures_ed25519::generate_keypair(&[7; 32]).0;
    fs::write(home.join("keys/production.pub"), public_key).unwrap();
    let config = format!(
        r#"
[orchestrator]
bind = "127.0.0.1"
port = {port}
packages_dir = "~/agents"
state_dir = "~/state"
credential_path = "~/run/operator.credential"

[smart_home]
bind = "127.0.0.1"
port = {smart_home_port}
instance_name = "Chief Smart Home"

[keyring]
trusted_keys = [
  {{ id = "prod-001", path = "~/keys/production.pub", type = "production" }},
]

[hosts.defaults]
restart_policy = "on-failure"
health_check_interval = 20
executable = "~/bin/chief-of-staff-host"
bootstrap_timeout = 1000
graceful_stop_timeout = 1000

[vault]
storage_path = "~/vault"
default_lease_ttl = 30
container = true

[privilege]
tier_1_auto_approve_timeout = 5
biometric_timeout = 30
hardware_key_timeout = 60

[data_plane]
channel_keys = []
ollama_models = [
  {{ model = "qwen2.5:0.5b", endpoint = "http://127.0.0.1:9", timeout = 1000 }},
]
"#
    );
    let path = home.join("config.toml");
    fs::write(&path, config).unwrap();
    path
}

/// D18S S-I5: the daemon suppressed its own core dumps before holding any
/// key. Read from outside: its core limit is zero, soft and hard, and (seen
/// by a non-root test) its /proc entries belong to root, so no process of
/// the same user can read its memory.
#[cfg(target_os = "linux")]
fn the_running_daemon_cannot_dump_core(pid: u32) {
    let limits = std::fs::read_to_string(format!("/proc/{pid}/limits")).unwrap();
    let core = limits
        .lines()
        .find(|line| line.starts_with("Max core file size"))
        .expect("a core limit line");
    let values: Vec<&str> = core.split_whitespace().skip(4).take(2).collect();
    assert_eq!(values, ["0", "0"], "{core}");
    // SAFETY: geteuid cannot fail.
    if unsafe { libc::geteuid() } != 0 {
        use std::os::unix::fs::MetadataExt;
        let owner = std::fs::metadata(format!("/proc/{pid}/mem")).unwrap().uid();
        assert_eq!(owner, 0, "the daemon must not be dumpable");
    }
}

#[test]
fn daemon_provisions_without_network_probe_binds_and_stops_on_sigterm() {
    let directory = TestDir::new();
    let config = write_config(&directory.0, 0, 0);
    let mut daemon = Daemon(
        Command::new(env!("CARGO_BIN_EXE_chief-of-staff-daemon"))
            .arg(config)
            .env("HOME", &directory.0)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let child = &mut daemon.0;

    let mut stderr = Stderr::new(child.stderr.take().unwrap());
    let chief = stderr.listening_address(child, "chief daemon");
    let smart_home = stderr.listening_address(child, "chief smart-home HTTP");
    assert_ne!(chief.port(), 0, "the report must name the bound port");
    assert_ne!(smart_home.port(), 0, "the report must name the bound port");
    let response = http_config(smart_home);
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains("Chief Smart Home"), "{response}");
    assert!(
        TcpListener::bind(chief).is_err(),
        "Chief listener was not bound"
    );
    #[cfg(target_os = "linux")]
    the_running_daemon_cannot_dump_core(child.id());
    // SAFETY: `child.id()` is the live subprocess created above, and SIGTERM is
    // installed by that subprocess's process-shutdown listener.
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGTERM) }, 0);
    let status = wait_for_exit(child);
    let stderr = stderr.finish();
    assert!(status.success(), "daemon failed ({status}): {stderr}");
    assert!(directory.0.join("run/operator.credential").is_file());
    assert!(directory.0.join("state").is_dir());
}

#[test]
fn smart_home_bind_failure_releases_the_chief_listener() {
    let directory = TestDir::new();
    // Held for the whole test, so the daemon's bind of it must fail.
    let occupied_smart_home = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let smart_home_port = occupied_smart_home.local_addr().unwrap().port();
    let config = write_config(&directory.0, 0, smart_home_port);
    let mut daemon = Daemon(
        Command::new(env!("CARGO_BIN_EXE_chief-of-staff-daemon"))
            .arg(config)
            .env("HOME", &directory.0)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let child = &mut daemon.0;

    let mut stderr = Stderr::new(child.stderr.take().unwrap());
    let chief = stderr.listening_address(child, "chief daemon");
    let status = wait_for_exit(child);
    let stderr = stderr.finish();
    assert!(!status.success(), "daemon unexpectedly succeeded: {stderr}");
    assert!(
        stderr.contains("smart-home HTTP listener failed"),
        "{stderr}"
    );
    TcpListener::bind(chief).unwrap();
}
