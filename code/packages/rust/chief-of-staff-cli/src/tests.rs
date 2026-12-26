use super::*;
use chief_of_staff_daemon_installer::{plan_install, NativeCommand};
use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use websocket_core::{Frame, MessageEvent};
use websocket_runtime::{
    StopHandle, WebSocketConnectionInfo, WebSocketHandlerResult, WebSocketRuntime,
    WebSocketServerOptions,
};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
type HostPlatform = transport_platform::bsd::KqueueTransportPlatform;
#[cfg(target_os = "linux")]
type HostPlatform = transport_platform::linux::EpollTransportPlatform;
#[cfg(windows)]
type HostPlatform = transport_platform::windows::WindowsTransportPlatform;

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let root = fs::canonicalize(env::temp_dir()).unwrap();
        let path = root.join(format!(
            "chief-cli-{label}-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        Self(path)
    }

    fn text(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }

    fn write_config(&self, port: u16) -> PathBuf {
        let chief = self.0.join(".chief-of-staff");
        fs::create_dir_all(chief.join("run")).unwrap();
        let config = chief.join("config.toml");
        fs::write(
            &config,
            format!(
                r#"
[orchestrator]
bind = "127.0.0.1"
port = {port}
packages_dir = "~/.chief-of-staff/agents/"
state_dir = "~/.chief-of-staff/state/"
credential_path = "~/.chief-of-staff/run/operator.credential"

[keyring]
trusted_keys = [
  {{ id = "prod-001", path = "~/.chief-of-staff/keys/prod.pub", type = "production" }},
]

[hosts.defaults]
restart_policy = "on-failure"
health_check_interval = 5000
executable = "~/.chief-of-staff/bin/chief-of-staff-host"
bootstrap_timeout = 10000
graceful_stop_timeout = 5000

[vault]
storage_path = "~/.chief-of-staff/vault/"
default_lease_ttl = 30
container = true

[privilege]
tier_1_auto_approve_timeout = 5
biometric_timeout = 30
hardware_key_timeout = 60
"#
            ),
        )
        .unwrap();
        config
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct RecordingExecutor(Vec<NativeCommand>);

impl CommandExecutor for RecordingExecutor {
    fn execute(&mut self, command: &NativeCommand) -> bool {
        self.0.push(command.clone());
        true
    }
}

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

#[test]
fn help_and_version_do_not_touch_host_configuration() {
    let mut help = Vec::new();
    run(args(&["chief-of-staff", "--help"]), &mut help).unwrap();
    let help = String::from_utf8(help).unwrap();
    assert!(help.contains("chief-of-staff [OPTIONS]"));
    assert!(help.contains("install-daemon"));
    assert!(help.contains("agents"));

    let mut version = Vec::new();
    run(args(&["chief-of-staff", "--version"]), &mut version).unwrap();
    assert_eq!(version, b"0.1.0\n");
}

#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly",
    windows
))]
fn start_mock_daemon(
    accept_credential: bool,
) -> (std::net::SocketAddr, StopHandle, thread::JoinHandle<()>) {
    let options = WebSocketServerOptions::default();
    let handler = move |_: WebSocketConnectionInfo, phase: &mut u8, event: MessageEvent| {
        let MessageEvent::Text(_) = event else {
            return WebSocketHandlerResult::default();
        };
        *phase += 1;
        let response = match *phase {
            1 if !accept_credential => {
                r#"{"version":1,"id":"1","ok":false,"error":{"code":"authentication_failed","message":"authentication failed"}}"#
            }
            1 => r#"{"version":1,"id":"1","ok":true,"result":{"authenticated":true}}"#,
            2 => r#"{"version":1,"id":"2","ok":true,"result":[]}"#,
            _ => {
                r#"{"version":1,"id":"3","ok":false,"error":{"code":"invalid_request","message":"invalid request"}}"#
            }
        };
        WebSocketHandlerResult::send(Frame::text(response))
    };

    #[cfg(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    let mut runtime: WebSocketRuntime<HostPlatform, u8> =
        WebSocketRuntime::bind_kqueue_with_state(
            "127.0.0.1:0",
            options,
            |_| 0,
            handler,
            |_, _| {},
        )
        .unwrap();
    #[cfg(target_os = "linux")]
    let mut runtime: WebSocketRuntime<HostPlatform, u8> =
        WebSocketRuntime::bind_epoll_with_state(
            "127.0.0.1:0",
            options,
            |_| 0,
            handler,
            |_, _| {},
        )
        .unwrap();
    #[cfg(windows)]
    let mut runtime: WebSocketRuntime<HostPlatform, u8> =
        WebSocketRuntime::bind_windows_with_state(
            "127.0.0.1:0",
            options,
            |_| 0,
            handler,
            |_, _| {},
        )
        .unwrap();

    let address = runtime.local_addr();
    let stop = runtime.stop_handle();
    let server = thread::spawn(move || runtime.serve().unwrap());
    (address, stop, server)
}

