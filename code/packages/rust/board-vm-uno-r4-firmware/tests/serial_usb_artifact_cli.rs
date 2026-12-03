#![cfg(unix)]

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CLI: &str = env!("CARGO_BIN_EXE_uno-r4-wifi-serialusb-artifact");
const CHILD_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CAPTURE_BYTES: usize = 16 * 1024;
const SIGKILL: i32 = 9;

static NEXT_SANDBOX_ID: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

struct OwnedSandbox {
    root: PathBuf,
    bin: PathBuf,
    log: PathBuf,
    rustc: PathBuf,
}

impl OwnedSandbox {
    fn new() -> Self {
        let root = create_atomic_temp_dir();
        let bin = root.join("bin");
        fs::create_dir(&bin).expect("create owned PATH directory");
        let log = root.join("tool-invocations.log");
        let rustc = bin.join("rustc");

        write_executable(
            &bin.join("rustup"),
            r#"#!/bin/sh
printf 'rustup:%s\n' "$*" >> "$BVMS00C_TOOL_LOG"
if [ "$#" -eq 4 ] && [ "$1" = "which" ] && [ "$2" = "--toolchain" ] && [ "$3" = "stable" ] && [ "$4" = "rustc" ]; then
  printf '%s\n' "$BVMS00C_RUSTC_STUB"
  exit 0
fi
exit 93
"#,
        );
        write_executable(
            &rustc,
            r#"#!/bin/sh
printf 'rustc:%s\n' "$*" >> "$BVMS00C_TOOL_LOG"
if [ "$#" -eq 1 ] && [ "$1" = "-vV" ]; then
  printf 'rustc 1.100.0\nhost: x86_64-unknown-linux-gnu\nrelease: 1.100.0\n'
  exit 0
fi
exit 93
"#,
        );

        Self {
            root,
            bin,
            log,
            rustc,
        }
    }

    fn invoke(&self, label: &str, args: &[&str]) -> Output {
        let stdout_path = self.root.join(format!("{label}.stdout"));
        let stderr_path = self.root.join(format!("{label}.stderr"));
        let stdout = fs::File::create(&stdout_path).expect("create owned stdout capture");
        let stderr = fs::File::create(&stderr_path).expect("create owned stderr capture");
        let mut command = Command::new(CLI);
        command
            .args(args)
            .current_dir(&self.root)
            .env_clear()
            .env("PATH", &self.bin)
            .env("BVMS00C_TOOL_LOG", &self.log)
            .env("BVMS00C_RUSTC_STUB", &self.rustc)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        if let Some(profile) = isolated_child_profile(label) {
            command.env("LLVM_PROFILE_FILE", profile);
        }
        command.process_group(0);

        let child = command.spawn().expect("start the built CLI binary");
        wait_for_child(child, &stdout_path, &stderr_path, label)
    }

    fn assert_only_owned_resolver_calls(&self) {
        let log = fs::read_to_string(&self.log).expect("read owned stub log");
        assert_eq!(
            log.lines().collect::<Vec<_>>(),
            ["rustup:which --toolchain stable rustc", "rustc:-vV",],
            "only the read-only resolver stubs may run"
        );
    }

    fn assert_no_unexpected_files(&self, label: &str) {
        let mut root_entries: Vec<_> = fs::read_dir(&self.root)
            .expect("list owned sandbox")
            .map(|entry| entry.unwrap().file_name())
            .collect();
        root_entries.sort();
        let mut expected_root_entries = vec![
            OsString::from("bin"),
            OsString::from(format!("{label}.stderr")),
            OsString::from(format!("{label}.stdout")),
            OsString::from("tool-invocations.log"),
        ];
        expected_root_entries.sort();
        assert_eq!(root_entries, expected_root_entries);

        let mut bin_entries: Vec<_> = fs::read_dir(&self.bin)
            .expect("list isolated PATH")
            .map(|entry| entry.unwrap().file_name())
            .collect();
        bin_entries.sort();
        assert_eq!(bin_entries, ["rustc", "rustup"].map(OsString::from));
    }
}

impl Drop for OwnedSandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn create_atomic_temp_dir() -> PathBuf {
    for _ in 0..100 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after Unix epoch")
            .as_nanos();
        let serial = NEXT_SANDBOX_ID.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!(
            "bvms00c-uno-cli-{}-{nanos}-{serial}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create owned temp directory: {error}"),
        }
    }
    panic!("could not allocate a unique owned temp directory");
}

fn write_executable(path: &Path, contents: &str) {
    fs::write(path, contents).expect("write owned logging stub");
    let mut permissions = fs::metadata(path)
        .expect("read owned stub metadata")
        .permissions();
    permissions.set_mode(0o700);
    fs::set_permissions(path, permissions).expect("make owned stub executable");
}

fn isolated_child_profile(label: &str) -> Option<PathBuf> {
    let parent_profile = PathBuf::from(env::var_os("LLVM_PROFILE_FILE")?);
    let parent = parent_profile.parent().unwrap_or_else(|| Path::new("."));
    let name = parent_profile
        .file_name()
        .unwrap_or_else(|| OsStr::new("profile.profraw"))
        .to_string_lossy();
    let child_name = if name.contains("%p") {
        name.replace("%p", &format!("cli-{label}-%p"))
    } else {
        format!("{name}-cli-{label}-%p.profraw")
    };
    Some(parent.join(child_name))
}

