//! Concrete local operator CLI for the D18 Chief daemon.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use chief_of_staff_cli_core::{
    execute, parse_argv, render_result, CliAction, CliError, VaultCommand, VaultPut,
};
use chief_of_staff_daemon::{
    load_config_file, open_chief_vault, resolve_startup_paths, ChiefDaemonError,
};
use chief_of_staff_daemon_api::{DaemonClient, DaemonClientError};
use chief_of_staff_daemon_credential::{load_or_create_credential, CredentialFileError};
use chief_of_staff_daemon_installer::{
    install, CommandExecutor, InstallError, InstallRequest, InstallTarget, Publication,
    SystemCommandExecutor,
};
use chief_of_staff_vault_secret_store::{ChiefSecretStore, StoreError, MAX_PAYLOAD_BYTES};
use coding_adventures_json_value::JsonValue;
use coding_adventures_zeroize::Zeroizing;
use core::fmt::{self, Display, Formatter};
use std::env;
use std::ffi::OsString;
use std::io::{self, IsTerminal, Read, Write};
use std::path::Path;
#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};
use websocket_runtime::WebSocketClientOptions;

const CONFIG_SUFFIX_UNIX: &str = ".chief-of-staff/config.toml";
const CONFIG_SUFFIX_WINDOWS: &str = ".chief-of-staff\\config.toml";
const DAEMON_TARGET: &str = "/chief";

/// Platform values needed to derive one native current-user installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeInstallPlatform {
    /// macOS launchd user domain.
    Launchd {
        /// Current graphical user identifier.
        user_id: u32,
        /// Absolute trusted launchctl path.
        launchctl: String,
    },
    /// Linux systemd user manager.
    SystemdUser {
        /// Absolute trusted systemctl path.
        systemctl: String,
    },
    /// Windows Task Scheduler current-user task.
    WindowsTaskScheduler {
        /// Absolute roaming AppData directory.
        app_data: String,
        /// Absolute trusted schtasks path.
        schtasks: String,
    },
}

/// Explicit environment snapshot used to derive a reviewable install request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallEnvironment {
    /// Absolute current-user home directory.
    pub home: String,
    /// Absolute path of the running `chief-of-staff` executable.
    pub current_executable: String,
    /// Native current-user supervisor values.
    pub platform: NativeInstallPlatform,
}

/// Derive the sibling daemon and default config paths without mutating the host.
pub fn build_install_request(
    environment: &InstallEnvironment,
) -> Result<InstallRequest, CliAppError> {
    let windows = matches!(
        environment.platform,
        NativeInstallPlatform::WindowsTaskScheduler { .. }
    );
    let executable = sibling_executable(&environment.current_executable, windows)?;
    let config_path = if windows {
        join_windows(&environment.home, CONFIG_SUFFIX_WINDOWS)
    } else {
        join_unix(&environment.home, CONFIG_SUFFIX_UNIX)
    };
    let target = match &environment.platform {
        NativeInstallPlatform::Launchd { user_id, launchctl } => InstallTarget::Launchd {
            home: environment.home.clone(),
            user_id: *user_id,
            launchctl: launchctl.clone(),
        },
        NativeInstallPlatform::SystemdUser { systemctl } => InstallTarget::SystemdUser {
            home: environment.home.clone(),
            systemctl: systemctl.clone(),
        },
        NativeInstallPlatform::WindowsTaskScheduler { app_data, schtasks } => {
            InstallTarget::WindowsTaskScheduler {
                app_data: app_data.clone(),
                schtasks: schtasks.clone(),
            }
        }
    };
    Ok(InstallRequest {
        target,
        executable,
        config_path,
    })
}

/// Where `vault put` reads its secret from.
///
/// A trait so tests can supply bytes without a real stdin, and so the
/// terminal check (D18U U-C2) is part of the contract rather than an
/// afterthought.
pub trait SecretInput {
    /// Whether the input is an interactive terminal, which would echo a
    /// typed secret to the screen.
    fn is_terminal(&self) -> bool;
    /// Read at most `limit` bytes, all the way to end of input.
    fn read_up_to(&mut self, limit: usize) -> io::Result<Zeroizing<Vec<u8>>>;
}