#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly",
    windows
))]
#[test]
fn remote_command_loads_local_authority_and_round_trips_over_loopback() {
    let (address, stop, server) = start_mock_daemon(true);
    let directory = TestDirectory::new("remote");
    let config = directory.write_config(address.port());
    let mut output = Vec::new();

    execute_remote_at(
        chief_of_staff_cli_core::CliCommand::Agents,
        &directory.0,
        &config,
        &mut output,
    )
    .unwrap();

    assert_eq!(output, b"[]\n");
    let credential =
        fs::read(directory.0.join(".chief-of-staff/run/operator.credential")).unwrap();
    assert_eq!(credential.len(), 64);
    assert!(credential.iter().all(u8::is_ascii_hexdigit));
    stop.stop();
    server.join().unwrap();
}

#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly",
    windows
))]
#[test]
fn authentication_and_result_output_failures_are_stable() {
    let directory = TestDirectory::new("remote-errors");
    let (address, stop, server) = start_mock_daemon(false);
    let config = directory.write_config(address.port());
    let error = execute_remote_at(
        chief_of_staff_cli_core::CliCommand::Agents,
        &directory.0,
        &config,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(matches!(error, CliAppError::Client(_)));
    assert_eq!(error.to_string(), "chief CLI: daemon connection failed");
    stop.stop();
    server.join().unwrap();

    let (address, stop, server) = start_mock_daemon(true);
    directory.write_config(address.port());
    let error = execute_remote_at(
        chief_of_staff_cli_core::CliCommand::Agents,
        &directory.0,
        &config,
        &mut FailingWriter,
    )
    .unwrap_err();
    assert!(matches!(error, CliAppError::OutputUnavailable));
    stop.stop();
    server.join().unwrap();
}

#[test]
fn derives_reviewable_requests_for_every_native_supervisor() {
    let launchd = build_install_request(&InstallEnvironment {
        home: "/Users/alice".into(),
        current_executable: "/opt/chief/chief-of-staff".into(),
        platform: NativeInstallPlatform::Launchd {
            user_id: 501,
            launchctl: "/bin/launchctl".into(),
        },
    })
    .unwrap();
    assert_eq!(launchd.executable, "/opt/chief/chief-of-staff-daemon");
    assert_eq!(
        launchd.config_path,
        "/Users/alice/.chief-of-staff/config.toml"
    );
    assert!(plan_install(&launchd).is_ok());

    let systemd = build_install_request(&InstallEnvironment {
        home: "/home/alice".into(),
        current_executable: "/opt/chief/chief-of-staff".into(),
        platform: NativeInstallPlatform::SystemdUser {
            systemctl: "/usr/bin/systemctl".into(),
        },
    })
    .unwrap();
    assert!(plan_install(&systemd).is_ok());

    let windows = build_install_request(&InstallEnvironment {
        home: r"C:\Users\Alice".into(),
        current_executable: r"C:\Chief\chief-of-staff.exe".into(),
        platform: NativeInstallPlatform::WindowsTaskScheduler {
            app_data: r"C:\Users\Alice\AppData\Roaming".into(),
            schtasks: r"C:\Windows\System32\schtasks.exe".into(),
        },
    })
    .unwrap();
    assert_eq!(windows.executable, r"C:\Chief\chief-of-staff-daemon.exe");
    assert_eq!(
        windows.config_path,
        r"C:\Users\Alice\.chief-of-staff\config.toml"
    );
    assert!(plan_install(&windows).is_ok());
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn native_test_environment(directory: &TestDirectory) -> InstallEnvironment {
    #[cfg(windows)]
    let cli = directory.0.join("chief-of-staff.exe");
    #[cfg(not(windows))]
    let cli = directory.0.join("chief-of-staff");
    fs::write(&cli, b"fixture").unwrap();
    #[cfg(windows)]
    let daemon = directory.0.join("chief-of-staff-daemon.exe");
    #[cfg(not(windows))]
    let daemon = directory.0.join("chief-of-staff-daemon");
    fs::write(daemon, b"fixture").unwrap();

    #[cfg(target_os = "macos")]
    let platform = NativeInstallPlatform::Launchd {
        user_id: 501,
        launchctl: env::current_exe().unwrap().to_string_lossy().into_owned(),
    };
    #[cfg(target_os = "linux")]
    let platform = NativeInstallPlatform::SystemdUser {
        systemctl: env::current_exe().unwrap().to_string_lossy().into_owned(),
    };
    #[cfg(windows)]
    let platform = {
        let schtasks = directory.0.join("schtasks.exe");
        fs::write(&schtasks, b"fixture").unwrap();
        NativeInstallPlatform::WindowsTaskScheduler {
            app_data: directory.text(),
            schtasks: schtasks.to_string_lossy().into_owned(),
        }
    };
    InstallEnvironment {
        home: directory.text(),
        current_executable: cli.to_string_lossy().into_owned(),
        platform,
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[test]
fn validated_native_install_is_retryable_without_real_process_execution() {
    let directory = TestDirectory::new("install");
    directory.write_config(7463);
    let request = build_install_request(&native_test_environment(&directory)).unwrap();
    let mut executor = RecordingExecutor(Vec::new());
    let mut created = Vec::new();
    apply_install_request(&request, &mut executor, &mut created).unwrap();
    assert!(String::from_utf8(created)
        .unwrap()
        .contains("service created:"));
    assert!(!executor.0.is_empty());

    let mut unchanged = Vec::new();
    apply_install_request(&request, &mut executor, &mut unchanged).unwrap();
    assert!(String::from_utf8(unchanged)
        .unwrap()
        .contains("service unchanged:"));
}

#[test]
fn invalid_sibling_paths_fail_stably() {
    let error = build_install_request(&InstallEnvironment {
        home: "/home/alice".into(),
        current_executable: "chief-of-staff".into(),
        platform: NativeInstallPlatform::SystemdUser {
            systemctl: "/usr/bin/systemctl".into(),
        },
    })
    .unwrap_err();
    assert!(matches!(error, CliAppError::CurrentExecutableUnavailable));
    assert_eq!(error.to_string(), "chief CLI: executable path unavailable");

    let error = sibling_executable(r"\chief-of-staff.exe", true).unwrap_err();
    assert!(matches!(error, CliAppError::CurrentExecutableUnavailable));
}

struct FailingWriter;

impl Write for FailingWriter {
    fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("fixture"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn invalid_argv_and_stdout_errors_remain_payload_blind() {
    let output_error =
        run(args(&["chief-of-staff", "--help"]), &mut FailingWriter).unwrap_err();
    assert!(matches!(output_error, CliAppError::OutputUnavailable));
    assert_eq!(output_error.to_string(), "chief CLI: output unavailable");

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let invocation_error = run(
            vec![
                OsString::from("chief-of-staff"),
                OsString::from_vec(vec![0xff]),
            ],
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(matches!(invocation_error, CliAppError::InvalidInvocation));
        assert_eq!(
            invocation_error.to_string(),
            "chief CLI: invalid invocation"
        );
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[test]
fn production_environment_resolves_to_a_reviewable_native_plan() {
    let environment = install_environment().unwrap();
    let request = build_install_request(&environment).unwrap();
    assert!(plan_install(&request).is_ok());
}

#[test]
fn every_top_level_error_has_stable_display_and_source_behavior() {
    let core = parse_argv(&["chief-of-staff".to_string()]).unwrap_err();
    let errors = [
        CliAppError::HomeUnavailable,
        CliAppError::PlatformUnavailable,
        CliAppError::UnsupportedPlatform,
        CliAppError::ConfigPathUnavailable,
        CliAppError::Core(core),
        CliAppError::Daemon(ChiefDaemonError::HomeUnavailable),
        CliAppError::Credential(CredentialFileError::InvalidPath),
        CliAppError::Client(DaemonClientError::InvalidCredential),
        CliAppError::Install(InstallError::WrongPlatform),
    ];
    for error in &errors {
        assert!(error.to_string().starts_with("chief CLI:"));
    }
    assert!(errors[0].source().is_none());
    assert!(errors[4..].iter().all(|error| error.source().is_some()));
}

// ── vault (D18U "Provisioning commands") ─────────────────────────────────

use chief_of_staff_vault_runtime::{VaultDeliveryMode, VaultLeaseRequest};
use chief_of_staff_vault_secret_store::SecretName;

/// Stdin stand-in: fixed bytes, a terminal flag, and a record of whether
/// anything was read, so tests can prove a refusal happened *before* the
/// secret was touched.
struct FakeInput {
    terminal: bool,
    bytes: Vec<u8>,
    reads: usize,
}

impl FakeInput {
    fn piped(bytes: &[u8]) -> Self {
        Self {
            terminal: false,
            bytes: bytes.to_vec(),
            reads: 0,
        }
    }
}

impl SecretInput for FakeInput {
    fn is_terminal(&self) -> bool {
        self.terminal
    }
    fn read_up_to(&mut self, limit: usize) -> io::Result<Zeroizing<Vec<u8>>> {
        self.reads += 1;
        read_bounded(&mut self.bytes.as_slice(), limit)
    }
}

/// A home with a config whose `[vault]` has an owner-only 32-byte KEK.
fn vault_home(label: &str) -> (TestDirectory, PathBuf) {
    let directory = TestDirectory::new(label);
    let config = directory.write_config(1);
    let text = fs::read_to_string(&config).unwrap().replace(
        "container = true\n",
        "container = true\nkek_path = \"~/.chief-of-staff/vault.kek\"\n",
    );
    fs::write(&config, text).unwrap();
    let kek = directory.0.join(".chief-of-staff").join("vault.kek");
    // The daemon's owner-only policy, set by the crate that enforces it
    // (on Windows: the user as owner and a protected DACL with only the
    // user's ACE, which std cannot express).
    chief_of_staff_daemon_secret_file::write_test_secret(&kek, &[0x5a_u8; 32]);
    // The KEK's directory must be this user's alone too: the vault's
    // freshness anchor is kept beside the KEK (VLT01 F11). Windows' temporary
    // directory already grants only the user, SYSTEM and Administrators.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let keys = directory.0.join(".chief-of-staff");
        fs::set_permissions(keys, fs::Permissions::from_mode(0o700)).unwrap();
    }
    (directory, config)
}

fn vault_run(
    directory: &TestDirectory,
    config: &Path,
    argv: &[&str],
    input: &mut FakeInput,
) -> Result<String, CliAppError> {
    let action = parse_argv(&argv.iter().map(|v| v.to_string()).collect::<Vec<_>>())
        .map_err(CliAppError::Core)?;
    let CliAction::Vault(command) = action else {
        panic!("expected a vault action");
    };
    let mut output = Vec::new();
    execute_vault_at(
        command,
        &directory.0,
        config,
        input,
        1_790_000_000_000,
        &mut output,
    )?;
    Ok(String::from_utf8(output).unwrap())
}

fn open_store(directory: &TestDirectory, config: &Path) -> ChiefSecretStore {
    let config = load_config_file(config).unwrap();
    ChiefSecretStore::new(open_chief_vault(&config, &directory.0).unwrap().unwrap())
}

const PUT: &[&str] = &[
    "chief-of-staff",
    "vault",
    "put",
    "weather-key",
    "--mode",
    "leased",
    "--tier",
    "1",
    "--allow-agent",
    "weather-host",
    "--destination",
    "api.weather.gov:443",
];

#[test]
fn vault_put_seals_a_record_the_daemon_loader_can_register() {
    let (directory, config) = vault_home("vault-put");
    let mut input = FakeInput::piped(b"api-key-value\n");
    let output = vault_run(&directory, &config, PUT, &mut input).unwrap();

    // U-C6: the output names the secret and never contains its value.
    assert!(output.contains("\"action\": \"put\""));
    assert!(output.contains("\"secret\": \"weather-key\""));
    assert!(output.contains("after the next daemon restart"));
    assert!(!output.contains("api-key-value"));

    // What the daemon does at startup (D18V V-D1), through the daemon's
    // own loader rather than a re-creation of it: open, register, lease.
    let runtime = chief_of_staff_daemon::load_chief_vault_runtime(
        &load_config_file(&config).unwrap(),
        &directory.0,
    )
    .unwrap()
    .expect("a configured vault loads");
    assert!(runtime.secret_policy("weather-key").is_some());
    let policy = runtime.secret_policy("weather-key").unwrap();
    assert_eq!(policy.allowed_mode, VaultDeliveryMode::Leased);
    assert_eq!(policy.privilege_tier, 1);
    assert_eq!(policy.rotated_at_ms, 1_790_000_000_000);
    let receipt = runtime
        .request_lease(VaultLeaseRequest {
            requesting_agent_id: Some("weather-host"),
            secret_name: "weather-key",
            ttl_ms: 60_000,
        })
        .unwrap();
    // The provisioned destination survives the sealed round trip, so the
    // lease can only be redeemed for that host (VLT06 P9).
    assert!(matches!(
        runtime.consume_for(&receipt.vault_ref, "weather-host", "evil.example:443"),
        Err(chief_of_staff_vault_runtime::VaultRuntimeError::DestinationNotPermitted)
    ));
    // U-C3: the one trailing newline `echo` adds is gone.
    assert_eq!(
        runtime
            .consume_for(&receipt.vault_ref, "weather-host", "api.weather.gov:443")
            .unwrap()
            .as_bytes(),
        b"api-key-value"
    );
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn restoring_a_snapshot_of_the_whole_vault_directory_stops_the_load() {
    // VLT01 F10/F11: a consistent snapshot of the storage directory,
    // records and index together, is exactly what the index alone cannot
    // catch. The anchor next to the KEK, outside that directory, can.
    let (directory, config) = vault_home("vault-snapshot");
    vault_run(
        &directory,
        &config,
        PUT,
        &mut FakeInput::piped(b"leaked-key"),
    )
    .unwrap();
    let loaded = load_config_file(&config).unwrap();
    let vault_dir = loaded.vault().storage_path().resolve(&directory.0).unwrap();
    let snapshot = directory.0.join("vault-snapshot");
    copy_tree(&vault_dir, &snapshot);

    vault_run(
        &directory,
        &config,
        PUT,
        &mut FakeInput::piped(b"rotated-key"),
    )
    .unwrap();
    let anchor = directory
        .0
        .join(".chief-of-staff")
        .join("vault.kek.freshness");
    assert!(anchor.is_dir(), "the anchor sits next to the KEK");

    fs::remove_dir_all(&vault_dir).unwrap();
    copy_tree(&snapshot, &vault_dir);
    match chief_of_staff_daemon::load_chief_vault_runtime(&loaded, &directory.0) {
        Err(ChiefDaemonError::ChiefVaultLoad(StoreError::Sealed(error))) => {
            assert!(error.to_string().contains("tamper"), "{error}");
        }
        other => panic!("expected a tamper refusal, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn wiping_the_vault_directory_is_a_clean_reset() {
    // VLT01 F12: a reset is wiping the storage directory. The KEK and its
    // anchor stay. Before F12 the anchor still held the old vault's
    // epochs, so the new vault's first index read as Tamper, and the old
    // vault's files would open under the same KEK.
    let (directory, config) = vault_home("vault-reset");
    vault_run(
        &directory,
        &config,
        PUT,
        &mut FakeInput::piped(b"old-vault-key"),
    )
    .unwrap();
    vault_run(
        &directory,
        &config,
        PUT,
        &mut FakeInput::piped(b"old-vault-key-2"),
    )
    .unwrap();
    let loaded = load_config_file(&config).unwrap();
    let vault_dir = loaded.vault().storage_path().resolve(&directory.0).unwrap();
    let old_vault = directory.0.join("old-vault");
    copy_tree(&vault_dir, &old_vault);

    fs::remove_dir_all(&vault_dir).unwrap();
    vault_run(
        &directory,
        &config,
        PUT,
        &mut FakeInput::piped(b"new-vault-key"),
    )
    .unwrap();
    assert!(
        chief_of_staff_daemon::load_chief_vault_runtime(&loaded, &directory.0)
            .unwrap()
            .is_some()
    );

    // The old vault put back whole, manifest included, is refused.
    fs::remove_dir_all(&vault_dir).unwrap();
    copy_tree(&old_vault, &vault_dir);
    match chief_of_staff_daemon::load_chief_vault_runtime(&loaded, &directory.0) {
        Err(ChiefDaemonError::ChiefVault(error)) => {
            assert!(error.to_string().contains("tamper"), "{error}");
        }
        other => panic!("expected a tamper refusal, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn one_corrupt_record_stops_the_daemon_vault_load() {
    let (directory, config) = vault_home("vault-corrupt");
    vault_run(
        &directory,
        &config,
        PUT,
        &mut FakeInput::piped(b"api-key-value"),
    )
    .unwrap();
    let loaded = load_config_file(&config).unwrap();
    open_chief_vault(&loaded, &directory.0)
        .unwrap()
        .unwrap()
        .put(
            chief_of_staff_vault_secret_store::NAMESPACE,
            "broken-key",
            b"not a CHIEFSEC record",
            None,
        )
        .unwrap();
    // V-D1: all or nothing. The good record does not load on its own.
    assert!(matches!(
        chief_of_staff_daemon::load_chief_vault_runtime(&loaded, &directory.0),
        Err(ChiefDaemonError::ChiefVaultLoad(
            StoreError::CorruptRecord { .. }
        ))
    ));
}

#[test]
fn vault_list_and_delete_round_trip() {
    let (directory, config) = vault_home("vault-list");
    vault_run(&directory, &config, PUT, &mut FakeInput::piped(b"v")).unwrap();
    let listed = vault_run(
        &directory,
        &config,
        &["chief-of-staff", "vault", "list"],
        &mut FakeInput::piped(b""),
    )
    .unwrap();
    assert!(listed.contains("weather-key"));

    let deleted = vault_run(
        &directory,
        &config,
        &["chief-of-staff", "vault", "delete", "weather-key"],
        &mut FakeInput::piped(b""),
    )
    .unwrap();
    assert!(deleted.contains("\"action\": \"delete\""));
    assert!(open_store(&directory, &config).names().unwrap().is_empty());
}

#[test]
fn vault_put_refuses_a_terminal_before_reading() {
    let (directory, config) = vault_home("vault-tty");
    let mut input = FakeInput {
        terminal: true,
        bytes: b"typed-secret".to_vec(),
        reads: 0,
    };
    let error = vault_run(&directory, &config, PUT, &mut input).unwrap_err();
    assert!(matches!(error, CliAppError::SecretInputIsTerminal));
    assert_eq!(input.reads, 0, "U-C2: nothing may be read from a terminal");
    assert!(describe_error(&error).contains("pipe it on stdin"));
}

#[test]
fn vault_commands_refuse_without_a_configured_kek_and_never_read_stdin() {
    let directory = TestDirectory::new("vault-unconfigured");
    let config = directory.write_config(1);
    let mut input = FakeInput::piped(b"secret");
    let error = vault_run(&directory, &config, PUT, &mut input).unwrap_err();
    assert!(matches!(error, CliAppError::VaultNotConfigured));
    assert!(describe_error(&error).contains("[vault] kek_path"));
    assert_eq!(input.reads, 0);
}

#[test]
fn vault_put_refuses_empty_and_oversized_secrets() {
    let (directory, config) = vault_home("vault-size");
    let empty = vault_run(&directory, &config, PUT, &mut FakeInput::piped(b"\n")).unwrap_err();
    assert!(matches!(empty, CliAppError::Vault(_)));
    assert!(describe_error(&empty).contains("payload is empty"));

    let huge = vec![b'x'; MAX_PAYLOAD_BYTES + 1];
    let error = vault_run(&directory, &config, PUT, &mut FakeInput::piped(&huge)).unwrap_err();
    assert!(matches!(error, CliAppError::SecretTooLarge));

    // Exactly at the bound, with the newline echo adds, is accepted.
    let mut max = vec![b'x'; MAX_PAYLOAD_BYTES];
    max.extend_from_slice(b"\r\n");
    vault_run(&directory, &config, PUT, &mut FakeInput::piped(&max)).unwrap();
    assert!(open_store(&directory, &config)
        .names()
        .unwrap()
        .contains(&SecretName::parse("weather-key").unwrap()));
}

#[test]
fn vault_open_failures_surface_their_cause() {
    let (directory, config) = vault_home("vault-badkek");
    let kek = directory.0.join(".chief-of-staff").join("vault.kek");
    fs::write(&kek, [0x5a_u8; 31]).unwrap();
    let error = vault_run(&directory, &config, PUT, &mut FakeInput::piped(b"v")).unwrap_err();
    assert!(matches!(
        error,
        CliAppError::Daemon(ChiefDaemonError::ChiefVaultSecret(_))
    ));
    // The chain names the KEK file problem, not just "configuration".
    assert!(describe_error(&error).contains("vault KEK file failed"));
}

#[test]
fn read_bounded_stops_at_the_limit_and_retries_interrupts() {
    struct Interrupting(usize);
    impl Read for Interrupting {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0 += 1;
            if self.0 == 1 {
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            if self.0 > 4 {
                return Ok(0);
            }
            buf[0] = b'z';
            Ok(1)
        }
    }
    assert_eq!(&*read_bounded(&mut Interrupting(0), 10).unwrap(), b"zzz");
    assert_eq!(&*read_bounded(&mut &b"abcdef"[..], 4).unwrap(), b"abcd");
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }
    }
    assert!(read_bounded(&mut Broken, 4).is_err());
}

#[test]
fn describe_error_does_not_repeat_a_cause_already_shown() {
    let error = CliAppError::Core(
        parse_argv(
            &[
                "chief-of-staff",
                "vault",
                "put",
                "k",
                "--mode",
                "leased",
                "--tier",
                "1",
            ]
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>(),
        )
        .unwrap_err(),
    );
    let text = describe_error(&error);
    assert_eq!(text.matches("is required").count(), 1, "{text}");
}

#[test]
fn describe_error_never_echoes_a_rejected_argv_value() {
    // A secret pasted onto argv by mistake: an extra positional, a bad
    // enum value, a bad integer. None of the typed values may reach
    // stderr.
    let leaks: &[&[&str]] = &[
        &[
            "chief-of-staff",
            "vault",
            "put",
            "k",
            "s3cret-AAA",
            "--mode",
            "leased",
            "--tier",
            "1",
            "--any-agent",
        ],
        &[
            "chief-of-staff",
            "vault",
            "put",
            "k",
            "--mode",
            "s3cret-BBB",
            "--tier",
            "1",
            "--any-agent",
        ],
        &[
            "chief-of-staff",
            "vault",
            "put",
            "k",
            "--mode",
            "leased",
            "--tier",
            "s3cret-CCC",
            "--any-agent",
        ],
        &["chief-of-staff", "vault", "put", "k", "--s3cret-DDD"],
    ];
    for argv in leaks {
        let error = CliAppError::Core(
            parse_argv(&argv.iter().map(|v| v.to_string()).collect::<Vec<_>>()).unwrap_err(),
        );
        let text = describe_error(&error);
        assert!(!text.contains("s3cret"), "{text}");
        assert!(text.contains("not shown"), "{text}");
    }

    // Value-free kinds keep their helpful message.
    let missing = CliAppError::Core(
        parse_argv(
            &[
                "chief-of-staff",
                "vault",
                "put",
                "k",
                "--mode",
                "leased",
                "--tier",
                "1",
            ]
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>(),
        )
        .unwrap_err(),
    );
    assert!(describe_error(&missing).contains("--allow-agent, --any-agent"));
}

#[test]
fn vault_error_variants_have_stable_display() {
    for error in [
        CliAppError::VaultNotConfigured,
        CliAppError::SecretInputIsTerminal,
        CliAppError::SecretInputUnavailable,
        CliAppError::SecretTooLarge,
        CliAppError::ClockUnavailable,
    ] {
        assert!(error.to_string().starts_with("chief CLI:"));
        assert!(error.source().is_none());
    }
    assert!(unix_time_ms().unwrap() > 1_700_000_000_000);
}
