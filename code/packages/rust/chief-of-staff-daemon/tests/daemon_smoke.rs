#![cfg(unix)]

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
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

fn wait_for_http_config(child: &mut Child, port: u16) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            stream
                .write_all(
                    b"GET /api/config HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            return response;
        }
        if let Some(status) = child.try_wait().unwrap() {
            let mut stderr = String::new();
            child
                .stderr
                .as_mut()
                .unwrap()
                .read_to_string(&mut stderr)
                .unwrap();
            panic!("daemon exited before binding ({status}): {stderr}");
        }
        assert!(Instant::now() < deadline, "daemon did not bind in time");
        thread::sleep(Duration::from_millis(20));
    }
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
    let chief_reservation = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let smart_home_reservation = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = chief_reservation.local_addr().unwrap().port();
    let smart_home_port = smart_home_reservation.local_addr().unwrap().port();
    drop(chief_reservation);
    drop(smart_home_reservation);
    let config = write_config(&directory.0, port, smart_home_port);
    let mut child = Command::new(env!("CARGO_BIN_EXE_chief-of-staff-daemon"))
        .arg(config)
        .env("HOME", &directory.0)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let response = wait_for_http_config(&mut child, smart_home_port);
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains("Chief Smart Home"), "{response}");
    assert!(
        TcpListener::bind(("127.0.0.1", port)).is_err(),
        "Chief listener was not bound"
    );
    #[cfg(target_os = "linux")]
    the_running_daemon_cannot_dump_core(child.id());
    // SAFETY: `child.id()` is the live subprocess created above, and SIGTERM is
    // installed by that subprocess's process-shutdown listener.
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGTERM) }, 0);
    let status = wait_for_exit(&mut child);
    let mut stderr = String::new();
    child
        .stderr
        .as_mut()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(status.success(), "daemon failed ({status}): {stderr}");
    assert!(directory.0.join("run/operator.credential").is_file());
    assert!(directory.0.join("state").is_dir());
}

/// Kills and reaps a daemon even when an assertion fails first.
struct Daemon(Child);

impl Daemon {
    fn spawn(home: &Path, config: &Path) -> Self {
        Self(
            Command::new(env!("CARGO_BIN_EXE_chief-of-staff-daemon"))
                .arg(config)
                .env("HOME", home)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        )
    }

    fn stderr(&mut self) -> String {
        let mut stderr = String::new();
        self.0
            .stderr
            .as_mut()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        stderr
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// #23004: one daemon per state directory. The second daemon here has its own
/// ports, so nothing but the state directory's lock can stop it. The first is
/// then killed outright, as in a crash, and its successor starts.
#[test]
fn a_second_daemon_on_one_state_directory_is_refused_until_the_first_is_gone() {
    let directory = TestDir::new();
    let reservations: Vec<TcpListener> = (0..4)
        .map(|_| TcpListener::bind(("127.0.0.1", 0)).unwrap())
        .collect();
    let ports: Vec<u16> = reservations
        .iter()
        .map(|listener| listener.local_addr().unwrap().port())
        .collect();
    drop(reservations);
    let first_config = write_config(&directory.0, ports[0], ports[1]);
    let second_config = directory.0.join("second.toml");
    let text = fs::read_to_string(&first_config)
        .unwrap()
        .replace(
            &format!("port = {}\n", ports[0]),
            &format!("port = {}\n", ports[2]),
        )
        .replace(
            &format!("port = {}\n", ports[1]),
            &format!("port = {}\n", ports[3]),
        );
    fs::write(&second_config, text).unwrap();

    let mut first = Daemon::spawn(&directory.0, &first_config);
    wait_for_http_config(&mut first.0, ports[1]);

    let mut second = Daemon::spawn(&directory.0, &second_config);
    let status = wait_for_exit(&mut second.0);
    let stderr = second.stderr();
    assert!(!status.success(), "second daemon succeeded: {stderr}");
    assert!(
        stderr.contains("another daemon already holds the state directory"),
        "{stderr}"
    );
    let state = directory.0.join("state");
    assert!(stderr.contains(state.to_str().unwrap()), "{stderr}");
    assert!(
        first.0.try_wait().unwrap().is_none(),
        "the first daemon stopped"
    );

    first.0.kill().unwrap();
    first.0.wait().unwrap();
    assert!(state.join("daemon.lock").is_file(), "the lock file stays");
    let mut successor = Daemon::spawn(&directory.0, &second_config);
    let response = wait_for_http_config(&mut successor.0, ports[3]);
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
}

#[test]
fn smart_home_bind_failure_releases_the_chief_listener() {
    let directory = TestDir::new();
    let chief_reservation = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let occupied_smart_home = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let chief_port = chief_reservation.local_addr().unwrap().port();
    let smart_home_port = occupied_smart_home.local_addr().unwrap().port();
    drop(chief_reservation);
    let config = write_config(&directory.0, chief_port, smart_home_port);
    let mut child = Command::new(env!("CARGO_BIN_EXE_chief-of-staff-daemon"))
        .arg(config)
        .env("HOME", &directory.0)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let status = wait_for_exit(&mut child);
    let mut stderr = String::new();
    child
        .stderr
        .as_mut()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(!status.success(), "daemon unexpectedly succeeded: {stderr}");
    assert!(
        stderr.contains("smart-home HTTP listener failed"),
        "{stderr}"
    );
    TcpListener::bind(("127.0.0.1", chief_port)).unwrap();
}