/// The process's real stdin.
pub struct StdinSecretInput;

impl SecretInput for StdinSecretInput {
    fn is_terminal(&self) -> bool {
        io::stdin().is_terminal()
    }

    /// Read through an unbuffered duplicate of the stdin descriptor.
    ///
    /// `io::stdin()` sits behind a process-wide 8 KiB `BufReader`. Once the
    /// space left in our buffer drops below 8 KiB, reads go through that
    /// shared buffer, and the secret bytes stay there, unzeroed, until the
    /// process exits. Duplicating the descriptor into a plain `File` makes
    /// every read land directly in the zeroizing buffer (D18U U-E6).
    fn read_up_to(&mut self, limit: usize) -> io::Result<Zeroizing<Vec<u8>>> {
        read_bounded(&mut unbuffered_stdin()?, limit)
    }
}

#[cfg(unix)]
fn unbuffered_stdin() -> io::Result<std::fs::File> {
    use std::os::fd::AsFd;
    Ok(std::fs::File::from(
        io::stdin().as_fd().try_clone_to_owned()?,
    ))
}

#[cfg(windows)]
fn unbuffered_stdin() -> io::Result<std::fs::File> {
    use std::os::windows::io::AsHandle;
    Ok(std::fs::File::from(
        io::stdin().as_handle().try_clone_to_owned()?,
    ))
}

#[cfg(not(any(unix, windows)))]
fn unbuffered_stdin() -> io::Result<std::fs::File> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// Read up to `limit` bytes into one zeroizing allocation made up front.
///
/// The buffer is sized once and never grows: a `Vec` that reallocates leaves
/// the old copy of the secret behind, unzeroed (D18U U-E6).
pub fn read_bounded(reader: &mut impl Read, limit: usize) -> io::Result<Zeroizing<Vec<u8>>> {
    let mut buffer = Zeroizing::new(vec![0_u8; limit]);
    let mut filled = 0;
    while filled < limit {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    buffer.truncate(filled);
    Ok(buffer)
}

/// Parse explicit argv values, perform one action, and write only public output.
pub fn run<I, W>(args: I, output: &mut W) -> Result<(), CliAppError>
where
    I: IntoIterator<Item = OsString>,
    W: Write,
{
    run_with_input(args, &mut StdinSecretInput, output)
}

/// [`run`], with the secret input supplied by the caller.
pub fn run_with_input<I, W>(
    args: I,
    input: &mut impl SecretInput,
    output: &mut W,
) -> Result<(), CliAppError>
where
    I: IntoIterator<Item = OsString>,
    W: Write,
{
    let argv = args
        .into_iter()
        .map(|value| {
            value
                .into_string()
                .map_err(|_| CliAppError::InvalidInvocation)
        })
        .collect::<Result<Vec<_>, _>>()?;
    match parse_argv(&argv).map_err(CliAppError::Core)? {
        CliAction::Help(help) => write_public(output, &help),
        CliAction::Version(version) => write_public(output, &version),
        CliAction::InstallDaemon => install_daemon(output),
        CliAction::Command(command) => execute_remote(command, output),
        CliAction::Vault(command) => execute_vault(command, input, output),
    }
}

/// Render an error and every `source()` beneath it, one per `: ` segment.
///
/// The top-level messages are deliberately generic ("command failed"), so
/// printing only them hides the one fact an operator needs: which flag was
/// missing, which secret record is corrupt, why the vault would not unseal.
///
/// **Not every error in the chain is payload-blind, so this redacts.** The
/// configuration, KEK-file, sealed-store and record errors carry field names
/// and secret *names*, never values. The declarative parser's errors are
/// different: several quote the argv token they rejected (`extra: [...]`,
/// `Invalid value "..."`). argv is exactly where a hurried operator pastes a
/// secret by mistake, and stderr lands in terminal scrollback, CI logs and
/// journald. So parse errors are rendered by kind, and a message is shown
/// only for the kinds whose text names nothing but flags from the spec.
pub fn describe_error(error: &CliAppError) -> String {
    use std::error::Error as _;
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        if let Some(CliError::Parse(parse)) = cause.downcast_ref::<CliError>() {
            text.push_str(": ");
            text.push_str(&redacted_parse_error(parse));
            // Everything beneath is the same parser error, unredacted.
            break;
        }
        // Some errors already print their cause inside their own message;
        // repeating it would only add noise.
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text.push_str(": ");
            text.push_str(&cause_text);
        }
        source = cause.source();
    }
    text
}

