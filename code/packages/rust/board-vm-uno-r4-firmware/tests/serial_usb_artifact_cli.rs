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
use std::sync::{Mutex, Once, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use board_vm_uno_r4_firmware::image_layout::sample::Sample;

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
    tools: PathBuf,
    log: PathBuf,
    rustc: PathBuf,
    target_dir: PathBuf,
    objcopy: PathBuf,
    arduino_cli: PathBuf,
}

impl OwnedSandbox {
    fn new() -> Self {
        assess_cli_once();
        let root = create_atomic_temp_dir();
        let bin = root.join("bin");
        fs::create_dir(&bin).expect("create owned PATH directory");
        let tools = root.join("tools");
        fs::create_dir(&tools).expect("create owned explicit-tool directory");
        let log = root.join("tool-invocations.log");
        let rustc = bin.join("rustc");
        let target_dir = root.join("owned-target");
        let objcopy = tools.join("llvm-objcopy");
        let arduino_cli = tools.join("arduino-cli");
        let path_objcopy = bin.join("llvm-objcopy");

        install_stub(
            "rustup",
            &bin.join("rustup"),
            r#"#!/bin/sh
record() {
  tool=$1
  shift
  printf '%s\t%s' "$tool" "$#" >> "$BVMS00C_TOOL_LOG"
  for argument do
    printf '\t%s' "$argument" >> "$BVMS00C_TOOL_LOG"
  done
  printf '\n' >> "$BVMS00C_TOOL_LOG"
}
record rustup "$@"
if [ "$#" -eq 4 ] && [ "$1" = "which" ] && [ "$2" = "--toolchain" ] && [ "$3" = "stable" ] && [ "$4" = "rustc" ]; then
  printf '%s\n' "$BVMS00C_RUSTC_STUB"
  exit 0
fi
if [ "$BVMS00C_CHILD_MODE" != "execute" ]; then
  exit 93
fi
if [ "$#" -eq 11 ] && [ "$1" = "run" ] && [ "$2" = "stable" ] && [ "$3" = "cargo" ] && [ "$4" = "build" ] && [ "$5" = "--target" ] && [ "$6" = "thumbv7em-none-eabihf" ] && [ "$7" = "-p" ] && [ "$8" = "board-vm-uno-r4-firmware" ] && [ "$9" = "--bin" ] && [ "${10}" = "uno-r4-wifi-serialusb-server" ] && [ "${11}" = "--release" ]; then
  printf 'STAGE:build\n'
  if [ "$BVMS00C_FAIL_STAGE" = "build" ]; then
    exit 41
  fi
  exit 0
fi
exit 93
"#,
        );
        install_stub(
            "rustc",
            &rustc,
            r#"#!/bin/sh
record() {
  tool=$1
  shift
  printf '%s\t%s' "$tool" "$#" >> "$BVMS00C_TOOL_LOG"
  for argument do
    printf '\t%s' "$argument" >> "$BVMS00C_TOOL_LOG"
  done
  printf '\n' >> "$BVMS00C_TOOL_LOG"
}
record rustc "$@"
if [ "$#" -eq 1 ] && [ "$1" = "-vV" ]; then
  printf 'rustc 1.100.0\nhost: x86_64-unknown-linux-gnu\nrelease: 1.100.0\n'
  exit 0
fi
exit 93
"#,
        );
        install_stub(
            "cargo",
            &bin.join("cargo"),
            r#"#!/bin/sh
record() {
  tool=$1
  shift
  printf '%s\t%s' "$tool" "$#" >> "$BVMS00C_TOOL_LOG"
  for argument do
    printf '\t%s' "$argument" >> "$BVMS00C_TOOL_LOG"
  done
  printf '\n' >> "$BVMS00C_TOOL_LOG"
}
record cargo "$@"
if [ "$BVMS00C_CHILD_MODE" != "execute" ]; then
  exit 93
fi
if [ "$#" -eq 13 ] && [ "$1" = "run" ] && [ "$2" = "-p" ] && [ "$3" = "board-vm-cli" ] && [ "$4" = "--bin" ] && [ "$5" = "board-vm" ] && [ "$6" = "--" ] && [ "$7" = "smoke" ] && [ "$8" = "--port" ] && [ "$9" = "$BVMS00C_FAKE_PORT" ] && [ "${10}" = "--baud" ] && [ "${11}" = "115200" ] && [ "${12}" = "--timeout-ms" ] && [ "${13}" = "1000" ]; then
  printf 'STAGE:smoke\n'
  if [ "$BVMS00C_FAIL_STAGE" = "smoke" ]; then
    exit 43
  fi
  exit 0
fi
exit 93
"#,
        );
        install_stub(
            "path-objcopy",
            &path_objcopy,
            r#"#!/bin/sh
record() {
  tool=$1
  shift
  printf '%s\t%s' "$tool" "$#" >> "$BVMS00C_TOOL_LOG"
  for argument do
    printf '\t%s' "$argument" >> "$BVMS00C_TOOL_LOG"
  done
  printf '\n' >> "$BVMS00C_TOOL_LOG"
}
record llvm-objcopy "$@"
printf 'STAGE:fallback-objcopy\n'
exit 94
"#,
        );
        install_stub(
            "objcopy",
            &objcopy,
            r#"#!/bin/sh
record() {
  tool=$1
  shift
  printf '%s\t%s' "$tool" "$#" >> "$BVMS00C_TOOL_LOG"
  for argument do
    printf '\t%s' "$argument" >> "$BVMS00C_TOOL_LOG"
  done
  printf '\n' >> "$BVMS00C_TOOL_LOG"
}
record objcopy "$@"
if [ "$BVMS00C_CHILD_MODE" != "execute" ]; then
  exit 93
fi
elf="$BVMS00C_TARGET_DIR/thumbv7em-none-eabihf/release/uno-r4-wifi-serialusb-server"
binfile="$elf.bin"
if [ "$#" -eq 4 ] && [ "$1" = "-O" ] && [ "$2" = "binary" ] && [ "$3" = "$elf" ] && [ "$4" = "$binfile" ]; then
  printf 'STAGE:objcopy\n'
  if [ "$BVMS00C_FAIL_STAGE" = "objcopy" ]; then
    exit 42
  fi
  exit 0
fi
exit 93
"#,
        );
        install_stub(
            "arduino-cli",
            &arduino_cli,
            r#"#!/bin/sh
printf 'arduino-cli\t%s' "$#" >> "$BVMS00C_TOOL_LOG"
for argument do
  printf '\t%s' "$argument" >> "$BVMS00C_TOOL_LOG"
done
printf '\n' >> "$BVMS00C_TOOL_LOG"
printf 'STAGE:forbidden-arduino-cli\n'
exit 93
"#,
        );

        Self {
            root,
            bin,
            tools,
            log,
            rustc,
            target_dir,
            objcopy,
            arduino_cli,
        }
    }

