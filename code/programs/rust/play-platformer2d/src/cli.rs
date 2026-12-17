//! # Hardened Command-Line Interface
//!
//! ```text
//! play-platformer2d [--mode window|ascii|headless] [--stage 1|2|3]
//!                   [--frames N] [--seed N] [--demo | --script "R:30 RJ:12 ..."]
//!                   [--ascii-every N] [--help] [--version]
//! ```
//!
//! ## Hardening
//!
//! * `CWE-20`: every flag value is validated (mode, stage `1..=3`, frames
//!   `1..=MAX_FRAMES`, seed `u64` decimal or `0x` hex, ascii cadence); unknown,
//!   duplicated, and value-less flags are rejected; `--demo` and `--script`
//!   are mutually exclusive.
//! * `CWE-176`: non-UTF-8 `argv` becomes [`CliError::InvalidUtf8Argument`].
//! * `CWE-400`: at most [`MAX_ARGS`] arguments of at most [`MAX_ARG_BYTES`].
//! * `CWE-117`/`CWE-150`: echoed values are truncated and stripped of control
//!   characters so hostile input cannot inject terminal escape sequences.

use crate::script::{parse_script, InputScript, ScriptError};
use crate::stages::STAGE_COUNT;
use std::ffi::OsString;
use std::io::{self, Write};

/// Maximum number of command-line arguments.
pub const MAX_ARGS: usize = 32;
/// Maximum bytes in a single argument (scripts are separately capped).
pub const MAX_ARG_BYTES: usize = 8_192;
/// Maximum frames per run (one hour at 60 Hz).
pub const MAX_FRAMES: u32 = 216_000;
/// Default frames in headless / ASCII mode.
pub const DEFAULT_FRAMES: u32 = 600;
/// Default seed for deterministic camera shake.
pub const DEFAULT_SEED: u64 = 0x2D_0A11;
/// Maximum `--ascii-every` cadence.
pub const MAX_ASCII_EVERY: u32 = 3_600;
/// Default ASCII frame cadence in non-interactive ASCII mode.
pub const DEFAULT_ASCII_EVERY: u32 = 60;
/// Maximum characters of hostile input echoed back in diagnostics.
const MAX_ECHO_CHARS: usize = 48;

/// Presentation / execution mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Native platform window host (Windows / macOS).
    Window,
    /// Terminal ASCII renderer.
    Ascii,
    /// No presentation; deterministic summary + checksums only.
    Headless,
}

impl Mode {
    /// Stable lowercase name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Ascii => "ascii",
            Self::Headless => "headless",
        }
    }
}

/// Where controller input comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputSource {
    /// Live input (window keyboard, or interactive ASCII script lines).
    Live,
    /// Built-in deterministic autopilot.
    Demo,
    /// Explicit validated input script.
    Script(InputScript),
}

/// Fully validated run configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Presentation mode.
    pub mode: Mode,
    /// Stage `1..=3`.
    pub stage: u8,
    /// Frames to run (`1..=MAX_FRAMES`).
    pub frames: u32,
    /// Camera-shake RNG seed.
    pub seed: u64,
    /// Input source.
    pub input: InputSource,
    /// ASCII frame cadence (`1..=MAX_ASCII_EVERY`).
    pub ascii_every: u32,
}

/// Parsed CLI action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    /// Print help.
    Help,
    /// Print version.
    Version,
    /// Run the game.
    Run(Config),
}