/// Parser error kinds whose message is built only from the command spec
/// (flag and argument names), never from what was typed. Every other kind is
/// shown by its kind alone.
const VALUE_FREE_PARSE_ERRORS: &[&str] = &[
    "missing_required_flag",
    "missing_required_argument",
    "missing_exclusive_group",
    "exclusive_group_violation",
    "conflicting_flags",
    "missing_dependency_flag",
    "too_few_arguments",
    // These two name only the spec's own flag (or the builtin `--help` /
    // `--version`), never the value that was attached or omitted.
    "missing_value",
    "unexpected_value",
];

fn redacted_parse_error(error: &cli_builder::CliBuilderError) -> String {
    let cli_builder::CliBuilderError::ParseErrors(errors) = error else {
        // Spec and I/O errors describe the embedded spec, not the argv.
        return error.to_string();
    };
    let rendered: Vec<String> = errors
        .errors
        .iter()
        .map(|parse| {
            if VALUE_FREE_PARSE_ERRORS.contains(&parse.error_type.as_str()) {
                parse.message.clone()
            } else {
                format!("{} (the rejected value is not shown)", parse.error_type)
            }
        })
        .collect();
    format!("{}; see --help", rendered.join("; "))
}

/// Resolve process argv and environment and run one CLI action.
pub fn run_from_env() -> Result<(), CliAppError> {
    let stdout = io::stdout();
    run(env::args_os(), &mut stdout.lock())
}

fn execute_remote(
    command: chief_of_staff_cli_core::CliCommand,
    output: &mut impl Write,
) -> Result<(), CliAppError> {
    let home = platform_home().ok_or(CliAppError::HomeUnavailable)?;
    let paths = resolve_startup_paths(Vec::<OsString>::new(), Some(home.clone()))
        .map_err(CliAppError::Daemon)?;
    execute_remote_at(command, paths.home(), paths.config(), output)
}

fn execute_remote_at(
    command: chief_of_staff_cli_core::CliCommand,
    home: &Path,
    config_path: &Path,
    output: &mut impl Write,
) -> Result<(), CliAppError> {
    let config = load_config_file(config_path).map_err(CliAppError::Daemon)?;
    let credential_path = config
        .orchestrator()
        .credential_path()
        .resolve(home)
        .map_err(|_| CliAppError::ConfigPathUnavailable)?;
    let credential =
        load_or_create_credential(&credential_path).map_err(CliAppError::Credential)?;
    let host = config.orchestrator().bind().to_string();
    let mut client = DaemonClient::connect(
        &host,
        config.orchestrator().port(),
        DAEMON_TARGET,
        WebSocketClientOptions::default(),
    )
    .map_err(CliAppError::Client)?;
    if let Err(error) = client.authenticate(&credential) {
        let _ = client.close();
        return Err(CliAppError::Client(error));
    }
    let result = execute(&mut client, command).map_err(CliAppError::Core);
    let close = client.close().map_err(CliAppError::Client);
    let rendered = render_result(&result?).map_err(CliAppError::Core)?;
    close?;
    output
        .write_all(rendered.as_bytes())
        .map_err(|_| CliAppError::OutputUnavailable)
}

fn execute_vault(
    command: VaultCommand,
    input: &mut impl SecretInput,
    output: &mut impl Write,
) -> Result<(), CliAppError> {
    let home = platform_home().ok_or(CliAppError::HomeUnavailable)?;
    let paths = resolve_startup_paths(Vec::<OsString>::new(), Some(home.clone()))
        .map_err(CliAppError::Daemon)?;
    execute_vault_at(
        command,
        paths.home(),
        paths.config(),
        input,
        unix_time_ms()?,
        output,
    )
}

