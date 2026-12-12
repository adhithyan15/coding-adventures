//! # Hardened CLI & Bounded Stream Input Layer (`play-arcade`)
//!
//! Provides OS-safe argument parsing (`std::env::args_os`), broken-pipe-safe
//! stdout/stderr writing, and bounded line reading (`CWE-400` / `CWE-835`) so
//! hostile non-Unicode arguments, closed pipes, and continuous non-newline
//! streams fail cleanly with typed errors and zero panics.

use std::ffi::OsString;
use std::fmt;
use std::io::{self, BufRead, ErrorKind, Write};
use std::path::PathBuf;
use window_cadence_input::RefreshRate;

/// Hard upper bound on simulated frames in demo, scripted, or replay runs (`CWE-400`).
pub const MAX_DEMO_FRAMES: u32 = 60_000;

/// Default frame count for `--demo` when `--frames` is omitted (3 seconds at 60 Hz).
pub const DEFAULT_DEMO_FRAMES: u32 = 180;

/// Default deterministic PRNG seed (`1972`, Pong's release year).
pub const DEFAULT_SEED: u64 = 1972;

/// Default display refresh cadence in Hz.
pub const DEFAULT_REFRESH_HZ: u16 = 60;

/// Maximum UTF-8 bytes accepted for a single scripted or interactive input line (`CWE-400`).
pub const MAX_INPUT_LINE_BYTES: usize = 4_096;

/// Maximum bytes drained past `MAX_INPUT_LINE_BYTES` while seeking `\n` or EOF (`CWE-835`).
///
/// A continuous non-newline stream (such as `/dev/zero`) aborts cleanly once
/// `MAX_LINE_DRAIN_BYTES` is reached rather than spinning forever.
pub const MAX_LINE_DRAIN_BYTES: usize = 1_048_576;

/// Maximum consecutive invalid commands allowed in interactive mode before aborting (`CWE-835`).
pub const MAX_INVALID_ATTEMPTS: usize = 1_024;

/// Maximum raw `WindowEvent` entries admitted per rendered frame (`CWE-400`).
pub const MAX_EVENTS_PER_FRAME: usize = 256;

/// Maximum byte length permitted for `--record-stream` / `--replay-stream` file paths.
pub const MAX_PATH_BYTES: usize = 4_096;

/// Selectable game titles hosted by `play-arcade`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArcadeTitle {
    /// Classic 2-player / AI arcade Pong (`game-pong`).
    Pong,
    /// Classic brick-breaking arcade Breakout (`game-breakout`).
    Breakout,
    /// GBA-style overworld + turn-based Monster RPG (`game-monster-rpg`).
    MonsterRpg,
}

impl ArcadeTitle {
    /// Canonical lowercase CLI slug for this title.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Pong => "pong",
            Self::Breakout => "breakout",
            Self::MonsterRpg => "rpg",
        }
    }

    /// Human-readable title name for window titles and summaries.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Pong => "Arcade Pong",
            Self::Breakout => "Arcade Breakout",
            Self::MonsterRpg => "Monster RPG",
        }
    }
}

impl fmt::Display for ArcadeTitle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// Output presentation mode for the arcade shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentationMode {
    /// Pure deterministic headless execution emitting a summary report.
    Headless,
    /// Terminal ASCII viewport via `paint-vm-ascii` plus summary report.
    Ascii,
    /// Native `window-core` host presentation (Win32 on Windows, AppKit on macOS).
    Window,
}

impl PresentationMode {
    /// Canonical CLI slug for this presentation mode.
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

/// Execution driver mode selected on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    /// Autonomous deterministic demonstration loop.
    Demo,
    /// Bounded line-by-line scripted stdin execution.
    Scripted,
    /// Bounded interactive stdin prompt loop.
    Interactive,
    /// Deterministic replay from a `WCIS` v1 binary input stream.
    Replay,
}

impl RunMode {
    /// Canonical CLI slug for this run mode.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Demo => "demo",
            Self::Scripted => "scripted",
            Self::Interactive => "interactive",
            Self::Replay => "replay",
        }
    }
}

