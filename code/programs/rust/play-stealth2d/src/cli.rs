//! # Hardened CLI & Bounded Stream Input Layer (`play-stealth2d`)
//!
//! Provides OS-safe argument parsing (`std::env::args_os`), `CWE-117` control-character
//! sanitization for diagnostic messages, `BrokenPipe`-safe stdout/stderr writing,
//! and bounded line reading (`CWE-20` / `CWE-400` / `CWE-835`) with 100% pure
//! integer logic (zero floating-point types).

use std::ffi::OsString;
use std::fmt;
use std::io::{self, BufRead, ErrorKind, Write};
use window_cadence_input::RefreshRate;

/// Hard upper bound on simulated frames in any run (`CWE-400`).
pub const MAX_DEMO_FRAMES: u32 = 60_000;

/// Default frame count when `--frames` is omitted (3 seconds at 60 Hz).
pub const DEFAULT_DEMO_FRAMES: u32 = 180;

/// Default deterministic PRNG seed.
pub const DEFAULT_SEED: u64 = 2026;

/// Default display refresh cadence in Hz.
pub const DEFAULT_REFRESH_HZ: u16 = 60;

/// Default starting heist stage (`1..=3`).
pub const DEFAULT_STAGE: u8 = 1;

/// Maximum UTF-8 bytes accepted for a single scripted or interactive input line (`CWE-400`).
pub const MAX_INPUT_LINE_BYTES: usize = 4_096;

/// Maximum bytes drained past `MAX_INPUT_LINE_BYTES` while seeking `\n` or EOF (`CWE-835`).
///
/// A continuous non-newline stream aborts cleanly once `MAX_LINE_DRAIN_BYTES` is
/// reached rather than spinning indefinitely.
pub const MAX_LINE_DRAIN_BYTES: usize = 1_048_576;

/// Maximum consecutive invalid commands allowed in interactive mode before aborting (`CWE-835`).
pub const MAX_INVALID_ATTEMPTS: usize = 1_024;

/// Maximum raw `WindowEvent` entries admitted per rendered frame (`CWE-400`).
pub const MAX_EVENTS_PER_FRAME: usize = 256;

/// Maximum scalar characters echoed inside a sanitized diagnostic string (`CWE-117` / `CWE-400`).
pub const MAX_DIAGNOSTIC_ECHO_CHARS: usize = 96;

/// Strip ASCII and Unicode control characters from untrusted strings before
/// formatting them into CLI or host diagnostic messages (`CWE-117`).
pub fn sanitize_diagnostic(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_DIAGNOSTIC_ECHO_CHARS));
    let mut count = 0usize;
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if count >= MAX_DIAGNOSTIC_ECHO_CHARS {
            out.push_str("...");
            break;
        }
        out.push(ch);
        count += 1;
    }
    out
}

/// Presentation output target for `play-stealth2d`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentationMode {
    /// Deterministic headless execution emitting a verified telemetry summary.
    Headless,
    /// Terminal ASCII dungeon viewport via `paint-vm-ascii` plus summary.
    Ascii,
    /// Native `window-core` host presentation (Win32 on Windows, AppKit on macOS).
    Window,
}

impl PresentationMode {
    /// Canonical lowercase CLI slug for this presentation mode.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Headless => "headless",
            Self::Ascii => "ascii",
            Self::Window => "window",
        }
    }
}

impl fmt::Display for PresentationMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// Execution driver selected on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    /// Autonomous deterministic FOV + weighted-A* stealth autopilot demonstration.
    Demo,
    /// Bounded line-by-line scripted stdin execution.
    Scripted,
    /// Bounded interactive stdin prompt loop.
    Interactive,
}

impl RunMode {
    /// Canonical lowercase CLI slug for this run mode.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Demo => "demo",
            Self::Scripted => "scripted",
            Self::Interactive => "interactive",
        }
    }
}