/// Run one vault command against the configured store (D18U U-C1..U-C7).
///
/// The vault is opened **before** stdin is read. If the configuration or the
/// KEK is wrong, the secret is never read into memory at all.
fn execute_vault_at(
    command: VaultCommand,
    home: &Path,
    config_path: &Path,
    input: &mut impl SecretInput,
    now_ms: u64,
    output: &mut impl Write,
) -> Result<(), CliAppError> {
    let config = load_config_file(config_path).map_err(CliAppError::Daemon)?;
    let store = ChiefSecretStore::new(
        open_chief_vault(&config, home)
            .map_err(CliAppError::Daemon)?
            .ok_or(CliAppError::VaultNotConfigured)?,
    );
    let result = match command {
        VaultCommand::Put(put) => {
            put_secret(&store, &put, input, now_ms)?;
            changed("put", put.name.as_str())
        }
        VaultCommand::Delete(name) => {
            store.delete(&name).map_err(CliAppError::Vault)?;
            changed("delete", name.as_str())
        }
        VaultCommand::List => JsonValue::Object(vec![(
            "secrets".to_string(),
            JsonValue::Array(
                store
                    .names()
                    .map_err(CliAppError::Vault)?
                    .into_iter()
                    .map(|name| JsonValue::String(name.as_str().to_string()))
                    .collect(),
            ),
        )]),
    };
    let rendered = render_result(&result).map_err(CliAppError::Core)?;
    output
        .write_all(rendered.as_bytes())
        .map_err(|_| CliAppError::OutputUnavailable)
}

fn put_secret(
    store: &ChiefSecretStore,
    put: &VaultPut,
    input: &mut impl SecretInput,
    now_ms: u64,
) -> Result<(), CliAppError> {
    if input.is_terminal() {
        return Err(CliAppError::SecretInputIsTerminal);
    }
    // Two bytes past the payload bound: room for one stripped "\r\n" on a
    // maximum-size secret, and anything beyond that is visibly too long
    // rather than silently truncated (U-C1).
    let stdin = input
        .read_up_to(MAX_PAYLOAD_BYTES + 3)
        .map_err(|_| CliAppError::SecretInputUnavailable)?;
    let secret = put.secret_bytes(&stdin);
    if secret.len() > MAX_PAYLOAD_BYTES {
        return Err(CliAppError::SecretTooLarge);
    }
    store
        .put(&put.name, &put.policy_at(now_ms), secret)
        .map_err(CliAppError::Vault)
}

/// The result of a write: what happened, to which secret, and when the daemon
/// will see it. Never the value (U-C6).
fn changed(action: &str, name: &str) -> JsonValue {
    JsonValue::Object(vec![
        ("action".to_string(), JsonValue::String(action.to_string())),
        ("secret".to_string(), JsonValue::String(name.to_string())),
        (
            "effective".to_string(),
            JsonValue::String("after the next daemon restart".to_string()),
        ),
    ])
}

fn unix_time_ms() -> Result<u64, CliAppError> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| CliAppError::ClockUnavailable)?;
    u64::try_from(elapsed.as_millis()).map_err(|_| CliAppError::ClockUnavailable)
}

fn install_daemon(output: &mut impl Write) -> Result<(), CliAppError> {
    let environment = install_environment()?;
    let request = build_install_request(&environment)?;
    apply_install_request(&request, &mut SystemCommandExecutor, output)
}

fn apply_install_request(
    request: &InstallRequest,
    executor: &mut impl CommandExecutor,
    output: &mut impl Write,
) -> Result<(), CliAppError> {
    load_config_file(Path::new(&request.config_path)).map_err(CliAppError::Daemon)?;
    let receipt = install(request, executor).map_err(CliAppError::Install)?;
    let publication = match receipt.publication {
        Publication::Created => "created",
        Publication::Unchanged => "unchanged",
    };
    writeln!(
        output,
        "Chief daemon service {publication}: {}",
        receipt.definition_path
    )
    .map_err(|_| CliAppError::OutputUnavailable)
}

