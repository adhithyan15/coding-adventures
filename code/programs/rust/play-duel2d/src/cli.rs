//! # Hardened Command-Line Parser (`play-duel2d`)
//!
//! ```text
//! play-duel2d [--mode window|ascii|headless] [--stage 1|2|3] [--frames N]
//!             [--seed N] [--latency 0..=8] [--demo | --script "R:12 M:4 ..."]
//!             [--verify-rollback] [--verify-assets] [--ascii-every N]
//!             [--help] [--version]
//! ```
//!
//! Enforces `CWE-20` strict validation, `CWE-117`/`CWE-150` control-character
//! stripping on all echoed values, `CWE-176` non-UTF-8 rejection, `CWE-400`
//! argument bounds, and `BrokenPipe`-safe stdio helpers.

use crate::assets::STAGE_COUNT;
use crate::demo::{parse_script, InputScript, ScriptError};
use crate::rollback::MAX_SIM_LATENCY;
use core::fmt;
use std::ffi::OsString;
use std::io::{self, Write};

/// Maximum number of command-line arguments (`CWE-400`).
pub const MAX_ARGS: usize = 32;

/// Maximum byte length of a single argument (`CWE-400`).
pub const MAX_ARG_BYTES: usize = 8_192;

/// Maximum simulation frames per session (`216_000` = 1 hour at 60 Hz).
pub const MAX_FRAMES: u32 = 216_000;

/// Default frame budget (`240`).
pub const DEFAULT_FRAMES: u32 = 240;

/// Default deterministic seed.
pub const DEFAULT_SEED: u64 = 0xD0E1_2D01;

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
    /// Terminal ASCII arena renderer (`paint-vm-ascii`).
    Ascii,
    /// Deterministic headless telemetry + optional rollback verification.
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

/// Player 1 input source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputSource {
    /// Live keyboard / interactive ASCII script input (P2 controlled by AI).
    Live,
    /// Built-in deterministic AI-vs-AI showcase.
    Demo,
    /// Explicit validated P1 script vs AI.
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
    /// Arena stage `1..=3`.
    pub stage: u8,
    /// Frame limit `1..=MAX_FRAMES`.
    pub frames: u32,
    /// Deterministic simulation/camera seed.
    pub seed: u64,
    /// Simulated one-way network latency `0..=8` frames.
    pub latency: u8,
    /// P1 input source.
    pub input: InputSource,
    /// Whether `--verify-rollback` was requested.
    pub verify_rollback: bool,
    /// Whether `--verify-assets` was requested.
    pub verify_assets: bool,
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
    /// Run a duel session with validated [`Config`].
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
    /// Invalid `--stage` value.
    InvalidStage(String),
    /// Invalid `--frames` value.
    InvalidFrames(String),
    /// Invalid `--seed` value.
    InvalidSeed(String),
    /// Invalid `--latency` value.
    InvalidLatency(String),
    /// Invalid `--ascii-every` value.
    InvalidAsciiEvery(String),
    /// `--demo` and `--script` both supplied.
    ConflictingInput,
    /// Invalid `--script` payload.
    Script(ScriptError),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8Argument => write!(f, "arguments must be valid UTF-8"),
            Self::TooManyArguments => write!(f, "too many arguments (max {MAX_ARGS})"),
            Self::ArgumentTooLong => write!(f, "argument too long (max {MAX_ARG_BYTES} bytes)"),
            Self::UnknownFlag(s) => write!(f, "unknown flag '{s}' (try --help)"),
            Self::MissingValue(flag) => write!(f, "{flag} requires a value"),
            Self::DuplicateFlag(flag) => write!(f, "{flag} given more than once"),
            Self::InvalidMode(s) => {
                write!(
                    f,
                    "invalid --mode '{s}' (expected window, ascii, or headless)"
                )
            }
            Self::InvalidStage(s) => {
                write!(f, "invalid --stage '{s}' (expected 1..={STAGE_COUNT})")
            }
            Self::InvalidFrames(s) => {
                write!(f, "invalid --frames '{s}' (expected 1..={MAX_FRAMES})")
            }
            Self::InvalidSeed(s) => {
                write!(f, "invalid --seed '{s}' (expected u64 decimal or 0x hex)")
            }
            Self::InvalidLatency(s) => {
                write!(
                    f,
                    "invalid --latency '{s}' (expected 0..={MAX_SIM_LATENCY})"
                )
            }
            Self::InvalidAsciiEvery(s) => {
                write!(
                    f,
                    "invalid --ascii-every '{s}' (expected 1..={MAX_ASCII_EVERY})"
                )
            }
            Self::ConflictingInput => write!(f, "--demo and --script are mutually exclusive"),
            Self::Script(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for CliError {}

/// Strip control characters (`CWE-117`/`CWE-150`) and cap length before echoing.
pub fn sanitize_echo(value: &str) -> String {
    let mut out: String = value
        .chars()
        .take(MAX_ECHO_CHARS)
        .map(|c| if c.is_control() { '?' } else { c })
        .collect();
    if value.chars().count() > MAX_ECHO_CHARS {
        out.push_str("...");
    }
    out
}

fn parse_u32_strict(text: &str) -> Option<u32> {
    if text.is_empty() || text.len() > 10 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn parse_seed(text: &str) -> Option<u64> {
    let (digits, radix) = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => (hex, 16),
        None => (text, 10),
    };
    let valid = !digits.is_empty()
        && digits.len() <= 20
        && digits.bytes().all(|b| {
            if radix == 16 {
                b.is_ascii_hexdigit()
            } else {
                b.is_ascii_digit()
            }
        });
    if !valid {
        return None;
    }
    u64::from_str_radix(digits, radix).ok()
}

fn set_once<T>(slot: &mut Option<T>, val: T, flag: &'static str) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(CliError::DuplicateFlag(flag));
    }
    *slot = Some(val);
    Ok(())
}