/// Validated runtime configuration produced by CLI parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StealthConfig {
    /// Starting heist stage (`1`, `2`, or `3`).
    pub stage: u8,
    /// Deterministic initial PRNG seed.
    pub seed: u64,
    /// Display refresh cadence (`60`, `120`, or `240` Hz).
    pub refresh_rate: RefreshRate,
    /// Maximum frames to execute (`0..=MAX_DEMO_FRAMES`).
    pub frames: u32,
    /// Presentation target (`headless`, `ascii`, or `window`).
    pub mode: PresentationMode,
    /// Execution driver (`demo`, `scripted`, or `interactive`).
    pub run_mode: RunMode,
    /// When `true`, encode `GRC1` replay, decode it, re-simulate from scratch,
    /// and assert bit-identical `state_hash`, `render_hash`, `fb_hash`, and `audio_hash`.
    pub verify_replay: bool,
    /// When `true`, verify `GRL1` `game-render-list` wire encode -> decode roundtrip
    /// parity on every rendered frame and assert identical digest & rasterized `fb_hash`.
    pub verify_render_list: bool,
    /// When `true`, verify `GAP1` `game-asset-pack` SHA-256 pack digest, `AssetId`
    /// verification, and `get_by_path()` lookup integrity across all bundled assets.
    pub verify_assets: bool,
}

impl Default for StealthConfig {
    fn default() -> Self {
        Self {
            stage: DEFAULT_STAGE,
            seed: DEFAULT_SEED,
            refresh_rate: RefreshRate::Hz60,
            frames: DEFAULT_DEMO_FRAMES,
            mode: PresentationMode::Headless,
            run_mode: RunMode::Interactive,
            verify_replay: false,
            verify_render_list: false,
            verify_assets: false,
        }
    }
}

/// Top-level CLI dispatch action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    /// Print `--help` / `-h` usage banner and exit `0`.
    Help,
    /// Print `--version` / `-V` string and exit `0`.
    Version,
    /// Execute `play-stealth2d` with the validated configuration.
    Run(StealthConfig),
}

/// Typed CLI parsing error (exit code `2`), with all user strings sanitized (`CWE-117`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// An OS argument contained invalid non-UTF-8 bytes (`CWE-20`).
    InvalidUtf8Argument,
    /// Unrecognized flag was supplied.
    UnknownFlag(String),
    /// Unexpected positional argument was supplied.
    UnexpectedPositional(String),
    /// Flag requiring a value was given without one.
    MissingValue(&'static str),
    /// `--stage` value was not `1`, `2`, or `3`.
    InvalidStage(String),
    /// `--seed` value could not be parsed as `u64`.
    InvalidSeed(String),
    /// `--hz` value was not `60`, `120`, or `240`.
    InvalidHz(String),
    /// `--frames` value could not be parsed as `u32`.
    InvalidFrames(String),
    /// `--frames` exceeded `MAX_DEMO_FRAMES`.
    FramesOutOfRange(u32),
    /// `--mode` value was not `headless`, `ascii`, or `window`.
    InvalidMode(String),
    /// Mutually exclusive execution flags were combined.
    ConflictingModes(&'static str),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8Argument => write!(f, "argument contains invalid non-UTF-8 bytes"),
            Self::UnknownFlag(flag) => write!(f, "unknown flag: {flag}"),
            Self::UnexpectedPositional(arg) => write!(f, "unexpected positional argument: {arg}"),
            Self::MissingValue(flag) => write!(f, "missing value for {flag}"),
            Self::InvalidStage(val) => {
                write!(f, "invalid --stage '{val}' (expected: 1, 2, or 3)")
            }
            Self::InvalidSeed(val) => write!(f, "invalid --seed '{val}' (expected u64)"),
            Self::InvalidHz(val) => write!(f, "invalid --hz '{val}' (expected 60, 120, or 240)"),
            Self::InvalidFrames(val) => write!(f, "invalid --frames '{val}' (expected u32)"),
            Self::FramesOutOfRange(n) => {
                write!(
                    f,
                    "--frames {n} exceeds MAX_DEMO_FRAMES ({MAX_DEMO_FRAMES})"
                )
            }
            Self::InvalidMode(val) => {
                write!(
                    f,
                    "invalid --mode '{val}' (expected: headless, ascii, window)"
                )
            }
            Self::ConflictingModes(msg) => write!(f, "conflicting options: {msg}"),
        }
    }
}

