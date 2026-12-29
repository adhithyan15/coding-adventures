use core::str::FromStr;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::format;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::string::{String, ToString};
use std::thread;
use std::time::{Duration, Instant};
use std::vec::Vec;

use board_vm_host::port_path::{upload_report, Refused, UploadReport};
use board_vm_serial::{
    available_ports, touch_arduino_bootloader_with_timing, SerialPortInfo, SerialPortType,
};

use crate::arduino_usb_link::{
    ARDUINO_ARM_AR_ENV_VAR, ARDUINO_ARM_COMPAT_ROOT_ENV_VAR, ARDUINO_ARM_GCC_ENV_VAR,
    ARDUINO_ARM_GXX_ENV_VAR, ARDUINO_CORE_ENV_VAR, ARDUINO_USB_LINK_ENV_VAR,
    UNO_R4_WIFI_BOOTLOADER_USB_PID, UNO_R4_WIFI_FQBN, UNO_R4_WIFI_RUNTIME_USB_PID,
    UNO_R4_WIFI_RUNTIME_USB_VID,
};

pub const SERIAL_USB_SERVER_BIN: &str = "uno-r4-wifi-serialusb-server";
pub const TARGET_TRIPLE: &str = "thumbv7em-none-eabihf";
pub const FIRMWARE_PACKAGE: &str = "board-vm-uno-r4-firmware";
pub const DEFAULT_BAUD_RATE: u32 = 115_200;
pub const DEFAULT_TIMEOUT_MS: u64 = 1_000;
pub const DEFAULT_BOOTLOADER_TOUCH_TIMEOUT_MS: u64 = 250;
pub const DEFAULT_BOOTLOADER_TOUCH_SETTLE_MS: u64 = 1_500;
pub const DEFAULT_BOOTLOADER_PORT_WAIT_MS: u64 = 5_000;
pub const DEFAULT_BOOTLOADER_PORT_POLL_MS: u64 = 100;
pub const ARDUINO_BOSSAC_PATH_ENV_VAR: &str = "BOARD_VM_UNO_R4_BOSSAC_PATH";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
}

