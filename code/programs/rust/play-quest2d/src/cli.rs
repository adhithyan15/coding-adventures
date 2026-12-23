//! # Hardened Command-Line Parser (`play-quest2d`)
//!
//! ```text
//! play-quest2d [--mode window|ascii|headless] [--region 1|2|3] [--frames N]
//!              [--seed N] [--demo | --script "R:12 I:1 ..."]
//!              [--verify-replay] [--verify-render-list]
//!              [--verify-assets] [--verify-quests]
//!              [--ascii-every N] [--help] [--version]
//! ```
//!
//! Enforces `CWE-20` strict validation, `CWE-117`/`CWE-150` control-character
//! stripping on all echoed values, `CWE-176` non-UTF-8 rejection, `CWE-400`
//! argument bounds, and `BrokenPipe`-safe stdio helpers.

use crate::assets::REGION_COUNT;
use crate::demo::{parse_script, InputScript, ScriptError};
use core::fmt;
use std::ffi::OsString;
use std::io::{self, Write};

/// Maximum number of command-line arguments (`CWE-400`).
pub const MAX_ARGS: usize = 32;

/// Maximum byte length of a single argument (`CWE-400`).
pub const MAX_ARG_BYTES: usize = 8_192;

/// Maximum simulation frames per session (`216_000` = 1 hour at 60 Hz).
pub const MAX_FRAMES: u32 = 216_000;

/// Default frame budget (`180`).
pub const DEFAULT_FRAMES: u32 = 180;

/// Default deterministic seed.
pub const DEFAULT_SEED: u64 = 0x9E57_2D01;

/// Maximum `--ascii-every` cadence.
pub const MAX_ASCII_EVERY: u32 = 3_600;

/// Default ASCII output cadence.
pub const DEFAULT_ASCII_EVERY: u32 = 30;

const MAX_ECHO_CHARS: usize = 48;

/// Presentation mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Native OS window host (`window-core` + `window-win32`/`window-appkit`).
    Window,
    /// Terminal ASCII quest renderer (`paint-vm-ascii`).
    Ascii,
    /// Deterministic headless telemetry + optional replay/render-list verification.
    Headless,
}

impl Mode {
    /// Canonical lowercase mode identifier.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Ascii => "ascii",
            Self::Headless => "headless",
        }
    }
}

/// Player input source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputSource {
    /// Live keyboard / interactive ASCII script input.
    Live,
    /// Built-in deterministic `--demo` quest autopilot.
    Demo,
    /// Explicit validated script.
    Script(InputScript),
}

impl InputSource {
    /// Canonical lowercase input source label.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Demo => "demo",
            Self::Script(_) => "script",
        }
    }
}

/// Validated session configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// Execution/presentation mode.
    pub mode: Mode,
    /// Starting quest region `1..=3`.
    pub region: u8,
    /// Frame limit `1..=MAX_FRAMES`.
    pub frames: u32,
    /// Deterministic simulation/camera seed.
    pub seed: u64,
    /// Player input source.
    pub input: InputSource,
    /// Whether `--verify-replay` was requested.
    pub verify_replay: bool,
    /// Whether `--verify-render-list` was requested.
    pub verify_render_list: bool,
    /// Whether `--verify-assets` was requested.
    pub verify_assets: bool,
    /// Whether `--verify-quests` was requested.
    pub verify_quests: bool,
    /// Terminal ASCII snapshot cadence.
    pub ascii_every: u32,
}

/// Parsed CLI action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliAction {
    /// Print CLI usage text.
    Help,
    /// Print package version.
    Version,
    /// Verify `GAP1` asset pack integrity & `CWE-22` path hardening only.
    VerifyAssets,
    /// Verify `GDQ1` dialogue/quest pack integrity only.
    VerifyQuests,
    /// Run a quest session with validated [`Config`].
    Run(Config),
}