impl std::error::Error for CliError {}

/// Returns the static `--help` usage banner.
pub const fn help_text() -> &'static str {
    "play-stealth2d 0.1.0 - Deterministic 2D Stealth Dungeon Heist\n\
\n\
USAGE:\n\
  play-stealth2d [OPTIONS]\n\
\n\
OPTIONS:\n\
  --mode <headless|ascii|window>   Presentation mode (default: headless)\n\
  --stage <1|2|3>                  Starting heist stage (default: 1)\n\
  --frames <N>                     Max frames to execute, 0..=60000 (default: 180)\n\
  --seed <N>                       Deterministic u64 seed (default: 2026)\n\
  --hz <60|120|240>                Display cadence in Hz (default: 60)\n\
  --demo                           Run autonomous FOV/A* stealth heist demo\n\
  --scripted                       Read bounded command lines from stdin\n\
  --verify-replay                  Encode GRC1 replay, decode, re-simulate, and assert identical hashes\n\
  --verify-render-list             Verify GRL1 render-list wire roundtrip & rasterizer parity each frame\n\
  --verify-assets                  Verify GAP1 asset-pack decode, AssetIds, and path lookups\n\
  -h, --help                       Show this help message\n\
  -V, --version                    Show version string\n"
}

/// Returns the static `--version` string.
pub const fn version_text() -> &'static str {
    "play-stealth2d 0.1.0\n"
}

/// Parse OS arguments safely without panicking on non-Unicode entries.
///
/// Callers should pass `std::env::args_os().skip(1)` so `argv[0]` is excluded.
pub fn parse_cli_args_os<I>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut raw_strings = Vec::new();
    for os_arg in args {
        let s = os_arg
            .into_string()
            .map_err(|_| CliError::InvalidUtf8Argument)?;
        raw_strings.push(s);
    }

    let mut cfg = StealthConfig::default();
    let mut demo_flag = false;
    let mut scripted_flag = false;
    let mut idx = 0;

    while idx < raw_strings.len() {
        let token = raw_strings[idx].as_str();
        if token == "-h" || token == "--help" {
            return Ok(CliAction::Help);
        }
        if token == "-V" || token == "--version" {
            return Ok(CliAction::Version);
        }

        if token == "--demo" {
            demo_flag = true;
            idx += 1;
            continue;
        }
        if token == "--scripted" {
            scripted_flag = true;
            idx += 1;
            continue;
        }
        if token == "--verify-replay" {
            cfg.verify_replay = true;
            idx += 1;
            continue;
        }
        if token == "--verify-render-list" {
            cfg.verify_render_list = true;
            idx += 1;
            continue;
        }
        if token == "--verify-assets" {
            cfg.verify_assets = true;
            idx += 1;
            continue;
        }

        let (flag, inline_val) = split_flag_value(token);
        match flag {
            "--stage" => {
                let val = take_value("--stage", inline_val, &raw_strings, &mut idx)?;
                cfg.stage = parse_stage(val)?;
            }
            "--seed" => {
                let val = take_value("--seed", inline_val, &raw_strings, &mut idx)?;
                cfg.seed = val
                    .parse::<u64>()
                    .map_err(|_| CliError::InvalidSeed(sanitize_diagnostic(val)))?;
            }
            "--hz" => {
                let val = take_value("--hz", inline_val, &raw_strings, &mut idx)?;
                cfg.refresh_rate = parse_hz(val)?;
            }
            "--frames" => {
                let val = take_value("--frames", inline_val, &raw_strings, &mut idx)?;
                let frames = val
                    .parse::<u32>()
                    .map_err(|_| CliError::InvalidFrames(sanitize_diagnostic(val)))?;
                if frames > MAX_DEMO_FRAMES {
                    return Err(CliError::FramesOutOfRange(frames));
                }
                cfg.frames = frames;
            }
            "--mode" => {
                let val = take_value("--mode", inline_val, &raw_strings, &mut idx)?;
                cfg.mode = parse_mode(val)?;
            }
            _ if token.starts_with('-') => {
                return Err(CliError::UnknownFlag(sanitize_diagnostic(token)));
            }
            _ => {
                return Err(CliError::UnexpectedPositional(sanitize_diagnostic(token)));
            }
        }
    }

    if demo_flag && scripted_flag {
        return Err(CliError::ConflictingModes(
            "--demo and --scripted cannot be used together",
        ));
    }
    if cfg.mode == PresentationMode::Window && scripted_flag {
        return Err(CliError::ConflictingModes(
            "--mode window cannot be combined with --scripted",
        ));
    }
    if cfg.mode == PresentationMode::Window && cfg.verify_replay {
        return Err(CliError::ConflictingModes(
            "--mode window cannot be combined with --verify-replay",
        ));
    }

    cfg.run_mode = if demo_flag {
        RunMode::Demo
    } else if scripted_flag {
        RunMode::Scripted
    } else {
        RunMode::Interactive
    };

    Ok(CliAction::Run(cfg))
}