fn next_value<'a>(
    flag: &'static str,
    inline: Option<&'a str>,
    iter: &mut std::slice::Iter<'a, String>,
) -> Result<&'a str, CliError> {
    match inline {
        Some(v) => Ok(v),
        None => iter
            .next()
            .map(String::as_str)
            .ok_or(CliError::MissingValue(flag)),
    }
}

/// Parse `argv` (excluding program name) into a validated [`CliAction`].
pub fn parse_cli_args_os<I>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut collected = Vec::new();
    for (idx, os_arg) in args.into_iter().enumerate() {
        if idx >= MAX_ARGS {
            return Err(CliError::TooManyArguments);
        }
        let s = os_arg
            .into_string()
            .map_err(|_| CliError::InvalidUtf8Argument)?;
        if s.len() > MAX_ARG_BYTES {
            return Err(CliError::ArgumentTooLong);
        }
        collected.push(s);
    }

    let mut mode: Option<Mode> = None;
    let mut stage: Option<u8> = None;
    let mut frames: Option<u32> = None;
    let mut seed: Option<u64> = None;
    let mut latency: Option<u8> = None;
    let mut demo: Option<bool> = None;
    let mut script: Option<InputScript> = None;
    let mut verify_rollback: Option<bool> = None;
    let mut verify_assets: Option<bool> = None;
    let mut ascii_every: Option<u32> = None;

    let mut iter = collected.iter();
    while let Some(raw) = iter.next() {
        let (flag, inline) = match raw.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v)),
            _ => (raw.as_str(), None),
        };
        match flag {
            "-h" | "--help" if inline.is_none() => return Ok(CliAction::Help),
            "-V" | "--version" if inline.is_none() => return Ok(CliAction::Version),
            "--demo" if inline.is_none() => set_once(&mut demo, true, "--demo")?,
            "--verify-rollback" if inline.is_none() => {
                set_once(&mut verify_rollback, true, "--verify-rollback")?;
            }
            "--verify-assets" if inline.is_none() => {
                set_once(&mut verify_assets, true, "--verify-assets")?;
            }
            "--mode" => {
                let v = next_value("--mode", inline, &mut iter)?;
                let m = match v {
                    "window" => Mode::Window,
                    "ascii" => Mode::Ascii,
                    "headless" => Mode::Headless,
                    other => return Err(CliError::InvalidMode(sanitize_echo(other))),
                };
                set_once(&mut mode, m, "--mode")?;
            }
            "--stage" => {
                let v = next_value("--stage", inline, &mut iter)?;
                let n = parse_u32_strict(v)
                    .and_then(|x| u8::try_from(x).ok())
                    .filter(|&x| (1..=STAGE_COUNT).contains(&x))
                    .ok_or_else(|| CliError::InvalidStage(sanitize_echo(v)))?;
                set_once(&mut stage, n, "--stage")?;
            }
            "--frames" => {
                let v = next_value("--frames", inline, &mut iter)?;
                let n = parse_u32_strict(v)
                    .filter(|&x| (1..=MAX_FRAMES).contains(&x))
                    .ok_or_else(|| CliError::InvalidFrames(sanitize_echo(v)))?;
                set_once(&mut frames, n, "--frames")?;
            }
            "--seed" => {
                let v = next_value("--seed", inline, &mut iter)?;
                let s = parse_seed(v).ok_or_else(|| CliError::InvalidSeed(sanitize_echo(v)))?;
                set_once(&mut seed, s, "--seed")?;
            }
            "--latency" => {
                let v = next_value("--latency", inline, &mut iter)?;
                let l = parse_u32_strict(v)
                    .and_then(|x| u8::try_from(x).ok())
                    .filter(|&x| x <= MAX_SIM_LATENCY)
                    .ok_or_else(|| CliError::InvalidLatency(sanitize_echo(v)))?;
                set_once(&mut latency, l, "--latency")?;
            }
            "--script" => {
                let v = next_value("--script", inline, &mut iter)?;
                let parsed = parse_script(v).map_err(CliError::Script)?;
                set_once(&mut script, parsed, "--script")?;
            }
            "--ascii-every" => {
                let v = next_value("--ascii-every", inline, &mut iter)?;
                let n = parse_u32_strict(v)
                    .filter(|&x| (1..=MAX_ASCII_EVERY).contains(&x))
                    .ok_or_else(|| CliError::InvalidAsciiEvery(sanitize_echo(v)))?;
                set_once(&mut ascii_every, n, "--ascii-every")?;
            }
            _ => return Err(CliError::UnknownFlag(sanitize_echo(raw))),
        }
    }

    if verify_assets == Some(true)
        && mode.is_none()
        && stage.is_none()
        && frames.is_none()
        && demo.is_none()
        && script.is_none()
        && verify_rollback.is_none()
    {
        return Ok(CliAction::VerifyAssets);
    }

    let input = match (demo, script) {
        (Some(true), Some(_)) => return Err(CliError::ConflictingInput),
        (Some(true), None) => InputSource::Demo,
        (None, Some(s)) => InputSource::Script(s),
        _ => InputSource::Live,
    };

    Ok(CliAction::Run(Config {
        mode: mode.unwrap_or(Mode::Headless),
        stage: stage.unwrap_or(1),
        frames: frames.unwrap_or(DEFAULT_FRAMES),
        seed: seed.unwrap_or(DEFAULT_SEED),
        latency: latency.unwrap_or(0),
        input,
        verify_rollback: verify_rollback.unwrap_or(false),
        verify_assets: verify_assets.unwrap_or(false),
        ascii_every: ascii_every.unwrap_or(DEFAULT_ASCII_EVERY),
    }))
}