/// CLI validation errors (exit code `2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// An argument was not valid UTF-8.
    InvalidUtf8Argument,
    /// More than [`MAX_ARGS`] arguments.
    TooManyArguments,
    /// An argument exceeded [`MAX_ARG_BYTES`].
    ArgumentTooLong,
    /// Unrecognized flag (sanitized echo).
    UnknownFlag(String),
    /// Flag requires a value.
    MissingValue(&'static str),
    /// Flag given twice.
    DuplicateFlag(&'static str),
    /// Invalid `--mode` value (sanitized echo).
    InvalidMode(String),
    /// Invalid `--stage` value (sanitized echo).
    InvalidStage(String),
    /// Invalid `--frames` value (sanitized echo).
    InvalidFrames(String),
    /// Invalid `--seed` value (sanitized echo).
    InvalidSeed(String),
    /// Invalid `--ascii-every` value (sanitized echo).
    InvalidAsciiEvery(String),
    /// `--demo` and `--script` both given.
    ConflictingInput,
    /// Invalid input script.
    Script(ScriptError),
}

impl core::fmt::Display for CliError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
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

/// Strip control characters and truncate hostile input before echoing it.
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

fn set_once<T>(slot: &mut Option<T>, value: T, flag: &'static str) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(CliError::DuplicateFlag(flag));
    }
    *slot = Some(value);
    Ok(())
}

/// Parse `argv` (excluding the program name) into a [`CliAction`].
pub fn parse_cli_args_os<I>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut collected: Vec<String> = Vec::new();
    for (i, arg) in args.into_iter().enumerate() {
        if i >= MAX_ARGS {
            return Err(CliError::TooManyArguments);
        }
        let s = arg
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
    let mut demo: Option<bool> = None;
    let mut script: Option<InputScript> = None;
    let mut ascii_every: Option<u32> = None;

    let mut iter = collected.iter();
    while let Some(raw) = iter.next() {
        let (flag, inline) = match raw.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v)),
            _ => (raw.as_str(), None),
        };
        let mut value = |name: &'static str| -> Result<&str, CliError> {
            match inline {
                Some(v) => Ok(v),
                None => iter
                    .next()
                    .map(String::as_str)
                    .ok_or(CliError::MissingValue(name)),
            }
        };
        match flag {
            "-h" | "--help" => return Ok(CliAction::Help),
            "-V" | "--version" => return Ok(CliAction::Version),
            "--mode" => {
                let v = value("--mode")?;
                let m = match v {
                    "window" => Mode::Window,
                    "ascii" => Mode::Ascii,
                    "headless" => Mode::Headless,
                    _ => return Err(CliError::InvalidMode(sanitize_echo(v))),
                };
                set_once(&mut mode, m, "--mode")?;
            }
            "--stage" => {
                let v = value("--stage")?;
                let s = parse_u32_strict(v)
                    .and_then(|n| u8::try_from(n).ok())
                    .filter(|n| (1..=STAGE_COUNT).contains(n))
                    .ok_or_else(|| CliError::InvalidStage(sanitize_echo(v)))?;
                set_once(&mut stage, s, "--stage")?;
            }
            "--frames" => {
                let v = value("--frames")?;
                let n = parse_u32_strict(v)
                    .filter(|n| (1..=MAX_FRAMES).contains(n))
                    .ok_or_else(|| CliError::InvalidFrames(sanitize_echo(v)))?;
                set_once(&mut frames, n, "--frames")?;
            }
            "--seed" => {
                let v = value("--seed")?;
                let n = parse_seed(v).ok_or_else(|| CliError::InvalidSeed(sanitize_echo(v)))?;
                set_once(&mut seed, n, "--seed")?;
            }
            "--ascii-every" => {
                let v = value("--ascii-every")?;
                let n = parse_u32_strict(v)
                    .filter(|n| (1..=MAX_ASCII_EVERY).contains(n))
                    .ok_or_else(|| CliError::InvalidAsciiEvery(sanitize_echo(v)))?;
                set_once(&mut ascii_every, n, "--ascii-every")?;
            }
            "--demo" => {
                if inline.is_some() {
                    return Err(CliError::UnknownFlag(sanitize_echo(raw)));
                }
                set_once(&mut demo, true, "--demo")?;
            }
            "--script" => {
                let v = value("--script")?;
                let parsed = parse_script(v).map_err(CliError::Script)?;
                set_once(&mut script, parsed, "--script")?;
            }
            _ => return Err(CliError::UnknownFlag(sanitize_echo(raw))),
        }
    }

    let input = match (demo.unwrap_or(false), script) {
        (true, Some(_)) => return Err(CliError::ConflictingInput),
        (true, None) => InputSource::Demo,
        (false, Some(s)) => InputSource::Script(s),
        (false, None) => InputSource::Live,
    };
    let mode = mode.unwrap_or(Mode::Window);
    let default_frames = if mode == Mode::Window {
        MAX_FRAMES
    } else {
        DEFAULT_FRAMES
    };
    Ok(CliAction::Run(Config {
        mode,
        stage: stage.unwrap_or(1),
        frames: frames.unwrap_or(default_frames),
        seed: seed.unwrap_or(DEFAULT_SEED),
        input,
        ascii_every: ascii_every.unwrap_or(DEFAULT_ASCII_EVERY),
    }))
}