fn split_flag_value(token: &str) -> (&str, Option<&str>) {
    if let Some((flag, val)) = token.split_once('=') {
        (flag, Some(val))
    } else {
        (token, None)
    }
}

fn take_value<'a>(
    flag: &'static str,
    inline_val: Option<&'a str>,
    args: &'a [String],
    idx: &mut usize,
) -> Result<&'a str, CliError> {
    if let Some(val) = inline_val {
        *idx += 1;
        return Ok(val);
    }
    let next = *idx + 1;
    if next >= args.len() {
        return Err(CliError::MissingValue(flag));
    }
    *idx += 2;
    Ok(args[next].as_str())
}

fn parse_stage(val: &str) -> Result<u8, CliError> {
    match val {
        "1" => Ok(1),
        "2" => Ok(2),
        "3" => Ok(3),
        _ => Err(CliError::InvalidStage(sanitize_diagnostic(val))),
    }
}

fn parse_hz(val: &str) -> Result<RefreshRate, CliError> {
    match val {
        "60" => Ok(RefreshRate::Hz60),
        "120" => Ok(RefreshRate::Hz120),
        "240" => Ok(RefreshRate::Hz240),
        _ => Err(CliError::InvalidHz(sanitize_diagnostic(val))),
    }
}

fn parse_mode(val: &str) -> Result<PresentationMode, CliError> {
    match val {
        "headless" => Ok(PresentationMode::Headless),
        "ascii" => Ok(PresentationMode::Ascii),
        "window" => Ok(PresentationMode::Window),
        _ => Err(CliError::InvalidMode(sanitize_diagnostic(val))),
    }
}

/// Write `text` to a locked `Write` sink, ignoring `ErrorKind::BrokenPipe` cleanly.
pub fn write_locked_safe<W: Write>(writer: &mut W, text: &str) -> io::Result<()> {
    match writer.write_all(text.as_bytes()) {
        Ok(()) => match writer.flush() {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == ErrorKind::BrokenPipe => Ok(()),
            Err(err) => Err(err),
        },
        Err(err) if err.kind() == ErrorKind::BrokenPipe => Ok(()),
        Err(err) => Err(err),
    }
}

/// Write `text` to standard output safely (`BrokenPipe` returns `Ok(())`).
pub fn write_stdout_safe(text: &str) -> io::Result<()> {
    let stdout = io::stdout();
    let mut locked = stdout.lock();
    write_locked_safe(&mut locked, text)
}

/// Write `text` to standard error safely (`BrokenPipe` returns `Ok(())`).
pub fn write_stderr_safe(text: &str) -> io::Result<()> {
    let stderr = io::stderr();
    let mut locked = stderr.lock();
    write_locked_safe(&mut locked, text)
}

/// Errors raised by [`read_line_bounded`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundedReadError {
    /// A single line exceeded `MAX_INPUT_LINE_BYTES` before its trailing newline.
    LineTooLong,
    /// Input exceeded `MAX_INPUT_LINE_BYTES + MAX_LINE_DRAIN_BYTES` with no newline (`CWE-835`).
    StreamFlood,
    /// Line bytes were not valid UTF-8.
    InvalidUtf8,
    /// Underlying I/O read failure.
    IoError(String),
}