impl CommandSpec {
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            env: Vec::new(),
        }
    }

    pub fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn arg_path(mut self, path: &Path) -> Self {
        self.args.push(path.as_os_str().to_os_string());
        self
    }

    pub fn env(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((name.into(), value.into()));
        self
    }

    pub fn env_path(mut self, name: impl Into<OsString>, value: &Path) -> Self {
        self.env
            .push((name.into(), value.as_os_str().to_os_string()));
        self
    }

    pub fn to_command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        for (name, value) in &self.env {
            command.env(name, value);
        }
        command
    }

    pub fn shell_line(&self) -> String {
        let mut parts = Vec::new();
        for (name, value) in &self.env {
            parts.push(format!(
                "{}={}",
                shell_escape(name.as_os_str()),
                shell_escape(value.as_os_str())
            ));
        }
        parts.push(shell_escape(self.program.as_os_str()));
        for arg in &self.args {
            parts.push(shell_escape(arg.as_os_str()));
        }
        parts.join(" ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialUsbArtifactOptions {
    pub arduino_core: Option<PathBuf>,
    pub rustc: Option<PathBuf>,
    pub arm_gcc: Option<PathBuf>,
    pub arm_gxx: Option<PathBuf>,
    pub arm_ar: Option<PathBuf>,
    pub arm_compat_root: Option<PathBuf>,
    pub bossac_path: Option<PathBuf>,
    pub target_dir: PathBuf,
    pub objcopy: PathBuf,
    pub arduino_cli: PathBuf,
    pub release: bool,
    pub port: Option<String>,
    pub upload: bool,
    pub touch_bootloader: bool,
    pub bootloader_touch_timeout_ms: u64,
    pub bootloader_touch_settle_ms: u64,
    pub bootloader_port_wait_ms: u64,
    pub smoke: bool,
    pub smoke_baud_rate: u32,
    pub smoke_timeout_ms: u64,
}

impl Default for SerialUsbArtifactOptions {
    fn default() -> Self {
        Self {
            arduino_core: env::var_os(ARDUINO_CORE_ENV_VAR).map(PathBuf::from),
            rustc: env::var_os("RUSTC").map(PathBuf::from),
            arm_gcc: env::var_os(ARDUINO_ARM_GCC_ENV_VAR).map(PathBuf::from),
            arm_gxx: env::var_os(ARDUINO_ARM_GXX_ENV_VAR).map(PathBuf::from),
            arm_ar: env::var_os(ARDUINO_ARM_AR_ENV_VAR).map(PathBuf::from),
            arm_compat_root: env::var_os(ARDUINO_ARM_COMPAT_ROOT_ENV_VAR).map(PathBuf::from),
            bossac_path: env::var_os(ARDUINO_BOSSAC_PATH_ENV_VAR).map(PathBuf::from),
            target_dir: PathBuf::from("target"),
            objcopy: PathBuf::from("llvm-objcopy"),
            arduino_cli: PathBuf::from("arduino-cli"),
            release: true,
            port: None,
            upload: false,
            touch_bootloader: true,
            bootloader_touch_timeout_ms: DEFAULT_BOOTLOADER_TOUCH_TIMEOUT_MS,
            bootloader_touch_settle_ms: DEFAULT_BOOTLOADER_TOUCH_SETTLE_MS,
            bootloader_port_wait_ms: DEFAULT_BOOTLOADER_PORT_WAIT_MS,
            smoke: false,
            smoke_baud_rate: DEFAULT_BAUD_RATE,
            smoke_timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }
}

impl SerialUsbArtifactOptions {
    pub fn fill_host_defaults(&mut self) {
        if self.rustc.is_none() {
            self.rustc = resolve_rustup_stable_rustc();
        }

        if self.arm_gcc.is_none() {
            self.arm_gcc = find_on_path("arm-none-eabi-gcc");
        }
        if self.arm_gxx.is_none() {
            self.arm_gxx = find_on_path("arm-none-eabi-g++");
        }
        if self.arm_ar.is_none() {
            self.arm_ar = find_on_path("arm-none-eabi-ar");
        }

        if self.arm_compat_root.is_none() {
            self.arm_compat_root = self
                .arduino_core
                .as_deref()
                .and_then(arduino_arm_compat_root_from_core);
        }

        if self.bossac_path.is_none() {
            self.bossac_path = self
                .arduino_core
                .as_deref()
                .and_then(arduino_bossac_root_from_core);
        }
    }

    pub fn profile_dir(&self) -> &'static str {
        if self.release {
            "release"
        } else {
            "debug"
        }
    }

    pub fn elf_path(&self) -> PathBuf {
        self.target_dir
            .join(TARGET_TRIPLE)
            .join(self.profile_dir())
            .join(SERIAL_USB_SERVER_BIN)
    }

    pub fn bin_path(&self) -> PathBuf {
        self.elf_path().with_extension("bin")
    }

    pub fn command_plan(&self) -> Result<Vec<CommandSpec>, ArtifactCliError> {
        let mut commands = Vec::new();
        commands.push(self.build_command());
        commands.push(self.objcopy_command());

        if self.upload {
            commands.push(self.upload_command()?);
        }

        if self.smoke {
            commands.push(self.smoke_command()?);
        }

        Ok(commands)
    }

    pub fn build_command(&self) -> CommandSpec {
        let mut command = CommandSpec::new("rustup")
            .arg("run")
            .arg("stable")
            .arg("cargo")
            .arg("build")
            .arg("--target")
            .arg(TARGET_TRIPLE)
            .arg("-p")
            .arg(FIRMWARE_PACKAGE)
            .arg("--bin")
            .arg(SERIAL_USB_SERVER_BIN)
            .env(ARDUINO_USB_LINK_ENV_VAR, "1");

        if self.release {
            command = command.arg("--release");
        }

        if let Some(core) = &self.arduino_core {
            command = command.env_path(ARDUINO_CORE_ENV_VAR, core);
        }
        if let Some(rustc) = &self.rustc {
            command = command.env_path("RUSTC", rustc);
        }
        if let Some(gcc) = &self.arm_gcc {
            command = command.env_path(ARDUINO_ARM_GCC_ENV_VAR, gcc);
        }
        if let Some(gxx) = &self.arm_gxx {
            command = command.env_path(ARDUINO_ARM_GXX_ENV_VAR, gxx);
        }
        if let Some(ar) = &self.arm_ar {
            command = command.env_path(ARDUINO_ARM_AR_ENV_VAR, ar);
        }
        if let Some(root) = &self.arm_compat_root {
            command = command.env_path(ARDUINO_ARM_COMPAT_ROOT_ENV_VAR, root);
        }

        command
    }

    pub fn objcopy_command(&self) -> CommandSpec {
        CommandSpec::new(self.objcopy.as_os_str().to_os_string())
            .arg("-O")
            .arg("binary")
            .arg_path(&self.elf_path())
            .arg_path(&self.bin_path())
    }

    pub fn upload_command(&self) -> Result<CommandSpec, ArtifactCliError> {
        let port = self.upload_port()?;
        Ok(self.upload_command_for_port(port))
    }

    pub fn upload_command_for_port(&self, port: &str) -> CommandSpec {
        let mut command = CommandSpec::new(self.arduino_cli.as_os_str().to_os_string())
            .arg("upload")
            .arg("-p")
            .arg(port)
            .arg("-b")
            .arg(UNO_R4_WIFI_FQBN)
            .arg("-i")
            .arg_path(&self.bin_path());

        if let Some(path) = &self.bossac_path {
            let path = bossac_upload_property_path(path);
            command = command.arg("--upload-property").arg(format!(
                "runtime.tools.bossac-1.9.1-arduino5.path={}",
                path.display()
            ));
        }

        command
    }

    pub fn upload_port(&self) -> Result<&str, ArtifactCliError> {
        self.port.as_deref().ok_or(ArtifactCliError::MissingPort(
            "--port is required with --upload",
        ))
    }

    pub fn touch_bootloader_port(&self, port: &str) -> Result<String, ArtifactCliError> {
        let before = serial_ports()?;
        touch_arduino_bootloader_with_timing(
            port,
            Duration::from_millis(self.bootloader_touch_timeout_ms),
            Duration::from_millis(self.bootloader_touch_settle_ms),
        )
        .map_err(|error| ArtifactCliError::BootloaderTouch(error.to_string()))?;
        wait_for_bootloader_port(
            port,
            &before,
            Duration::from_millis(self.bootloader_port_wait_ms),
            Duration::from_millis(DEFAULT_BOOTLOADER_PORT_POLL_MS),
        )
    }

    pub fn smoke_command(&self) -> Result<CommandSpec, ArtifactCliError> {
        let port = self.port.as_ref().ok_or(ArtifactCliError::MissingPort(
            "--port is required with --smoke",
        ))?;

        Ok(self.smoke_command_for_port(port))
    }

    pub fn smoke_command_for_port(&self, port: &str) -> CommandSpec {
        CommandSpec::new("cargo")
            .arg("run")
            .arg("-p")
            .arg("board-vm-cli")
            .arg("--bin")
            .arg("board-vm")
            .arg("--")
            .arg("smoke")
            .arg("--port")
            .arg(port)
            .arg("--baud")
            .arg(self.smoke_baud_rate.to_string())
            .arg("--timeout-ms")
            .arg(self.smoke_timeout_ms.to_string())
    }

    pub fn smoke_port_after_upload_output(
        &self,
        upload_output: &str,
        windows: bool,
        warn: &mut dyn FnMut(&str),
    ) -> Result<String, ArtifactCliError> {
        let user_port = self.port.as_deref();
        match parse_new_upload_port(upload_output, user_port, windows) {
            Ok(Some(port)) => return Ok(port),
            Ok(None) => {}
            Err(refusal) => warn(&refusal),
        }

        self.port.clone().ok_or(ArtifactCliError::MissingPort(
            "--port is required with --smoke",
        ))
    }
}

/// The port Arduino CLI says to open after an upload; the rule for what is
/// believed is [`board_vm_host::port_path::upload_report`].  `Err` is the line
/// to show for a report that was refused.
pub fn parse_new_upload_port(
    output: &str,
    user_port: Option<&str>,
    windows: bool,
) -> Result<Option<String>, String> {
    match upload_report(output, user_port, windows) {
        UploadReport::Silent => Ok(None),
        UploadReport::Port(port) => Ok(Some(port.to_string())),
        UploadReport::Refused(reported) => Err(Refused {
            reported,
            kept: user_port,
        }
        .to_string()),
    }
}

pub fn choose_bootloader_port(
    requested: &str,
    before: &[SerialPortInfo],
    after: &[SerialPortInfo],
) -> Option<String> {
    let is_new = |port: &SerialPortInfo| {
        !before
            .iter()
            .any(|candidate| candidate.port_name == port.port_name)
    };

    after
        .iter()
        .find(|port| port.port_name == requested && is_uno_r4_bootloader_port(port))
        .or_else(|| {
            after
                .iter()
                .find(|port| is_new(port) && is_uno_r4_bootloader_port(port))
        })
        .or_else(|| {
            after.iter().find(|port| {
                is_new(port) && port.port_name.contains("usbmodem") && !is_uno_r4_runtime_port(port)
            })
        })
        .or_else(|| {
            after
                .iter()
                .find(|port| is_new(port) && !is_uno_r4_runtime_port(port))
        })
        .map(|port| port.port_name.clone())
}

fn wait_for_bootloader_port(
    requested: &str,
    before: &[SerialPortInfo],
    wait: Duration,
    poll: Duration,
) -> Result<String, ArtifactCliError> {
    let deadline = Instant::now() + wait;
    loop {
        let after = serial_ports()?;
        if let Some(port) = choose_bootloader_port(requested, before, &after) {
            return Ok(port);
        }
        if Instant::now() >= deadline {
            return Err(ArtifactCliError::BootloaderPortTimeout {
                port: requested.to_string(),
                wait_ms: wait.as_millis(),
            });
        }
        thread::sleep(poll);
    }
}

fn serial_ports() -> Result<Vec<SerialPortInfo>, ArtifactCliError> {
    available_ports().map_err(|error| ArtifactCliError::BootloaderPortList(error.to_string()))
}

fn is_uno_r4_bootloader_port(port: &SerialPortInfo) -> bool {
    matches!(
        &port.port_type,
        SerialPortType::UsbPort(usb)
            if usb.vid == UNO_R4_WIFI_RUNTIME_USB_VID
                && usb.pid == UNO_R4_WIFI_BOOTLOADER_USB_PID
    )
}

fn is_uno_r4_runtime_port(port: &SerialPortInfo) -> bool {
    matches!(
        &port.port_type,
        SerialPortType::UsbPort(usb)
            if usb.vid == UNO_R4_WIFI_RUNTIME_USB_VID
                && usb.pid == UNO_R4_WIFI_RUNTIME_USB_PID
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialUsbArtifactRun {
    pub options: SerialUsbArtifactOptions,
    pub print_only: bool,
}

// `Run` carries the full parsed CLI run while `Help` is a unit; boxing `Run`
// would churn all match sites for a small stack-size win, so allow the spread.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactInvocation {
    Run(SerialUsbArtifactRun),
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactCliError {
    MissingValue(&'static str),
    MissingPort(&'static str),
    InvalidNumber { option: &'static str, value: String },
    BootloaderTouch(String),
    BootloaderPortList(String),
    BootloaderPortTimeout { port: String, wait_ms: u128 },
    UnknownOption(String),
}

impl fmt::Display for ArtifactCliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingValue(option) => write!(f, "missing value for {option}"),
            Self::MissingPort(message) => write!(f, "{message}"),
            Self::InvalidNumber { option, value } => {
                write!(f, "invalid numeric value for {option}: {value}")
            }
            Self::BootloaderTouch(error) => write!(f, "bootloader touch failed: {error}"),
            Self::BootloaderPortList(error) => write!(f, "bootloader port listing failed: {error}"),
            Self::BootloaderPortTimeout { port, wait_ms } => write!(
                f,
                "bootloader port did not appear after touching {port}; waited {wait_ms}ms for UNO R4 WiFi USB VID 0x{UNO_R4_WIFI_RUNTIME_USB_VID:04X} PID 0x{UNO_R4_WIFI_BOOTLOADER_USB_PID:04X}"
            ),
            Self::UnknownOption(option) => write!(f, "unknown option: {option}"),
        }
    }
}

impl std::error::Error for ArtifactCliError {}

pub fn parse_artifact_args<I, S>(
    args: I,
    defaults: SerialUsbArtifactOptions,
) -> Result<ArtifactInvocation, ArtifactCliError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut args = args.into_iter().map(Into::into);
    let mut options = defaults;
    let mut print_only = false;

    while let Some(option) = args.next() {
        match option.as_str() {
            "--help" | "-h" => return Ok(ArtifactInvocation::Help),
            "--core" => {
                options.arduino_core = Some(PathBuf::from(next_value(&mut args, "--core")?));
            }
            "--rustc" => {
                options.rustc = Some(PathBuf::from(next_value(&mut args, "--rustc")?));
            }
            "--arm-toolchain-bin" => {
                let bin_dir = PathBuf::from(next_value(&mut args, "--arm-toolchain-bin")?);
                options.arm_gcc = Some(bin_dir.join(executable_name("arm-none-eabi-gcc")));
                options.arm_gxx = Some(bin_dir.join(executable_name("arm-none-eabi-g++")));
                options.arm_ar = Some(bin_dir.join(executable_name("arm-none-eabi-ar")));
            }
            "--arm-gcc" => {
                options.arm_gcc = Some(PathBuf::from(next_value(&mut args, "--arm-gcc")?));
            }
            "--arm-gxx" => {
                options.arm_gxx = Some(PathBuf::from(next_value(&mut args, "--arm-gxx")?));
            }
            "--arm-ar" => {
                options.arm_ar = Some(PathBuf::from(next_value(&mut args, "--arm-ar")?));
            }
            "--arm-compat-root" => {
                options.arm_compat_root =
                    Some(PathBuf::from(next_value(&mut args, "--arm-compat-root")?));
            }
            "--target-dir" => {
                options.target_dir = PathBuf::from(next_value(&mut args, "--target-dir")?);
            }
            "--objcopy" => {
                options.objcopy = PathBuf::from(next_value(&mut args, "--objcopy")?);
            }
            "--arduino-cli" => {
                options.arduino_cli = PathBuf::from(next_value(&mut args, "--arduino-cli")?);
            }
            "--bossac-path" => {
                options.bossac_path = Some(PathBuf::from(next_value(&mut args, "--bossac-path")?));
            }
            "--port" | "-p" => {
                options.port = Some(next_value(&mut args, "--port")?);
            }
            "--baud" => {
                options.smoke_baud_rate = parse_number(next_value(&mut args, "--baud")?, "--baud")?;
            }
            "--timeout-ms" => {
                options.smoke_timeout_ms =
                    parse_number(next_value(&mut args, "--timeout-ms")?, "--timeout-ms")?;
            }
            "--bootloader-touch-timeout-ms" => {
                options.bootloader_touch_timeout_ms = parse_number(
                    next_value(&mut args, "--bootloader-touch-timeout-ms")?,
                    "--bootloader-touch-timeout-ms",
                )?;
            }
            "--bootloader-touch-settle-ms" => {
                options.bootloader_touch_settle_ms = parse_number(
                    next_value(&mut args, "--bootloader-touch-settle-ms")?,
                    "--bootloader-touch-settle-ms",
                )?;
            }
            "--bootloader-port-wait-ms" => {
                options.bootloader_port_wait_ms = parse_number(
                    next_value(&mut args, "--bootloader-port-wait-ms")?,
                    "--bootloader-port-wait-ms",
                )?;
            }
            "--debug" => options.release = false,
            "--upload" => options.upload = true,
            "--no-bootloader-touch" => options.touch_bootloader = false,
            "--smoke" => options.smoke = true,
            "--print-only" => print_only = true,
            other => return Err(ArtifactCliError::UnknownOption(other.to_string())),
        }
    }

    Ok(ArtifactInvocation::Run(SerialUsbArtifactRun {
        options,
        print_only,
    }))
}

pub fn usage() -> &'static str {
    "usage:\n  uno-r4-wifi-serialusb-artifact [--core <arduino-core>] [--rustc <path>] [--arm-toolchain-bin <dir>] [--arm-gcc <path>] [--arm-gxx <path>] [--arm-ar <path>] [--arm-compat-root <dir>] [--target-dir <dir>] [--objcopy <path>] [--arduino-cli <path>] [--bossac-path <dir>] [--print-only] [--upload --port <bootloader-or-runtime-port>] [--no-bootloader-touch] [--bootloader-touch-timeout-ms <ms>] [--bootloader-touch-settle-ms <ms>] [--bootloader-port-wait-ms <ms>] [--smoke --port <serial-port>] [--baud <rate>] [--timeout-ms <ms>]"
}

pub fn resolve_rust_llvm_objcopy() -> Option<PathBuf> {
    let rustc_output = Command::new("rustup")
        .arg("which")
        .arg("--toolchain")
        .arg("stable")
        .arg("rustc")
        .output()
        .ok()?;
    if !rustc_output.status.success() {
        return None;
    }

    let rustc_path = String::from_utf8_lossy(&rustc_output.stdout)
        .trim()
        .to_string();
    let version_output = Command::new(&rustc_path).arg("-vV").output().ok()?;
    if !version_output.status.success() {
        return None;
    }

    let version = String::from_utf8_lossy(&version_output.stdout);
    let host = detect_host_triple(&version)?;
    let objcopy = rust_llvm_objcopy_path_from_rustc(Path::new(&rustc_path), &host)?;
    objcopy.exists().then_some(objcopy)
}

pub fn resolve_rustup_stable_rustc() -> Option<PathBuf> {
    let output = Command::new("rustup")
        .arg("which")
        .arg("--toolchain")
        .arg("stable")
        .arg("rustc")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

pub fn find_on_path(program: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths)
        .map(|dir| dir.join(executable_name(program)))
        .find(|candidate| candidate.exists())
}

pub fn arduino_arm_compat_root_from_core(core_dir: &Path) -> Option<PathBuf> {
    let packages_dir = core_dir.ancestors().nth(4)?;
    let root = packages_dir
        .join("arduino/tools/arm-none-eabi-gcc")
        .join("7-2017q4");
    root.exists().then_some(root)
}

pub fn arduino_bossac_root_from_core(core_dir: &Path) -> Option<PathBuf> {
    let packages_dir = core_dir.ancestors().nth(4)?;
    let root = packages_dir
        .join("arduino/tools/bossac")
        .join("1.9.1-arduino5");
    root.exists().then_some(root)
}

pub fn bossac_upload_property_path(path: &Path) -> PathBuf {
    match path.file_name().and_then(OsStr::to_str) {
        Some("bossac") | Some("bossac.exe") => path.parent().unwrap_or(path).to_path_buf(),
        _ => path.to_path_buf(),
    }
}

pub fn detect_host_triple(rustc_verbose_version: &str) -> Option<String> {
    rustc_verbose_version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .map(ToString::to_string)
}

pub fn rust_llvm_objcopy_path_from_rustc(rustc_path: &Path, host: &str) -> Option<PathBuf> {
    let toolchain_root = rustc_path.parent()?.parent()?;
    Some(
        toolchain_root
            .join("lib")
            .join("rustlib")
            .join(host)
            .join("bin")
            .join(executable_name("llvm-objcopy")),
    )
}

fn next_value<I>(args: &mut I, option: &'static str) -> Result<String, ArtifactCliError>
where
    I: Iterator<Item = String>,
{
    args.next().ok_or(ArtifactCliError::MissingValue(option))
}

fn parse_number<T>(value: String, option: &'static str) -> Result<T, ArtifactCliError>
where
    T: FromStr,
{
    value
        .parse::<T>()
        .map_err(|_| ArtifactCliError::InvalidNumber { option, value })
}

fn executable_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn shell_escape(value: &OsStr) -> String {
    let value = value.to_string_lossy();
    if value.chars().all(|ch| {
        ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/' | ':' | '=' | '+')
    }) {
        return value.to_string();
    }

    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use board_vm_serial::UsbPortInfo;
    use std::ffi::OsString;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};
    use std::vec;

    fn options() -> SerialUsbArtifactOptions {
        SerialUsbArtifactOptions {
            arduino_core: Some(PathBuf::from("/arduino/renesas_uno/1.5.3")),
            rustc: Some(PathBuf::from("/rustup/stable/bin/rustc")),
            arm_gcc: Some(PathBuf::from("/opt/toolchain/bin/arm-none-eabi-gcc")),
            arm_gxx: Some(PathBuf::from("/opt/toolchain/bin/arm-none-eabi-g++")),
            arm_ar: Some(PathBuf::from("/opt/toolchain/bin/arm-none-eabi-ar")),
            arm_compat_root: Some(PathBuf::from("/arduino/tools/arm-none-eabi-gcc/7-2017q4")),
            bossac_path: Some(PathBuf::from("/tmp/arduino-bossa/bin")),
            target_dir: PathBuf::from("target"),
            objcopy: PathBuf::from("/rust/llvm-objcopy"),
            arduino_cli: PathBuf::from("arduino-cli"),
            release: true,
            port: None,
            upload: false,
            touch_bootloader: true,
            bootloader_touch_timeout_ms: DEFAULT_BOOTLOADER_TOUCH_TIMEOUT_MS,
            bootloader_touch_settle_ms: DEFAULT_BOOTLOADER_TOUCH_SETTLE_MS,
            bootloader_port_wait_ms: DEFAULT_BOOTLOADER_PORT_WAIT_MS,
            smoke: false,
            smoke_baud_rate: DEFAULT_BAUD_RATE,
            smoke_timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }

    /// Build the expected text of a relative path the way the planner does, so
    /// the assertion holds on Windows (`\\` separators) as well as Unix.
    fn native_path(parts: &[&str]) -> String {
        parts
            .iter()
            .collect::<PathBuf>()
            .to_string_lossy()
            .into_owned()
    }

    /// The expected tool path: `dir` joined with `name` plus the host's
    /// executable suffix (`.exe` on Windows, empty elsewhere).
    fn native_tool(dir: &str, name: &str) -> PathBuf {
        Path::new(dir).join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    }

    fn args(command: &CommandSpec) -> Vec<String> {
        command
            .args
            .iter()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect()
    }

    fn unique_temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!(
            "board-vm-uno-r4-firmware-{name}-{}-{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn unknown_port(name: &str) -> SerialPortInfo {
        SerialPortInfo {
            port_name: name.to_string(),
            port_type: SerialPortType::Unknown,
        }
    }

    fn usb_port(name: &str, vid: u16, pid: u16) -> SerialPortInfo {
        SerialPortInfo {
            port_name: name.to_string(),
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid,
                pid,
                serial_number: None,
                manufacturer: None,
                product: None,
            }),
        }
    }

    #[test]
    fn plans_release_build_with_the_arduino_usb_link_enabled() {
        let commands = options().command_plan().unwrap();
        let build = &commands[0];

        assert_eq!(build.program, OsString::from("rustup"));
        assert_eq!(
            args(build),
            [
                "run",
                "stable",
                "cargo",
                "build",
                "--target",
                TARGET_TRIPLE,
                "-p",
                FIRMWARE_PACKAGE,
                "--bin",
                SERIAL_USB_SERVER_BIN,
                "--release",
            ]
        );
        assert!(build.env.contains(&(
            OsString::from(ARDUINO_USB_LINK_ENV_VAR),
            OsString::from("1")
        )));
        assert!(build.env.contains(&(
            OsString::from(ARDUINO_CORE_ENV_VAR),
            OsString::from("/arduino/renesas_uno/1.5.3")
        )));
        assert!(build.env.contains(&(
            OsString::from("RUSTC"),
            OsString::from("/rustup/stable/bin/rustc")
        )));
        assert!(build.env.contains(&(
            OsString::from(ARDUINO_ARM_GCC_ENV_VAR),
            OsString::from("/opt/toolchain/bin/arm-none-eabi-gcc")
        )));
        assert!(build.env.contains(&(
            OsString::from(ARDUINO_ARM_GXX_ENV_VAR),
            OsString::from("/opt/toolchain/bin/arm-none-eabi-g++")
        )));
        assert!(build.env.contains(&(
            OsString::from(ARDUINO_ARM_AR_ENV_VAR),
            OsString::from("/opt/toolchain/bin/arm-none-eabi-ar")
        )));
        assert!(build.env.contains(&(
            OsString::from(ARDUINO_ARM_COMPAT_ROOT_ENV_VAR),
            OsString::from("/arduino/tools/arm-none-eabi-gcc/7-2017q4")
        )));
    }

    #[test]
    fn plans_objcopy_from_serialusb_elf_to_bootloader_bin() {
        let commands = options().command_plan().unwrap();
        let objcopy = &commands[1];

        assert_eq!(objcopy.program, OsString::from("/rust/llvm-objcopy"));
        assert_eq!(
            args(objcopy),
            [
                "-O",
                "binary",
                &native_path(&[
                    "target",
                    "thumbv7em-none-eabihf",
                    "release",
                    "uno-r4-wifi-serialusb-server"
                ]),
                &native_path(&[
                    "target",
                    "thumbv7em-none-eabihf",
                    "release",
                    "uno-r4-wifi-serialusb-server.bin"
                ]),
            ]
        );
    }

    #[test]
    fn upload_and_smoke_steps_target_the_uno_r4_wifi_port() {
        let mut options = options();
        options.port = Some("/dev/cu.usbmodem-test".to_string());
        options.upload = true;
        options.smoke = true;

        let commands = options.command_plan().unwrap();

        assert_eq!(
            args(&commands[2]),
            [
                "upload",
                "-p",
                "/dev/cu.usbmodem-test",
                "-b",
                UNO_R4_WIFI_FQBN,
                "-i",
                &native_path(&[
                    "target",
                    "thumbv7em-none-eabihf",
                    "release",
                    "uno-r4-wifi-serialusb-server.bin"
                ]),
                "--upload-property",
                "runtime.tools.bossac-1.9.1-arduino5.path=/tmp/arduino-bossa/bin",
            ]
        );
        assert_eq!(
            args(&commands[3]),
            [
                "run",
                "-p",
                "board-vm-cli",
                "--bin",
                "board-vm",
                "--",
                "smoke",
                "--port",
                "/dev/cu.usbmodem-test",
                "--baud",
                "115200",
                "--timeout-ms",
                "1000",
            ]
        );
    }

    #[test]
    fn fill_host_defaults_discovers_arduino_packaged_bossac_from_core() {
        let root = unique_temp_dir("bossac");
        let core = root.join("packages/arduino/hardware/renesas_uno/1.5.3");
        let bossac = root.join("packages/arduino/tools/bossac/1.9.1-arduino5");
        fs::create_dir_all(&core).unwrap();
        fs::create_dir_all(&bossac).unwrap();

        let mut options = options();
        options.arduino_core = Some(core);
        options.bossac_path = None;
        options.fill_host_defaults();

        assert_eq!(options.bossac_path, Some(bossac));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn upload_command_accepts_a_bossac_binary_path() {
        let mut options = options();
        options.bossac_path = Some(PathBuf::from(
            "/Arduino15/packages/arduino/tools/bossac/1.9.1-arduino5/bossac",
        ));

        let command = options.upload_command_for_port("/dev/cu.usbmodem-test");

        assert_eq!(
            args(&command),
            [
                "upload",
                "-p",
                "/dev/cu.usbmodem-test",
                "-b",
                UNO_R4_WIFI_FQBN,
                "-i",
                &native_path(&["target", "thumbv7em-none-eabihf", "release", "uno-r4-wifi-serialusb-server.bin"]),
                "--upload-property",
                "runtime.tools.bossac-1.9.1-arduino5.path=/Arduino15/packages/arduino/tools/bossac/1.9.1-arduino5",
            ]
        );
    }

    #[test]
    fn parses_new_upload_port_from_arduino_cli_output() {
        assert_eq!(
            parse_new_upload_port(
                "Sketch uses 30720 bytes.\nNew upload port: /dev/cu.usbmodem1101 (serial)\n",
                None,
                false
            ),
            Ok(Some("/dev/cu.usbmodem1101".to_string()))
        );
        assert_eq!(
            parse_new_upload_port(
                "New upload port: /dev/cu.usbmodemFAKE0000000001 (serial)\n\
                 New upload port: /dev/cu.usbmodem1101 (serial)\n",
                None,
                false
            ),
            Ok(Some("/dev/cu.usbmodem1101".to_string()))
        );
        assert_eq!(
            parse_new_upload_port("No new serial port found.", None, false),
            Ok(None)
        );
    }

    #[test]
    fn smoke_after_upload_does_not_open_a_path_that_is_no_serial_port() {
        let mut options = options();
        options.port = Some("/dev/arduino".to_string());
        let mut warned = Vec::new();
        for reported in ["/dev/null", "/tmp/evil", "/dev/arduino"] {
            let port = options
                .smoke_port_after_upload_output(
                    &format!("New upload port: {reported} (serial)\n"),
                    false,
                    &mut |line| warned.push(line.to_string()),
                )
                .unwrap();
            assert_eq!(port, "/dev/arduino", "{reported}");
        }
        // One line for each refusal; the user's own port is not one.
        assert_eq!(warned.len(), 2, "{warned:?}");
        assert!(
            warned[0].ends_with("keeping \"/dev/arduino\""),
            "{warned:?}"
        );
    }

    #[test]
    fn smoke_after_upload_prefers_the_runtime_port_reported_by_arduino_cli() {
        let mut options = options();
        options.port = Some("/dev/cu.usbmodemFAKE0000000001".to_string());

        let port = options
            .smoke_port_after_upload_output(
                "Resetting board...\nNew upload port: /dev/cu.usbmodem1101 (serial)\n",
                false,
                &mut |_| {},
            )
            .unwrap();
        let smoke = options.smoke_command_for_port(&port);

        assert_eq!(port, "/dev/cu.usbmodem1101");
        assert_eq!(
            args(&smoke),
            [
                "run",
                "-p",
                "board-vm-cli",
                "--bin",
                "board-vm",
                "--",
                "smoke",
                "--port",
                "/dev/cu.usbmodem1101",
                "--baud",
                "115200",
                "--timeout-ms",
                "1000",
            ]
        );
    }

    #[test]
    fn smoke_after_upload_falls_back_to_the_requested_port_without_a_handoff() {
        let mut options = options();
        options.port = Some("/dev/cu.usbmodem1101".to_string());

        assert_eq!(
            options.smoke_port_after_upload_output("No new upload port found.", false, &mut |_| {}),
            Ok("/dev/cu.usbmodem1101".to_string())
        );
    }

    #[test]
    fn bootloader_port_selection_prefers_new_usbmodem_ports() {
        let before = vec![
            unknown_port("/dev/cu.debug-console"),
            usb_port(
                "/dev/cu.usbmodem1101",
                UNO_R4_WIFI_RUNTIME_USB_VID,
                UNO_R4_WIFI_RUNTIME_USB_PID,
            ),
        ];
        let after = vec![
            unknown_port("/dev/cu.debug-console"),
            unknown_port("/dev/cu.usbserial-abc"),
            unknown_port("/dev/cu.usbmodem2201"),
        ];

        assert_eq!(
            choose_bootloader_port("/dev/cu.usbmodem1101", &before, &after),
            Some("/dev/cu.usbmodem2201".to_string())
        );
    }

    #[test]
    fn bootloader_port_selection_accepts_requested_port_when_it_is_bootloader() {
        let before = vec![usb_port(
            "/dev/cu.usbmodem1101",
            UNO_R4_WIFI_RUNTIME_USB_VID,
            UNO_R4_WIFI_RUNTIME_USB_PID,
        )];
        let after = vec![usb_port(
            "/dev/cu.usbmodem1101",
            UNO_R4_WIFI_RUNTIME_USB_VID,
            UNO_R4_WIFI_BOOTLOADER_USB_PID,
        )];

        assert_eq!(
            choose_bootloader_port("/dev/cu.usbmodem1101", &before, &after),
            Some("/dev/cu.usbmodem1101".to_string())
        );
    }

    #[test]
    fn bootloader_port_selection_rejects_unchanged_runtime_port() {
        let before = vec![usb_port(
            "/dev/cu.usbmodem1101",
            UNO_R4_WIFI_RUNTIME_USB_VID,
            UNO_R4_WIFI_RUNTIME_USB_PID,
        )];
        let after = before.clone();

        assert_eq!(
            choose_bootloader_port("/dev/cu.usbmodem1101", &before, &after),
            None
        );
    }

    #[test]
    fn bootloader_port_selection_rejects_new_runtime_identity() {
        let before = vec![usb_port(
            "/dev/cu.usbmodem1101",
            UNO_R4_WIFI_RUNTIME_USB_VID,
            UNO_R4_WIFI_RUNTIME_USB_PID,
        )];
        let after = vec![
            usb_port(
                "/dev/cu.usbmodem1101",
                UNO_R4_WIFI_RUNTIME_USB_VID,
                UNO_R4_WIFI_RUNTIME_USB_PID,
            ),
            usb_port(
                "/dev/cu.usbmodem2201",
                UNO_R4_WIFI_RUNTIME_USB_VID,
                UNO_R4_WIFI_RUNTIME_USB_PID,
            ),
        ];

        assert_eq!(
            choose_bootloader_port("/dev/cu.usbmodem1101", &before, &after),
            None
        );
    }

    #[test]
    fn upload_requires_a_port() {
        let mut options = options();
        options.upload = true;

        assert_eq!(
            options.command_plan().unwrap_err(),
            ArtifactCliError::MissingPort("--port is required with --upload")
        );
    }

    #[test]
    fn cli_parser_reports_missing_invalid_and_unknown_arguments() {
        assert_eq!(
            parse_artifact_args(["--core"], SerialUsbArtifactOptions::default()).unwrap_err(),
            ArtifactCliError::MissingValue("--core")
        );
        assert_eq!(
            parse_artifact_args(
                ["--timeout-ms", "invalid"],
                SerialUsbArtifactOptions::default()
            )
            .unwrap_err(),
            ArtifactCliError::InvalidNumber {
                option: "--timeout-ms",
                value: "invalid".to_string(),
            }
        );
        assert_eq!(
            parse_artifact_args(["--no-such-option"], SerialUsbArtifactOptions::default())
                .unwrap_err(),
            ArtifactCliError::UnknownOption("--no-such-option".to_string())
        );
    }

    #[test]
    fn command_preview_quotes_spaces_and_embedded_single_quotes() {
        let command = CommandSpec::new("/tool path/cli")
            .arg("arg with spaces")
            .arg("a'b")
            .env("ENV NAME", "value with ' quote");

        assert_eq!(
            command.shell_line(),
            r#"'ENV NAME'='value with '\'' quote' '/tool path/cli' 'arg with spaces' 'a'\''b'"#
        );
    }

    #[test]
    fn parses_print_upload_and_smoke_options() {
        let invocation = parse_artifact_args(
            [
                "--print-only",
                "--core",
                "/core",
                "--rustc",
                "/rustc",
                "--arm-toolchain-bin",
                "/native/bin",
                "--arm-compat-root",
                "/compat",
                "--target-dir",
                "out",
                "--objcopy",
                "/bin/llvm-objcopy",
                "--bossac-path",
                "/bossac/bin",
                "--port",
                "/dev/cu.usbmodem-test",
                "--upload",
                "--smoke",
                "--baud",
                "57600",
                "--timeout-ms",
                "250",
            ],
            SerialUsbArtifactOptions::default(),
        )
        .unwrap();

        let ArtifactInvocation::Run(run) = invocation else {
            panic!("expected run invocation");
        };

        assert!(run.print_only);
        assert_eq!(run.options.arduino_core, Some(PathBuf::from("/core")));
        assert_eq!(run.options.rustc, Some(PathBuf::from("/rustc")));
        assert_eq!(
            run.options.arm_gcc,
            Some(native_tool("/native/bin", "arm-none-eabi-gcc"))
        );
        assert_eq!(
            run.options.arm_gxx,
            Some(native_tool("/native/bin", "arm-none-eabi-g++"))
        );
        assert_eq!(
            run.options.arm_ar,
            Some(native_tool("/native/bin", "arm-none-eabi-ar"))
        );
        assert_eq!(run.options.arm_compat_root, Some(PathBuf::from("/compat")));
        assert_eq!(run.options.target_dir, PathBuf::from("out"));
        assert_eq!(run.options.objcopy, PathBuf::from("/bin/llvm-objcopy"));
        assert_eq!(run.options.bossac_path, Some(PathBuf::from("/bossac/bin")));
        assert_eq!(run.options.port, Some("/dev/cu.usbmodem-test".to_string()));
        assert!(run.options.upload);
        assert!(run.options.touch_bootloader);
        assert!(run.options.smoke);
        assert_eq!(run.options.smoke_baud_rate, 57_600);
        assert_eq!(run.options.smoke_timeout_ms, 250);
    }

    #[test]
    fn parses_bootloader_touch_overrides() {
        let invocation = parse_artifact_args(
            [
                "--upload",
                "--port",
                "/dev/cu.usbmodem-test",
                "--no-bootloader-touch",
                "--bootloader-touch-timeout-ms",
                "25",
                "--bootloader-touch-settle-ms",
                "50",
                "--bootloader-port-wait-ms",
                "75",
            ],
            SerialUsbArtifactOptions::default(),
        )
        .unwrap();

        let ArtifactInvocation::Run(run) = invocation else {
            panic!("expected run invocation");
        };

        assert!(run.options.upload);
        assert_eq!(run.options.port, Some("/dev/cu.usbmodem-test".to_string()));
        assert!(!run.options.touch_bootloader);
        assert_eq!(run.options.bootloader_touch_timeout_ms, 25);
        assert_eq!(run.options.bootloader_touch_settle_ms, 50);
        assert_eq!(run.options.bootloader_port_wait_ms, 75);
    }

    #[test]
    fn derives_rust_llvm_objcopy_from_rustc_path_and_host() {
        assert_eq!(
            detect_host_triple("rustc 1.90.0\nhost: aarch64-apple-darwin\nrelease: 1.90.0\n"),
            Some("aarch64-apple-darwin".to_string())
        );
        assert_eq!(
            rust_llvm_objcopy_path_from_rustc(
                Path::new("/toolchains/stable-aarch64-apple-darwin/bin/rustc"),
                "aarch64-apple-darwin",
            )
            .unwrap(),
            Path::new("/toolchains/stable-aarch64-apple-darwin")
                .join("lib")
                .join("rustlib")
                .join("aarch64-apple-darwin")
                .join("bin")
                .join(format!("llvm-objcopy{}", std::env::consts::EXE_SUFFIX))
        );
    }

    #[test]
    fn derives_arduino_arm_compat_root_from_core_dir() {
        assert_eq!(
            arduino_arm_compat_root_from_core(Path::new(
                "/Arduino15/packages/arduino/hardware/renesas_uno/1.5.3"
            )),
            None
        );
    }
}