/// Validated runtime configuration produced by CLI parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArcadeConfig {
    /// Selected arcade title.
    pub title: ArcadeTitle,
    /// Deterministic initial PRNG seed.
    pub seed: u64,
    /// Display refresh cadence (`60`, `120`, or `240` Hz).
    pub refresh_rate: RefreshRate,
    /// Maximum frames to execute (`0..=MAX_DEMO_FRAMES`).
    pub frames: u32,
    /// Presentation target (`headless`, `ascii`, or `window`).
    pub mode: PresentationMode,
    /// Execution driver (`demo`, `scripted`, `interactive`, or `replay`).
    pub run_mode: RunMode,
    /// Optional output path for `WCIS` v1 input stream recording.
    pub record_stream: Option<PathBuf>,
    /// Optional input path for `WCIS` v1 input stream replay.
    pub replay_stream: Option<PathBuf>,
}

impl Default for ArcadeConfig {
    fn default() -> Self {
        Self {
            title: ArcadeTitle::Pong,
            seed: DEFAULT_SEED,
            refresh_rate: RefreshRate::Hz60,
            frames: DEFAULT_DEMO_FRAMES,
            mode: PresentationMode::Headless,
            run_mode: RunMode::Interactive,
            record_stream: None,
            replay_stream: None,
        }
    }
}

/// Top-level CLI dispatch action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    /// Print `--help` / `-h` usage text and exit `0`.
    Help,
    /// Print `--version` / `-V` identifier and exit `0`.
    Version,
    /// Execute the arcade host with the validated configuration.
    Run(ArcadeConfig),
}

/// Typed CLI parsing error (exit code `2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// An OS argument could not be decoded as valid UTF-8 (`CWE-20`).
    InvalidUtf8Argument,
    /// Unrecognized flag was supplied.
    UnknownFlag(String),
    /// Unexpected positional argument was supplied.
    UnexpectedPositional(String),
    /// Flag requiring a value was given without one.
    MissingValue(&'static str),
    /// `--game` value was not `pong`, `breakout`, or `rpg`.
    InvalidGame(String),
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
    /// `--record-stream` or `--replay-stream` path was empty or oversized.
    InvalidPath(&'static str),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8Argument => write!(f, "argument contains invalid non-UTF-8 bytes"),
            Self::UnknownFlag(flag) => write!(f, "unknown flag: {flag}"),
            Self::UnexpectedPositional(arg) => write!(f, "unexpected positional argument: {arg}"),
            Self::MissingValue(flag) => write!(f, "missing value for {flag}"),
            Self::InvalidGame(val) => {
                write!(f, "invalid --game '{val}' (expected: pong, breakout, rpg)")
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
            Self::InvalidPath(msg) => write!(f, "invalid stream path: {msg}"),
        }
    }
}

impl std::error::Error for CliError {}

/// Returns the static `--help` usage banner.
pub const fn help_text() -> &'static str {
    "play-arcade 0.1.0 - Unified Deterministic Arcade Shell (Pong, Breakout, Monster RPG)\n\
\n\
USAGE:\n\
  play-arcade [OPTIONS]\n\
\n\
OPTIONS:\n\
  --game <pong|breakout|rpg>       Select arcade title (default: pong)\n\
  --seed <N>                       Deterministic u64 seed (default: 1972)\n\
  --hz <60|120|240>                Display cadence in Hz (default: 60)\n\
  --frames <N>                     Max frames to execute, 0..=60000 (default: 180)\n\
  --mode <headless|ascii|window>   Presentation mode (default: headless)\n\
  --demo                           Run autonomous deterministic demo\n\
  --scripted                       Read bounded command lines from stdin\n\
  --record-stream <PATH>           Write WCIS v1 input stream to PATH\n\
  --replay-stream <PATH>           Replay and verify WCIS v1 input stream from PATH\n\
  -h, --help                       Show this help message\n\
  -V, --version                    Show version string\n"
}