fn write_public(output: &mut impl Write, value: &str) -> Result<(), CliAppError> {
    output
        .write_all(value.as_bytes())
        .and_then(|()| {
            if value.ends_with('\n') {
                Ok(())
            } else {
                output.write_all(b"\n")
            }
        })
        .map_err(|_| CliAppError::OutputUnavailable)
}

fn sibling_executable(current: &str, windows: bool) -> Result<String, CliAppError> {
    if windows {
        let (parent, _) = current
            .rsplit_once('\\')
            .ok_or(CliAppError::CurrentExecutableUnavailable)?;
        if parent.is_empty() || current.contains('/') {
            return Err(CliAppError::CurrentExecutableUnavailable);
        }
        Ok(format!(r"{parent}\chief-of-staff-daemon.exe"))
    } else {
        unix_sibling_path(current, "chief-of-staff-daemon")
            .ok_or(CliAppError::CurrentExecutableUnavailable)
    }
}

/// Derive a POSIX sibling path with plain string splitting instead of
/// `std::path::Path`. This branch always targets a POSIX native supervisor
/// (launchd or systemd), regardless of which platform `chief-of-staff-cli`
/// itself was built and tested on — but `Path::join` uses the *host*
/// platform's separator, so on a Windows host it silently produced a mixed
/// `/opt/chief\chief-of-staff-daemon` path instead of the required
/// `/opt/chief/chief-of-staff-daemon`. Matches `Path`'s own POSIX parent
/// semantics (root normalizes to `/`, a trailing slash is insignificant, a
/// bare relative name has no usable parent) without depending on the host's
/// separator convention.
fn unix_sibling_path(current: &str, filename: &str) -> Option<String> {
    let trimmed = current.trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.rsplit_once('/') {
        Some(("", _name)) => Some(format!("/{filename}")),
        Some((parent, _name)) => Some(format!("{parent}/{filename}")),
        None => None,
    }
}

fn join_unix(root: &str, suffix: &str) -> String {
    format!("{}/{}", root.trim_end_matches('/'), suffix)
}

fn join_windows(root: &str, suffix: &str) -> String {
    format!(r"{}\{}", root.trim_end_matches('\\'), suffix)
}

fn install_environment() -> Result<InstallEnvironment, CliAppError> {
    let home = os_text(platform_home().ok_or(CliAppError::HomeUnavailable)?)?;
    let current_executable = env::current_exe()
        .map_err(|_| CliAppError::CurrentExecutableUnavailable)?
        .into_os_string();
    let current_executable = os_text(current_executable)?;
    let platform = native_install_platform()?;
    Ok(InstallEnvironment {
        home,
        current_executable,
        platform,
    })
}

#[cfg(target_os = "macos")]
fn native_install_platform() -> Result<NativeInstallPlatform, CliAppError> {
    let output = Command::new("/usr/bin/id")
        .arg("-u")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| CliAppError::PlatformUnavailable)?;
    let text = std::str::from_utf8(&output.stdout)
        .map_err(|_| CliAppError::PlatformUnavailable)?
        .trim();
    if !output.status.success()
        || text.is_empty()
        || text.len() > 10
        || !text.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(CliAppError::PlatformUnavailable);
    }
    let user_id = text
        .parse::<u32>()
        .map_err(|_| CliAppError::PlatformUnavailable)?;
    Ok(NativeInstallPlatform::Launchd {
        user_id,
        launchctl: "/bin/launchctl".to_string(),
    })
}

#[cfg(target_os = "linux")]
fn native_install_platform() -> Result<NativeInstallPlatform, CliAppError> {
    Ok(NativeInstallPlatform::SystemdUser {
        systemctl: "/usr/bin/systemctl".to_string(),
    })
}