/// CLI help text.
pub const fn help_text() -> &'static str {
    "play-duel2d - Deterministic 2D Platform Arena Duel Fighter\n\n\
USAGE:\n  \
  play-duel2d [OPTIONS]\n\n\
OPTIONS:\n  \
  --mode <window|ascii|headless>  Presentation mode (default: headless)\n  \
  --stage <1|2|3>                 Arena stage: 1=Foundry Deck, 2=Sky Pillars, 3=Storm Spire\n  \
  --frames <N>                    Simulation frames 1..=216000 (default: 240)\n  \
  --seed <N>                      Deterministic u64 seed (decimal or 0x hex)\n  \
  --latency <0..=8>               Simulated one-way rollback network latency (default: 0)\n  \
  --demo                          AI-vs-AI duel showcase\n  \
  --script <TOKENS>               Scripted P1 input (e.g. \"R:12 M:4 B:4\")\n  \
  --verify-rollback               Run dual-peer RollbackSession + GRB1 convergence proof\n  \
  --verify-assets                 Verify GAP1 asset pack & CWE-22 path traversal checks\n  \
  --ascii-every <N>               ASCII print cadence in frames (default: 30)\n  \
  -h, --help                      Print this help\n  \
  -V, --version                   Print version\n"
}

/// CLI version text.
pub const fn version_text() -> &'static str {
    concat!("play-duel2d ", env!("CARGO_PKG_VERSION"), "\n")
}

/// Write `text` to `writer`, ignoring `BrokenPipe` cleanly.
pub fn write_locked_safe<W: Write>(writer: &mut W, text: &str) -> io::Result<()> {
    match writer.write_all(text.as_bytes()) {
        Ok(()) => match writer.flush() {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            Err(e) => Err(e),
        },
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(e),
    }
}

/// Write to process stdout, ignoring `BrokenPipe` cleanly.
pub fn write_stdout_safe(text: &str) -> io::Result<()> {
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    write_locked_safe(&mut lock, text)
}

/// Write to process stderr, ignoring `BrokenPipe` cleanly.
pub fn write_stderr_safe(text: &str) -> io::Result<()> {
    let stderr = io::stderr();
    let mut lock = stderr.lock();
    write_locked_safe(&mut lock, text)
}