/// Typed CLI validation errors (exit code `2`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliError {
    /// Non-UTF-8 `argv` entry (`CWE-176`).
    InvalidUtf8Argument,
    /// Argument count exceeded [`MAX_ARGS`].
    TooManyArguments,
    /// Single argument exceeded [`MAX_ARG_BYTES`].
    ArgumentTooLong,
    /// Unrecognized flag or unexpected positional argument.
    UnknownFlag(String),
    /// Value-taking flag appeared without a value.
    MissingValue(&'static str),
    /// Same flag appeared multiple times.
    DuplicateFlag(&'static str),
    /// Invalid `--mode` value.
    InvalidMode(String),
    /// Invalid `--region` value.
    InvalidRegion(String),
    /// Invalid `--frames` value.
    InvalidFrames(String),
    /// Invalid `--seed` value.
    InvalidSeed(String),
    /// Invalid `--ascii-every` value.
    InvalidAsciiEvery(String),
    /// Conflicting `--demo` and `--script` flags.
    ConflictingInputFlags,
    /// Invalid `--script` payload.
    InvalidScript(ScriptError),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8Argument => write!(f, "non-UTF-8 command-line argument rejected"),
            Self::TooManyArguments => write!(f, "too many arguments (max {MAX_ARGS})"),
            Self::ArgumentTooLong => write!(f, "argument exceeds {MAX_ARG_BYTES} bytes"),
            Self::UnknownFlag(flag) => write!(f, "unknown argument '{}'", sanitize_echo(flag)),
            Self::MissingValue(flag) => write!(f, "missing value for {flag}"),
            Self::DuplicateFlag(flag) => write!(f, "duplicate flag {flag}"),
            Self::InvalidMode(val) => write!(
                f,
                "invalid --mode '{}' (expected window, ascii, or headless)",
                sanitize_echo(val)
            ),
            Self::InvalidRegion(val) => write!(
                f,
                "invalid --region '{}' (expected 1..={REGION_COUNT})",
                sanitize_echo(val)
            ),
            Self::InvalidFrames(val) => write!(
                f,
                "invalid --frames '{}' (expected 1..={MAX_FRAMES})",
                sanitize_echo(val)
            ),
            Self::InvalidSeed(val) => write!(
                f,
                "invalid --seed '{}' (expected u64 decimal or 0x hex)",
                sanitize_echo(val)
            ),
            Self::InvalidAsciiEvery(val) => write!(
                f,
                "invalid --ascii-every '{}' (expected 1..={MAX_ASCII_EVERY})",
                sanitize_echo(val)
            ),
            Self::ConflictingInputFlags => write!(f, "cannot combine --demo and --script"),
            Self::InvalidScript(e) => write!(f, "invalid --script: {e}"),
        }
    }
}

impl std::error::Error for CliError {}

/// Strips control characters and truncates untrusted text before echoing (`CWE-117`).
pub fn sanitize_echo(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if out.chars().count() >= MAX_ECHO_CHARS {
            out.push_str("...");
            break;
        }
        if ch.is_ascii() && !ch.is_ascii_control() {
            out.push(ch);
        } else {
            out.push('?');
        }
    }
    out
}

/// Returns CLI help text.
pub fn help_text() -> &'static str {
    "play-quest2d - Deterministic 2D Adventure Quest RPG\n\n\
USAGE:\n  \
play-quest2d [--mode window|ascii|headless] [--region 1|2|3] [--frames N]\n               \
[--seed N] [--demo | --script \"R:12 I:1 ...\"]\n               \
[--verify-replay] [--verify-render-list] [--verify-assets] [--verify-quests]\n               \
[--ascii-every N] [--help] [--version]\n"
}

/// Returns CLI version string.
pub fn version_text() -> &'static str {
    concat!("play-quest2d ", env!("CARGO_PKG_VERSION"), "\n")
}