/// Returns the static `--version` string.
pub const fn version_text() -> &'static str {
    "play-arcade 0.1.0\n"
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

    let mut cfg = ArcadeConfig::default();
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

        let (flag, inline_val) = split_flag_value(token);
        match flag {
            "--game" => {
                let val = take_value("--game", inline_val, &raw_strings, &mut idx)?;
                cfg.title = parse_title(val)?;
            }
            "--seed" => {
                let val = take_value("--seed", inline_val, &raw_strings, &mut idx)?;
                cfg.seed = val
                    .parse::<u64>()
                    .map_err(|_| CliError::InvalidSeed(val.to_string()))?;
            }
            "--hz" => {
                let val = take_value("--hz", inline_val, &raw_strings, &mut idx)?;
                cfg.refresh_rate = parse_hz(val)?;
            }
            "--frames" => {
                let val = take_value("--frames", inline_val, &raw_strings, &mut idx)?;
                let frames = val
                    .parse::<u32>()
                    .map_err(|_| CliError::InvalidFrames(val.to_string()))?;
                if frames > MAX_DEMO_FRAMES {
                    return Err(CliError::FramesOutOfRange(frames));
                }
                cfg.frames = frames;
            }
            "--mode" => {
                let val = take_value("--mode", inline_val, &raw_strings, &mut idx)?;
                cfg.mode = parse_mode(val)?;
            }
            "--record-stream" => {
                let val = take_value("--record-stream", inline_val, &raw_strings, &mut idx)?;
                cfg.record_stream = Some(validate_stream_path(val)?);
            }
            "--replay-stream" => {
                let val = take_value("--replay-stream", inline_val, &raw_strings, &mut idx)?;
                cfg.replay_stream = Some(validate_stream_path(val)?);
            }
            _ if token.starts_with('-') => {
                return Err(CliError::UnknownFlag(token.to_string()));
            }
            _ => {
                return Err(CliError::UnexpectedPositional(token.to_string()));
            }
        }
    }

    if demo_flag && scripted_flag {
        return Err(CliError::ConflictingModes(
            "--demo and --scripted cannot be used together",
        ));
    }
    if cfg.replay_stream.is_some() && (demo_flag || scripted_flag) {
        return Err(CliError::ConflictingModes(
            "--replay-stream cannot be combined with --demo or --scripted",
        ));
    }
    if cfg.replay_stream.is_some() && cfg.record_stream.is_some() {
        return Err(CliError::ConflictingModes(
            "--replay-stream and --record-stream cannot be used together",
        ));
    }
    if cfg.mode == PresentationMode::Window && scripted_flag {
        return Err(CliError::ConflictingModes(
            "--mode window cannot be combined with --scripted",
        ));
    }
    if cfg.mode == PresentationMode::Window && cfg.replay_stream.is_some() {
        return Err(CliError::ConflictingModes(
            "--mode window cannot be combined with --replay-stream",
        ));
    }

    cfg.run_mode = if cfg.replay_stream.is_some() {
        RunMode::Replay
    } else if demo_flag {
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

fn parse_title(val: &str) -> Result<ArcadeTitle, CliError> {
    match val {
        "pong" => Ok(ArcadeTitle::Pong),
        "breakout" => Ok(ArcadeTitle::Breakout),
        "rpg" | "monster-rpg" => Ok(ArcadeTitle::MonsterRpg),
        _ => Err(CliError::InvalidGame(val.to_string())),
    }
}

fn parse_hz(val: &str) -> Result<RefreshRate, CliError> {
    match val {
        "60" => Ok(RefreshRate::Hz60),
        "120" => Ok(RefreshRate::Hz120),
        "240" => Ok(RefreshRate::Hz240),
        _ => Err(CliError::InvalidHz(val.to_string())),
    }
}

fn parse_mode(val: &str) -> Result<PresentationMode, CliError> {
    match val {
        "headless" => Ok(PresentationMode::Headless),
        "ascii" => Ok(PresentationMode::Ascii),
        "window" => Ok(PresentationMode::Window),
        _ => Err(CliError::InvalidMode(val.to_string())),
    }
}

fn validate_stream_path(val: &str) -> Result<PathBuf, CliError> {
    if val.is_empty() {
        return Err(CliError::InvalidPath("path must not be empty"));
    }
    if val.len() > MAX_PATH_BYTES {
        return Err(CliError::InvalidPath("path exceeds MAX_PATH_BYTES"));
    }
    if val.contains('\0') {
        return Err(CliError::InvalidPath("path contains NUL byte"));
    }
    Ok(PathBuf::from(val))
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

/// Write `text` to standard output safely (BrokenPipe returns `Ok(())`).
pub fn write_stdout_safe(text: &str) -> io::Result<()> {
    let stdout = io::stdout();
    let mut locked = stdout.lock();
    write_locked_safe(&mut locked, text)
}

/// Write `text` to standard error safely (BrokenPipe returns `Ok(())`).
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
/// newline, returns [`BoundedReadError::StreamFlood`] immediately so a
/// continuous non-newline stream cannot hang the process (`CWE-400` / `CWE-835`).
pub fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
    max_drain_bytes: usize,
) -> Result<Option<String>, BoundedReadError> {
    let mut buf_bytes = Vec::with_capacity(max_bytes.min(256));

    loop {
        let chunk = reader
            .fill_buf()
            .map_err(|e| BoundedReadError::IoError(e.to_string()))?;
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
            .map_err(|e| BoundedReadError::IoError(e.to_string()))?;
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