impl fmt::Display for BoundedReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LineTooLong => {
                write!(f, "input line exceeded {MAX_INPUT_LINE_BYTES} bytes")
            }
            Self::StreamFlood => {
                write!(
                    f,
                    "input stream exceeded {MAX_LINE_DRAIN_BYTES} drain bytes without newline"
                )
            }
            Self::InvalidUtf8 => write!(f, "input line contains invalid UTF-8"),
            Self::IoError(msg) => write!(f, "input read error: {msg}"),
        }
    }
}

impl std::error::Error for BoundedReadError {}

/// Read at most `max_bytes` for one `\n`-terminated line from `reader`.
///
/// If a line exceeds `max_bytes`, drains at most `max_drain_bytes` looking for
/// the terminating `\n` or EOF. If `max_drain_bytes` is exhausted without a
/// newline, returns [`BoundedReadError::StreamFlood`] immediately (`CWE-400` / `CWE-835`).
pub fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
    max_drain_bytes: usize,
) -> Result<Option<String>, BoundedReadError> {
    let mut buf_bytes = Vec::with_capacity(max_bytes.min(256));

    loop {
        let chunk = reader
            .fill_buf()
            .map_err(|e| BoundedReadError::IoError(sanitize_diagnostic(&e.to_string())))?;
        if chunk.is_empty() {
            if buf_bytes.is_empty() {
                return Ok(None);
            }
            let text = String::from_utf8(buf_bytes).map_err(|_| BoundedReadError::InvalidUtf8)?;
            return Ok(Some(trim_line_endings(text)));
        }

        if let Some(nl_pos) = chunk.iter().position(|&b| b == b'\n') {
            let needed = nl_pos + 1;
            if buf_bytes.len().saturating_add(needed) > max_bytes {
                reader.consume(needed);
                return Err(BoundedReadError::LineTooLong);
            }
            buf_bytes.extend_from_slice(&chunk[..nl_pos]);
            reader.consume(needed);
            let text = String::from_utf8(buf_bytes).map_err(|_| BoundedReadError::InvalidUtf8)?;
            return Ok(Some(trim_line_endings(text)));
        }

        if buf_bytes.len().saturating_add(chunk.len()) > max_bytes {
            let overflow = buf_bytes
                .len()
                .saturating_add(chunk.len())
                .saturating_sub(max_bytes);
            let chunk_len = chunk.len();
            reader.consume(chunk_len);
            if overflow >= max_drain_bytes {
                return Err(BoundedReadError::StreamFlood);
            }
            return drain_oversized_line(reader, max_drain_bytes, overflow);
        }

        let chunk_len = chunk.len();
        buf_bytes.extend_from_slice(chunk);
        reader.consume(chunk_len);
    }
}

fn drain_oversized_line<R: BufRead>(
    reader: &mut R,
    max_drain_bytes: usize,
    initial_drained: usize,
) -> Result<Option<String>, BoundedReadError> {
    let mut drained: usize = initial_drained;
    loop {
        let chunk = reader
            .fill_buf()
            .map_err(|e| BoundedReadError::IoError(sanitize_diagnostic(&e.to_string())))?;
        if chunk.is_empty() {
            return Err(BoundedReadError::LineTooLong);
        }
        if let Some(nl_pos) = chunk.iter().position(|&b| b == b'\n') {
            let consume_len = nl_pos + 1;
            if drained.saturating_add(consume_len) > max_drain_bytes {
                return Err(BoundedReadError::StreamFlood);
            }
            reader.consume(consume_len);
            return Err(BoundedReadError::LineTooLong);
        }
        let chunk_len = chunk.len();
        let next_drained = drained.saturating_add(chunk_len);
        if next_drained >= max_drain_bytes {
            let step = max_drain_bytes.saturating_sub(drained);
            reader.consume(step);
            return Err(BoundedReadError::StreamFlood);
        }
        drained = next_drained;
        reader.consume(chunk_len);
    }
}

fn trim_line_endings(mut s: String) -> String {
    while s.ends_with('\n') || s.ends_with('\r') {
        s.pop();
    }
    s
}