/// Help text.
pub const fn help_text() -> &'static str {
    "play-platformer2d — deterministic 2D precision platformer (ITEM-31a)\n\
\n\
USAGE:\n\
  play-platformer2d [--mode window|ascii|headless] [--stage 1|2|3] [--frames N]\n\
                    [--seed N] [--demo | --script STEPS] [--ascii-every N]\n\
\n\
MODES:\n\
  window    native window host (Windows/macOS); arrows/WASD move, Space/Z/W/Up jump,\n\
            Down/S drops through planks, Esc/Q quits (default)\n\
  ascii     terminal renderer; without --demo/--script reads script lines from stdin\n\
  headless  no presentation; prints a deterministic summary with checksums\n\
\n\
STAGES:   1 Sunlit Meadow | 2 Sky Bridges | 3 Spire Gauntlet\n\
SCRIPT:   steps like 'R:30 RJ:12 N:5 DJ' (L R U D J N, count 1..=216000)\n\
LIMITS:   frames 1..=216000, ascii-every 1..=3600, script <= 4096 bytes / 512 steps\n"
}

/// Version text.
pub const fn version_text() -> &'static str {
    concat!("play-platformer2d ", env!("CARGO_PKG_VERSION"), "\n")
}

/// Write `text` to `writer`, treating `BrokenPipe` as success.
pub fn write_locked_safe<W: Write>(writer: &mut W, text: &str) -> io::Result<()> {
    match writer
        .write_all(text.as_bytes())
        .and_then(|()| writer.flush())
    {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    }
}

/// Write `text` to stdout, treating `BrokenPipe` as success.
pub fn write_stdout_safe(text: &str) -> io::Result<()> {
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    write_locked_safe(&mut lock, text)
}

/// Write `text` to stderr, treating `BrokenPipe` as success.
pub fn write_stderr_safe(text: &str) -> io::Result<()> {
    let stderr = io::stderr();
    let mut lock = stderr.lock();
    write_locked_safe(&mut lock, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<CliAction, CliError> {
        parse_cli_args_os(args.iter().map(OsString::from))
    }

    #[test]
    fn defaults_and_full_parse() {
        let CliAction::Run(c) = parse(&[]).expect("defaults") else {
            panic!("expected run");
        };
        assert_eq!((c.mode, c.stage, c.frames), (Mode::Window, 1, MAX_FRAMES));
        let CliAction::Run(c) = parse(&[
            "--mode=headless",
            "--stage",
            "3",
            "--frames",
            "180",
            "--seed",
            "0xFF",
            "--demo",
        ])
        .expect("full") else {
            panic!("expected run");
        };
        assert_eq!(c.mode, Mode::Headless);
        assert_eq!((c.stage, c.frames, c.seed), (3, 180, 255));
        assert_eq!(c.input, InputSource::Demo);
    }

    #[test]
    fn sanitizes_echo() {
        let s = sanitize_echo("\u{1b}[31mred");
        assert!(!s.contains('\u{1b}'));
        let long = sanitize_echo(&"x".repeat(500));
        assert!(long.len() <= MAX_ECHO_CHARS + 3);
    }

    #[test]
    fn help_and_version() {
        assert_eq!(parse(&["--help"]), Ok(CliAction::Help));
        assert_eq!(parse(&["-V"]), Ok(CliAction::Version));
        assert!(help_text().contains("Spire Gauntlet"));
        assert!(version_text().starts_with("play-platformer2d "));
    }
}