fn wait_for_child(mut child: Child, stdout_path: &Path, stderr_path: &Path, label: &str) -> Output {
    let deadline = Instant::now() + CHILD_TIMEOUT;
    loop {
        if let Some(status) = child.try_wait().expect("poll bounded CLI child") {
            return Output {
                status,
                stdout: read_bounded_capture(stdout_path),
                stderr: read_bounded_capture(stderr_path),
            };
        }
        if Instant::now() >= deadline {
            // The child is started in its own process group. Kill its stubs as
            // well as the CLI if a regression leaves a subprocess waiting.
            terminate_process_group(child.id());
            let _ = child.kill();
            let status = child.wait().expect("reap timed-out CLI child");
            let stdout = read_bounded_capture(stdout_path);
            let stderr = read_bounded_capture(stderr_path);
            panic!(
                "CLI {label} exceeded {CHILD_TIMEOUT:?}; status={}, stdout={:?}, stderr={:?}",
                status,
                String::from_utf8_lossy(&stdout),
                String::from_utf8_lossy(&stderr)
            );
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn terminate_process_group(child_id: u32) {
    let process_group = -(child_id as i32);
    unsafe {
        let _ = kill(process_group, SIGKILL);
    }
}

fn read_bounded_capture(path: &Path) -> Vec<u8> {
    let file = fs::File::open(path).expect("open owned child output capture");
    let mut limited = file.take((MAX_CAPTURE_BYTES + 1) as u64);
    let mut bytes = Vec::new();
    limited
        .read_to_end(&mut bytes)
        .expect("read bounded child output capture");
    assert!(
        bytes.len() <= MAX_CAPTURE_BYTES,
        "child output exceeded {MAX_CAPTURE_BYTES} bytes"
    );
    bytes
}

#[test]
fn help_and_invalid_arguments_only_run_owned_resolver_stubs() {
    let help_sandbox = OwnedSandbox::new();
    let help = help_sandbox.invoke("help", &["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("usage:"));
    assert!(help.stderr.is_empty());
    help_sandbox.assert_only_owned_resolver_calls();
    help_sandbox.assert_no_unexpected_files("help");

    let invalid_sandbox = OwnedSandbox::new();
    let invalid = invalid_sandbox.invoke("invalid", &["--not-a-real-option"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("unknown option"));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("usage:"));
    invalid_sandbox.assert_only_owned_resolver_calls();
    invalid_sandbox.assert_no_unexpected_files("invalid");
}

#[test]
fn print_only_plans_commands_without_running_tools_or_uploading() {
    let sandbox = OwnedSandbox::new();
    let core = sandbox.root.join("offline-core");
    let objcopy = sandbox.bin.join("unused-objcopy");
    let arduino_cli = sandbox.bin.join("unused-arduino-cli");
    let arm_tools = sandbox.bin.to_string_lossy().into_owned();
    let args = [
        "--print-only".to_string(),
        "--core".to_string(),
        core.to_string_lossy().into_owned(),
        "--rustc".to_string(),
        sandbox.rustc.to_string_lossy().into_owned(),
        "--arm-toolchain-bin".to_string(),
        arm_tools,
        "--objcopy".to_string(),
        objcopy.to_string_lossy().into_owned(),
        "--arduino-cli".to_string(),
        arduino_cli.to_string_lossy().into_owned(),
        "--smoke".to_string(),
        "--port".to_string(),
        "sentinel-not-a-real-port".to_string(),
    ];
    let arg_refs: Vec<_> = args.iter().map(String::as_str).collect();

    let output = sandbox.invoke("print-only", &arg_refs);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("rustup run stable cargo build"), "{stdout}");
    assert!(stdout.contains("unused-objcopy -O binary"));
    assert!(stdout.contains("+ cargo run -p board-vm-cli"));
    assert!(!stdout.contains("touch-arduino-bootloader"));
    assert!(output.stderr.is_empty());
    sandbox.assert_only_owned_resolver_calls();
    sandbox.assert_no_unexpected_files("print-only");
}

#[test]
fn direct_exit_does_not_wait_for_a_short_lived_descendant() {
    let sandbox = OwnedSandbox::new();
    let stdout_path = sandbox.root.join("holder.stdout");
    let stderr_path = sandbox.root.join("holder.stderr");
    let release_path = sandbox.root.join("release-descendant");
    let observed_path = sandbox.root.join("descendant-observed-release");
    let expired_path = sandbox.root.join("descendant-expired");
    let stdout = fs::File::create(&stdout_path).unwrap();
    let stderr = fs::File::create(&stderr_path).unwrap();
    let mut command = Command::new("/bin/sh");
    command
        .args([
            "-c",
            r#"(
  i=0
  while [ "$i" -lt 200 ]; do
    if [ -e "$BVMS00C_RELEASE_DESCENDANT" ]; then
      : > "$BVMS00C_DESCENDANT_OBSERVED"
      exit 0
    fi
    /bin/sleep 0.01
    i=$((i + 1))
  done
  : > "$BVMS00C_DESCENDANT_EXPIRED"
) &
exit 0"#,
        ])
        .current_dir(&sandbox.root)
        .env_clear()
        .env("BVMS00C_RELEASE_DESCENDANT", &release_path)
        .env("BVMS00C_DESCENDANT_OBSERVED", &observed_path)
        .env("BVMS00C_DESCENDANT_EXPIRED", &expired_path)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));
    command.process_group(0);
    let child = command.spawn().unwrap();

    let start = Instant::now();
    let output = wait_for_child(child, &stdout_path, &stderr_path, "holder");

    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    fs::write(&release_path, []).unwrap();

    let completion_deadline = Instant::now() + Duration::from_secs(3);
    while !observed_path.exists() && !expired_path.exists() {
        assert!(
            Instant::now() < completion_deadline,
            "descendant did not finish"
        );
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        observed_path.exists(),
        "descendant timed out before the parent released it"
    );
    assert!(!expired_path.exists());
    assert!(start.elapsed() < CHILD_TIMEOUT);
}