#[cfg(windows)]
fn native_install_platform() -> Result<NativeInstallPlatform, CliAppError> {
    let app_data = os_text(env::var_os("APPDATA").ok_or(CliAppError::PlatformUnavailable)?)?;
    let system_root = os_text(env::var_os("SystemRoot").ok_or(CliAppError::PlatformUnavailable)?)?;
    Ok(NativeInstallPlatform::WindowsTaskScheduler {
        app_data,
        schtasks: join_windows(&system_root, r"System32\schtasks.exe"),
    })
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn native_install_platform() -> Result<NativeInstallPlatform, CliAppError> {
    Err(CliAppError::UnsupportedPlatform)
}

#[cfg(unix)]
fn platform_home() -> Option<OsString> {
    env::var_os("HOME")
}

#[cfg(windows)]
fn platform_home() -> Option<OsString> {
    env::var_os("USERPROFILE")
}

#[cfg(not(any(unix, windows)))]
fn platform_home() -> Option<OsString> {
    None
}

fn os_text(value: OsString) -> Result<String, CliAppError> {
    value
        .into_string()
        .map_err(|_| CliAppError::PlatformUnavailable)
}

/// Stable top-level CLI failure that never includes secrets or adapter payloads.
#[derive(Debug)]
pub enum CliAppError {
    /// Argv was not valid Unicode for the declarative parser.
    InvalidInvocation,
    /// The current user's home environment was unavailable.
    HomeUnavailable,
    /// The running CLI path or its sibling daemon path was unavailable.
    CurrentExecutableUnavailable,
    /// Required native per-user platform values were unavailable.
    PlatformUnavailable,
    /// The selected target has no supported native daemon installer.
    UnsupportedPlatform,
    /// A configured home-relative path could not be resolved.
    ConfigPathUnavailable,
    /// Declarative parsing, dispatch, or rendering failed.
    Core(CliError),
    /// Configuration loading failed.
    Daemon(ChiefDaemonError),
    /// Local operator credential loading failed.
    Credential(CredentialFileError),
    /// Authenticated WebSocket client setup or exchange failed.
    Client(DaemonClientError),
    /// Native daemon publication or registration failed.
    Install(InstallError),
    /// Public stdout output failed.
    OutputUnavailable,
    /// `[vault] kek_path` is not configured, so there is no vault to write.
    VaultNotConfigured,
    /// `vault put` was run with an interactive terminal on stdin.
    SecretInputIsTerminal,
    /// The secret could not be read from stdin.
    SecretInputUnavailable,
    /// The secret on stdin is larger than a sealed record can hold.
    SecretTooLarge,
    /// The sealed secret store refused the operation.
    Vault(StoreError),
    /// The wall clock was unavailable for the record's rotation time.
    ClockUnavailable,
}

impl Display for CliAppError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidInvocation => "chief CLI: invalid invocation",
            Self::HomeUnavailable => "chief CLI: home directory unavailable",
            Self::CurrentExecutableUnavailable => "chief CLI: executable path unavailable",
            Self::PlatformUnavailable => "chief CLI: platform values unavailable",
            Self::UnsupportedPlatform => "chief CLI: unsupported platform",
            Self::ConfigPathUnavailable => "chief CLI: configured path unavailable",
            Self::Core(_) => "chief CLI: command failed",
            Self::Daemon(_) => "chief CLI: configuration unavailable",
            Self::Credential(_) => "chief CLI: credential unavailable",
            Self::Client(_) => "chief CLI: daemon connection failed",
            Self::Install(_) => "chief CLI: daemon installation failed",
            Self::OutputUnavailable => "chief CLI: output unavailable",
            Self::VaultNotConfigured => {
                "chief CLI: no vault configured; set [vault] kek_path to an owner-only 32-byte key file"
            }
            Self::SecretInputIsTerminal => {
                "chief CLI: refusing to read a secret from a terminal, which would echo it; pipe it on stdin"
            }
            Self::SecretInputUnavailable => "chief CLI: could not read the secret from stdin",
            Self::SecretTooLarge => "chief CLI: secret is larger than 64 KiB",
            Self::Vault(_) => "chief CLI: vault operation failed",
            Self::ClockUnavailable => "chief CLI: wall clock unavailable",
        })
    }
}

impl std::error::Error for CliAppError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Core(error) => Some(error),
            Self::Daemon(error) => Some(error),
            Self::Credential(error) => Some(error),
            Self::Client(error) => Some(error),
            Self::Install(error) => Some(error),
            Self::Vault(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