/// Parses and validates command-line arguments.
pub fn parse_cli_args_os<I>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut strings = Vec::new();
    for os in args {
        if strings.len() >= MAX_ARGS {
            return Err(CliError::TooManyArguments);
        }
        if os.len() > MAX_ARG_BYTES {
            return Err(CliError::ArgumentTooLong);
        }
        let s = os
            .into_string()
            .map_err(|_| CliError::InvalidUtf8Argument)?;
        strings.push(s);
    }

    let mut mode: Option<Mode> = None;
    let mut region: Option<u8> = None;
    let mut frames: Option<u32> = None;
    let mut seed: Option<u64> = None;
    let mut demo = false;
    let mut script_raw: Option<String> = None;
    let mut verify_replay = false;
    let mut verify_render_list = false;
    let mut verify_assets = false;
    let mut verify_quests = false;
    let mut ascii_every: Option<u32> = None;

    let mut idx = 0usize;
    while idx < strings.len() {
        let arg = strings[idx].as_str();
        match arg {
            "--help" | "-h" => return Ok(CliAction::Help),
            "--version" | "-V" => return Ok(CliAction::Version),
            "--demo" => {
                if demo {
                    return Err(CliError::DuplicateFlag("--demo"));
                }
                demo = true;
            }
            "--verify-replay" => {
                if verify_replay {
                    return Err(CliError::DuplicateFlag("--verify-replay"));
                }
                verify_replay = true;
            }
            "--verify-render-list" => {
                if verify_render_list {
                    return Err(CliError::DuplicateFlag("--verify-render-list"));
                }
                verify_render_list = true;
            }
            "--verify-assets" => {
                if verify_assets {
                    return Err(CliError::DuplicateFlag("--verify-assets"));
                }
                verify_assets = true;
            }
            "--verify-quests" => {
                if verify_quests {
                    return Err(CliError::DuplicateFlag("--verify-quests"));
                }
                verify_quests = true;
            }
            "--mode" => {
                if mode.is_some() {
                    return Err(CliError::DuplicateFlag("--mode"));
                }
                idx += 1;
                let val = strings.get(idx).ok_or(CliError::MissingValue("--mode"))?;
                mode = Some(match val.as_str() {
                    "window" => Mode::Window,
                    "ascii" => Mode::Ascii,
                    "headless" => Mode::Headless,
                    _ => return Err(CliError::InvalidMode(val.clone())),
                });
            }
            "--region" => {
                if region.is_some() {
                    return Err(CliError::DuplicateFlag("--region"));
                }
                idx += 1;
                let val = strings.get(idx).ok_or(CliError::MissingValue("--region"))?;
                let parsed: u8 = val
                    .parse()
                    .map_err(|_| CliError::InvalidRegion(val.clone()))?;
                if !(1..=REGION_COUNT).contains(&parsed) {
                    return Err(CliError::InvalidRegion(val.clone()));
                }
                region = Some(parsed);
            }
            "--frames" => {
                if frames.is_some() {
                    return Err(CliError::DuplicateFlag("--frames"));
                }
                idx += 1;
                let val = strings.get(idx).ok_or(CliError::MissingValue("--frames"))?;
                let parsed: u32 = val
                    .parse()
                    .map_err(|_| CliError::InvalidFrames(val.clone()))?;
                if parsed == 0 || parsed > MAX_FRAMES {
                    return Err(CliError::InvalidFrames(val.clone()));
                }
                frames = Some(parsed);
            }
            "--seed" => {
                if seed.is_some() {
                    return Err(CliError::DuplicateFlag("--seed"));
                }
                idx += 1;
                let val = strings.get(idx).ok_or(CliError::MissingValue("--seed"))?;
                let parsed = parse_u64(val).ok_or_else(|| CliError::InvalidSeed(val.clone()))?;
                seed = Some(parsed);
            }
            "--script" => {
                if script_raw.is_some() {
                    return Err(CliError::DuplicateFlag("--script"));
                }
                idx += 1;
                let val = strings.get(idx).ok_or(CliError::MissingValue("--script"))?;
                script_raw = Some(val.clone());
            }
            "--ascii-every" => {
                if ascii_every.is_some() {
                    return Err(CliError::DuplicateFlag("--ascii-every"));
                }
                idx += 1;
                let val = strings
                    .get(idx)
                    .ok_or(CliError::MissingValue("--ascii-every"))?;
                let parsed: u32 = val
                    .parse()
                    .map_err(|_| CliError::InvalidAsciiEvery(val.clone()))?;
                if parsed == 0 || parsed > MAX_ASCII_EVERY {
                    return Err(CliError::InvalidAsciiEvery(val.clone()));
                }
                ascii_every = Some(parsed);
            }
            other => return Err(CliError::UnknownFlag(other.to_string())),
        }
        idx += 1;
    }

    if demo && script_raw.is_some() {
        return Err(CliError::ConflictingInputFlags);
    }

    if verify_assets
        && mode.is_none()
        && region.is_none()
        && frames.is_none()
        && !demo
        && script_raw.is_none()
        && !verify_replay
        && !verify_render_list
        && !verify_quests
    {
        return Ok(CliAction::VerifyAssets);
    }

    if verify_quests
        && mode.is_none()
        && region.is_none()
        && frames.is_none()
        && !demo
        && script_raw.is_none()
        && !verify_replay
        && !verify_render_list
    {
        return Ok(CliAction::VerifyQuests);
    }

    let input = if demo {
        InputSource::Demo
    } else if let Some(raw) = script_raw {
        let parsed = parse_script(&raw).map_err(CliError::InvalidScript)?;
        InputSource::Script(parsed)
    } else {
        InputSource::Live
    };

    Ok(CliAction::Run(Config {
        mode: mode.unwrap_or(Mode::Headless),
        region: region.unwrap_or(1),
        frames: frames.unwrap_or(DEFAULT_FRAMES),
        seed: seed.unwrap_or(DEFAULT_SEED),
        input,
        verify_replay,
        verify_render_list,
        verify_assets,
        verify_quests,
        ascii_every: ascii_every.unwrap_or(DEFAULT_ASCII_EVERY),
    }))
}

fn parse_u64(raw: &str) -> Option<u64> {
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else {
        raw.parse::<u64>().ok()
    }
}

/// Writes bytes to `w`, ignoring `BrokenPipe` cleanly.
pub fn write_locked_safe<W: Write>(w: &mut W, text: &str) -> io::Result<()> {
    match w.write_all(text.as_bytes()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(e),
    }
}

/// Writes `text` to stdout cleanly on `BrokenPipe`.
pub fn write_stdout_safe(text: &str) -> io::Result<()> {
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    write_locked_safe(&mut lock, text)
}

/// Writes `text` to stderr cleanly on `BrokenPipe`.
pub fn write_stderr_safe(text: &str) -> io::Result<()> {
    let stderr = io::stderr();
    let mut lock = stderr.lock();
    write_locked_safe(&mut lock, text)
}