    fn invoke(&self, label: &str, args: &[&str]) -> Output {
        self.invoke_with_scenario(label, args, "readonly", "", "")
    }

    fn invoke_with_scenario(
        &self,
        label: &str,
        args: &[&str],
        child_mode: &str,
        failure_stage: &str,
        fake_port: &str,
    ) -> Output {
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
            .env("BVMS00C_TARGET_DIR", &self.target_dir)
            .env("BVMS00C_CHILD_MODE", child_mode)
            .env("BVMS00C_FAIL_STAGE", failure_stage)
            .env("BVMS00C_FAKE_PORT", fake_port)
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
        let actual = self.invocation_records();
        assert_eq!(
            actual,
            vec![
                invocation_record("rustup", &["which", "--toolchain", "stable", "rustc"]),
                invocation_record("rustc", &["-vV"]),
            ],
            "only the read-only resolver stubs may run"
        );
    }

    fn assert_no_unexpected_files(&self, label: &str) {
        let mut root_entries: Vec<_> = fs::read_dir(&self.root)
            .expect("list owned sandbox")
            .map(|entry| entry.unwrap().file_name())
            .collect();
        // The only thing an orchestration run may find in the target
        // directory is the image the test put there.
        if self.target_dir.exists() {
            let release = self.elf_path().parent().unwrap().to_path_buf();
            let built: Vec<_> = fs::read_dir(release)
                .expect("list the release directory")
                .map(|entry| entry.unwrap().path())
                .collect();
            assert_eq!(built, [self.elf_path()]);
            root_entries.retain(|name| name != "owned-target");
        }
        root_entries.sort();
        let mut expected_root_entries = vec![
            OsString::from("bin"),
            OsString::from("tools"),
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
        assert_eq!(
            bin_entries,
            ["cargo", "llvm-objcopy", "rustc", "rustup"].map(OsString::from)
        );

        let mut tool_entries: Vec<_> = fs::read_dir(&self.tools)
            .expect("list explicit owned tools")
            .map(|entry| entry.unwrap().file_name())
            .collect();
        tool_entries.sort();
        assert_eq!(
            tool_entries,
            ["arduino-cli", "llvm-objcopy"].map(OsString::from)
        );
    }

    fn assert_invocations(&self, expected: &[String], reason: &str) {
        let actual = self.invocation_records();
        assert_eq!(actual, expected, "{reason}");
    }

    fn invocation_records(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .expect("read owned stub log")
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// Stand in for what the faked compiler would have linked.
    fn write_linked_image(&self, sample: Sample) {
        let elf = self.elf_path();
        fs::create_dir_all(elf.parent().unwrap()).expect("create owned target directory");
        fs::write(elf, sample.build()).expect("write the sample image");
    }

    fn elf_path(&self) -> PathBuf {
        self.target_dir
            .join("thumbv7em-none-eabihf/release/uno-r4-wifi-serialusb-server")
    }

    fn invoke_orchestration(
        &self,
        label: &str,
        failure_stage: &str,
        objcopy_path: &Path,
        run_smoke: bool,
    ) -> Output {
        const FAKE_PORT: &str = "sentinel-not-a-real-port";
        let mut args = vec![
            "--rustc".to_string(),
            self.rustc.to_string_lossy().into_owned(),
            "--target-dir".to_string(),
            self.target_dir.to_string_lossy().into_owned(),
            "--objcopy".to_string(),
            objcopy_path.to_string_lossy().into_owned(),
            "--arduino-cli".to_string(),
            self.arduino_cli.to_string_lossy().into_owned(),
        ];
        if run_smoke {
            args.push("--smoke".to_string());
        }
        args.push("--port".to_string());
        args.push(FAKE_PORT.to_string());
        assert!(!args.iter().any(|arg| arg == "--upload"));
        if !self.elf_path().exists() {
            self.write_linked_image(Sample::default());
        }
        let arg_refs: Vec<_> = args.iter().map(String::as_str).collect();
        self.invoke_with_scenario(label, &arg_refs, "execute", failure_stage, FAKE_PORT)
    }

    fn expected_orchestration_invocations(&self, stages: &[&str]) -> Vec<String> {
        const FAKE_PORT: &str = "sentinel-not-a-real-port";
        let elf = self.elf_path();
        let bin = elf.with_extension("bin");
        let mut expected = vec![
            invocation_record("rustup", &["which", "--toolchain", "stable", "rustc"]),
            invocation_record("rustc", &["-vV"]),
        ];
        if stages.contains(&"build") {
            expected.push(invocation_record(
                "rustup",
                &[
                    "run",
                    "stable",
                    "cargo",
                    "build",
                    "--target",
                    "thumbv7em-none-eabihf",
                    "-p",
                    "board-vm-uno-r4-firmware",
                    "--bin",
                    "uno-r4-wifi-serialusb-server",
                    "--release",
                ],
            ));
        }
        if stages.contains(&"objcopy") {
            expected.push(invocation_record(
                "objcopy",
                &["-O", "binary", elf.to_str().unwrap(), bin.to_str().unwrap()],
            ));
        }
        if stages.contains(&"smoke") {
            expected.push(invocation_record(
                "cargo",
                &[
                    "run",
                    "-p",
                    "board-vm-cli",
                    "--bin",
                    "board-vm",
                    "--",
                    "smoke",
                    "--port",
                    FAKE_PORT,
                    "--baud",
                    "115200",
                    "--timeout-ms",
                    "1000",
                ],
            ));
        }
        expected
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

fn invocation_record(tool: &str, args: &[&str]) -> String {
    let mut fields = vec![tool.to_string(), args.len().to_string()];
    fields.extend(args.iter().map(|arg| (*arg).to_string()));
    fields.join("\t")
}

/// # What the time limit on a CLI run measures
///
/// [`CHILD_TIMEOUT`] is there to catch a CLI that hangs. macOS assesses each
/// new executable file the first time it runs, one at a time for the whole
/// machine, at about 0.2 s each; a file already run takes milliseconds. A
/// test that writes fresh scripts and then runs them under a deadline is
/// timing that queue, which any other build on the machine fills: 48 new
/// scripts at once make every one of these runs exceed 5 s.
///
/// So no file is first run under the limit. Each stub is one file per content,
/// kept in the target directory, run once without a limit when it is
/// installed, and linked into each sandbox; the CLI binary is run once too.
/// The stubs differ between sandboxes only by their environment.
///
/// ## Why a stub is never written where it is run from
///
/// Linux refuses to execute a file that any descriptor has open for writing
/// (`ETXTBSY`, "Text file busy"). So a stub is written under a name of its
/// own, synced and closed, and only then renamed into place: the shared name
/// never refers to a file being written, and nothing runs it before the
/// rename. One window is left that no rename closes. A test on another thread
/// that starts a process while the writing descriptor is open hands the child
/// a copy of it until the child's own `exec`. The first run below waits that
/// out; after it, nothing holds the file open for writing again.
///
/// Installing is one thread at a time. Otherwise two tests can both find a
/// stub missing and both write it, and the later rename swaps a file not yet
/// run into place under the first test's run.
static INSTALLING: Mutex<()> = Mutex::new(());

fn install_stub(name: &str, at: &Path, contents: &str) {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bvms00c-stubs");
    fs::create_dir_all(&directory).expect("create the shared stub directory");
    // A test that failed while installing leaves nothing half done: the
    // shared name only ever holds a whole file.
    let _one_at_a_time = INSTALLING.lock().unwrap_or_else(PoisonError::into_inner);
    let shared = directory.join(name);
    if fs::read_to_string(&shared).ok().as_deref() != Some(contents) {
        // Written aside and renamed: tests run side by side.
        let aside = directory.join(format!(
            "{name}.{}-{}",
            std::process::id(),
            NEXT_SANDBOX_ID.fetch_add(1, Ordering::Relaxed)
        ));
        write_executable(&aside, contents);
        fs::rename(&aside, &shared).expect("install the shared stub");
    }
    // The stubs refuse this argument; only their first run is wanted.
    let mut first_run = Command::new(&shared);
    first_run
        .arg("assessment-run")
        .env_clear()
        .env("BVMS00C_TOOL_LOG", "/dev/null");
    run_when_not_busy(|| first_run.output()).expect("run the shared stub once");
    std::os::unix::fs::symlink(&shared, at).expect("link the stub into the sandbox");
}

/// Run again, a bounded number of times, while the file is "busy". Any other
/// failure, and a busy file that stays busy, is returned.
fn run_when_not_busy<T>(mut run: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..100 {
        match run() {
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy => {
                thread::sleep(Duration::from_millis(10));
            }
            result => return result,
        }
    }
    run()
}

#[test]
fn a_busy_stub_is_waited_for_and_other_failures_are_not() {
    let busy = || io::Error::from(io::ErrorKind::ExecutableFileBusy);
    let mut runs = 0;
    let recovered = run_when_not_busy(|| {
        runs += 1;
        if runs < 3 {
            Err(busy())
        } else {
            Ok(runs)
        }
    });
    assert_eq!(recovered.expect("recovers"), 3);
    let stuck = run_when_not_busy(|| Err::<(), _>(busy()));
    assert_eq!(
        stuck.expect_err("gives up").kind(),
        io::ErrorKind::ExecutableFileBusy
    );
    let mut runs = 0;
    let other = run_when_not_busy(|| {
        runs += 1;
        Err::<(), _>(io::Error::from(io::ErrorKind::NotFound))
    });
    assert_eq!(
        other.expect_err("not retried").kind(),
        io::ErrorKind::NotFound
    );
    assert_eq!(runs, 1);
}

/// The newly built CLI is a new executable too.
fn assess_cli_once() {
    static CLI_ASSESSED: Once = Once::new();
    CLI_ASSESSED.call_once(|| {
        Command::new(CLI)
            .arg("--help")
            .env_clear()
            .env("PATH", "")
            .output()
            .expect("run the built CLI once");
    });
}

/// Write, make executable, sync and close: the file is complete and no
/// longer open when this returns.
fn write_executable(path: &Path, contents: &str) {
    let mut file = fs::File::create(path).expect("create owned logging stub");
    io::Write::write_all(&mut file, contents.as_bytes()).expect("write owned logging stub");
    file.set_permissions(fs::Permissions::from_mode(0o700))
        .expect("make owned stub executable");
    file.sync_all().expect("sync owned stub");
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
fn missing_port_smoke_refusals_do_not_run_unplanned_commands() {
    let print_sandbox = OwnedSandbox::new();
    let print_args = [
        "--print-only",
        "--smoke",
        "--rustc",
        print_sandbox.rustc.to_str().unwrap(),
        "--target-dir",
        print_sandbox.target_dir.to_str().unwrap(),
        "--objcopy",
        print_sandbox.objcopy.to_str().unwrap(),
        "--arduino-cli",
        print_sandbox.arduino_cli.to_str().unwrap(),
    ];
    let print_result = print_sandbox.invoke("print-only-missing-port", &print_args);
    let print_status = print_result.status.code();
    let print_stdout = String::from_utf8_lossy(&print_result.stdout).into_owned();
    let print_stderr = String::from_utf8_lossy(&print_result.stderr).into_owned();
    let print_records = print_sandbox.invocation_records();
    let expected_resolver_records = vec![
        invocation_record("rustup", &["which", "--toolchain", "stable", "rustc"]),
        invocation_record("rustc", &["-vV"]),
    ];
    let print_refused = print_status == Some(2)
        && print_stderr.contains("--port is required with --smoke")
        && print_stderr.contains("usage:")
        && print_stdout.is_empty()
        && print_records == expected_resolver_records;
    assert!(
        print_refused,
        "print-only missing-port refusal mismatch: status={print_status:?}, records={print_records:?}, stdout={print_stdout:?}, stderr={print_stderr:?}"
    );
    print_sandbox.assert_no_unexpected_files("print-only-missing-port");

    let execute_sandbox = OwnedSandbox::new();
    let execute_args = [
        "--smoke",
        "--rustc",
        execute_sandbox.rustc.to_str().unwrap(),
        "--target-dir",
        execute_sandbox.target_dir.to_str().unwrap(),
        "--objcopy",
        execute_sandbox.objcopy.to_str().unwrap(),
        "--arduino-cli",
        execute_sandbox.arduino_cli.to_str().unwrap(),
    ];
    execute_sandbox.write_linked_image(Sample::default());
    let execute_result = execute_sandbox.invoke_with_scenario(
        "execute-missing-port",
        &execute_args,
        "execute",
        "",
        "sentinel-not-a-real-port",
    );
    let execute_status = execute_result.status.code();
    let execute_stdout = String::from_utf8_lossy(&execute_result.stdout).into_owned();
    let execute_stderr = String::from_utf8_lossy(&execute_result.stderr).into_owned();
    let execute_records = execute_sandbox.invocation_records();
    let expected_execute_records =
        execute_sandbox.expected_orchestration_invocations(&["build", "objcopy"]);
    let execute_refused = execute_records == expected_execute_records
        && execute_status == Some(2)
        && execute_stderr.contains("--port is required with --smoke")
        && execute_stderr.contains("usage:")
        && execute_stdout.contains("STAGE:build")
        && execute_stdout.contains("STAGE:objcopy")
        && !execute_stdout.contains("STAGE:smoke")
        && !execute_stdout.contains("STAGE:forbidden-arduino-cli")
        && !execute_stdout.contains("touch-arduino-bootloader");
    assert!(
        execute_refused,
        "execution missing-port refusal mismatch: status={execute_status:?}, records={execute_records:?}, stdout={execute_stdout:?}, stderr={execute_stderr:?}"
    );
    execute_sandbox.assert_no_unexpected_files("execute-missing-port");
}

#[test]
fn actual_cli_runs_owned_no_upload_stages_and_stops_on_failures() {
    let success_sandbox = OwnedSandbox::new();
    let success =
        success_sandbox.invoke_orchestration("success", "", &success_sandbox.objcopy, true);
    assert!(success.status.success());
    assert!(success.stderr.is_empty());
    let success_stdout = String::from_utf8_lossy(&success.stdout);
    let success_markers = ["STAGE:build", "STAGE:objcopy", "STAGE:smoke"];
    let mut previous_marker = 0;
    for marker in success_markers {
        let marker_at = success_stdout
            .find(marker)
            .unwrap_or_else(|| panic!("missing {marker} stage marker in output: {success_stdout}"));
        assert!(marker_at >= previous_marker, "stage markers out of order");
        previous_marker = marker_at;
    }
    success_sandbox.assert_invocations(
        &success_sandbox.expected_orchestration_invocations(&["build", "objcopy", "smoke"]),
        "successful stages must run once in order",
    );
    success_sandbox.assert_no_unexpected_files("success");

    let build_failure_sandbox = OwnedSandbox::new();
    let build_failure = build_failure_sandbox.invoke_orchestration(
        "build-failure",
        "build",
        &build_failure_sandbox.objcopy,
        true,
    );
    build_failure_sandbox.assert_invocations(
        &build_failure_sandbox.expected_orchestration_invocations(&["build"]),
        "build failure must not start objcopy or smoke",
    );
    assert_eq!(build_failure.status.code(), Some(41));
    assert!(String::from_utf8_lossy(&build_failure.stderr).contains("command exited"));
    let build_stdout = String::from_utf8_lossy(&build_failure.stdout);
    assert!(build_stdout.contains("STAGE:build"));
    assert!(!build_stdout.contains("STAGE:objcopy"));
    assert!(!build_stdout.contains("STAGE:smoke"));
    build_failure_sandbox.assert_no_unexpected_files("build-failure");

    let objcopy_failure_sandbox = OwnedSandbox::new();
    let objcopy_failure = objcopy_failure_sandbox.invoke_orchestration(
        "objcopy-failure",
        "objcopy",
        &objcopy_failure_sandbox.objcopy,
        true,
    );
    objcopy_failure_sandbox.assert_invocations(
        &objcopy_failure_sandbox.expected_orchestration_invocations(&["build", "objcopy"]),
        "objcopy failure must not start smoke",
    );
    assert_eq!(objcopy_failure.status.code(), Some(42));
    assert!(String::from_utf8_lossy(&objcopy_failure.stderr).contains("command exited"));
    let objcopy_stdout = String::from_utf8_lossy(&objcopy_failure.stdout);
    assert!(objcopy_stdout.contains("STAGE:build"));
    assert!(objcopy_stdout.contains("STAGE:objcopy"));
    assert!(!objcopy_stdout.contains("STAGE:smoke"));
    objcopy_failure_sandbox.assert_no_unexpected_files("objcopy-failure");

    let smoke_failure_sandbox = OwnedSandbox::new();
    let smoke_failure = smoke_failure_sandbox.invoke_orchestration(
        "smoke-failure",
        "smoke",
        &smoke_failure_sandbox.objcopy,
        true,
    );
    smoke_failure_sandbox.assert_invocations(
        &smoke_failure_sandbox.expected_orchestration_invocations(&["build", "objcopy", "smoke"]),
        "smoke failure must be observed after preceding stages",
    );
    assert_eq!(smoke_failure.status.code(), Some(43));
    assert!(String::from_utf8_lossy(&smoke_failure.stderr).contains("command exited"));
    let smoke_stdout = String::from_utf8_lossy(&smoke_failure.stdout);
    for marker in ["STAGE:build", "STAGE:objcopy", "STAGE:smoke"] {
        assert!(smoke_stdout.contains(marker));
    }
    smoke_failure_sandbox.assert_no_unexpected_files("smoke-failure");

    let no_smoke_sandbox = OwnedSandbox::new();
    let no_smoke =
        no_smoke_sandbox.invoke_orchestration("no-smoke", "", &no_smoke_sandbox.objcopy, false);
    no_smoke_sandbox.assert_invocations(
        &no_smoke_sandbox.expected_orchestration_invocations(&["build", "objcopy"]),
        "no-smoke success must not start cargo",
    );
    assert!(no_smoke.status.success());
    assert!(no_smoke.stderr.is_empty());
    let no_smoke_stdout = String::from_utf8_lossy(&no_smoke.stdout);
    assert!(no_smoke_stdout.contains("STAGE:build"));
    assert!(no_smoke_stdout.contains("STAGE:objcopy"));
    assert!(!no_smoke_stdout.contains("STAGE:smoke"));
    assert!(!no_smoke_stdout.contains("STAGE:fallback-objcopy"));
    no_smoke_sandbox.assert_no_unexpected_files("no-smoke");

    let missing_objcopy_sandbox = OwnedSandbox::new();
    let missing_objcopy_path = missing_objcopy_sandbox.tools.join("missing-objcopy");
    assert!(!missing_objcopy_path.exists());
    let missing_objcopy_result = missing_objcopy_sandbox.invoke_orchestration(
        "missing-objcopy",
        "",
        &missing_objcopy_path,
        true,
    );
    let missing_objcopy_records = missing_objcopy_sandbox.invocation_records();
    let missing_objcopy_expected =
        missing_objcopy_sandbox.expected_orchestration_invocations(&["build"]);
    let missing_objcopy_status = missing_objcopy_result.status.code();
    let missing_objcopy_path_text = missing_objcopy_path.to_string_lossy().into_owned();
    let missing_objcopy_stdout = String::from_utf8_lossy(&missing_objcopy_result.stdout);
    let missing_objcopy_stderr = String::from_utf8_lossy(&missing_objcopy_result.stderr);
    let start_error = missing_objcopy_stderr.contains("failed to start command")
        && !missing_objcopy_stderr.contains("command exited");
    assert!(
        missing_objcopy_records == missing_objcopy_expected
            && missing_objcopy_status == Some(1)
            && start_error
            && missing_objcopy_stdout.contains(&missing_objcopy_path_text)
            && !missing_objcopy_stdout.contains("STAGE:fallback-objcopy")
            && !missing_objcopy_stdout.contains("STAGE:smoke"),
        "explicit missing objcopy must be a launch error without PATH fallback or smoke; status={missing_objcopy_status:?}, log={missing_objcopy_records:?}, stdout={missing_objcopy_stdout:?}, stderr={missing_objcopy_stderr:?}"
    );
    missing_objcopy_sandbox.assert_no_unexpected_files("missing-objcopy");
}

/// An image that cannot be flashed, or whose constructors nothing runs, stops
/// the run before objcopy (#24278).
#[test]
fn a_bad_linked_image_is_never_converted_or_flashed() {
    for (label, sample, reason) in [
        (
            "in-ram",
            Sample {
                table_address: 0x2000_0AB0,
                table_load: 0x2000_0AB0,
                ..Sample::default()
            },
            "outside flash",
        ),
        (
            "not-walked",
            Sample {
                call_walker: false,
                ..Sample::default()
            },
            "nothing calls",
        ),
    ] {
        let sandbox = OwnedSandbox::new();
        sandbox.write_linked_image(sample);
        let output = sandbox.invoke_orchestration(label, "", &sandbox.objcopy, true);
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(reason), "{stderr}");
        sandbox.assert_invocations(
            &sandbox.expected_orchestration_invocations(&["build"]),
            "a bad image must not reach objcopy",
        );
        sandbox.assert_no_unexpected_files(label);
    }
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
