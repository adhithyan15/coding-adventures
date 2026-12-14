//! Hardened CLI parser, bounded stream readers, and BrokenPipe-safe I/O (`play-gameboy`).
//!
//! Enforces fail-closed validation of all command-line flags, numeric bounds,
//! path lengths, and mutually exclusive execution modes before touching any
//! simulation, filesystem, or windowing state (`CWE-20` / `CWE-400` / `CWE-835`).

use crate::demo_roms::DemoRomKind;
use crate::renderer::{
    DEFAULT_ASCII_HEIGHT, DEFAULT_ASCII_WIDTH, MAX_ASCII_HEIGHT, MAX_ASCII_WIDTH, MIN_ASCII_HEIGHT,
    MIN_ASCII_WIDTH,
};
use sim_gameboy_apu_mbc::{
    DEFAULT_SAMPLE_RATE_HZ, MAX_ROM_BYTES, MAX_SAMPLE_RATE_HZ, MIN_SAMPLE_RATE_HZ,
};
use sim_gameboy_ppu::DmgPalettePreset;
use std::ffi::OsString;
use std::fmt;
use std::io::{self, BufRead, ErrorKind, Write};
use std::path::PathBuf;

/// Minimum frames allowed for `--frames` (`1`).
pub const MIN_FRAMES: u32 = 1;

/// Maximum frames allowed for `--frames` and scripted/replay runs (`1024`, `CWE-400`).
pub const MAX_FRAMES: u32 = 1024;

/// Default frames executed when `--frames` is omitted (`8`).
pub const DEFAULT_FRAMES: u32 = 8;

/// Maximum `.gb` ROM file bytes read from `--gb <path>` (`8 MiB`).
pub const MAX_GB_FILE_BYTES: usize = MAX_ROM_BYTES;

/// Maximum `WCIS` v1 stream file bytes read or written (`4 MiB`).
pub const MAX_WCIS_FILE_BYTES: usize = 4 * 1024 * 1024;

/// Maximum path length in bytes for `--gb`, `--record-stream`, and `--replay-stream`.
pub const MAX_PATH_BYTES: usize = 4_096;

/// Maximum length in bytes accepted for inline `--scripted <cmds>`.
pub const MAX_SCRIPT_BYTES: usize = 65_536;

/// Maximum number of commands permitted in a single `--scripted` run (`CWE-835`).
pub const MAX_SCRIPT_COMMANDS: usize = 4_096;

/// Maximum UTF-8 bytes accepted for a single stdin line in `--scripted -` (`CWE-400`).
pub const MAX_INPUT_LINE_BYTES: usize = 4_096;

/// Maximum bytes drained past `MAX_INPUT_LINE_BYTES` seeking `\n` or EOF (`CWE-835`).
pub const MAX_LINE_DRAIN_BYTES: usize = 1_048_576;

/// Presentation mode selected via `--mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentationMode {
    /// Render downsampled luminance ASCII + 1-row sanitized HUD strip.
    Ascii,
    /// Pure headless execution emitting summary (and optional `--audio-meter`).
    Headless,
    /// Software `window-core` host loop emitting summary (and optional `--audio-meter`).
    Window,
}

impl PresentationMode {
    /// Canonical lowercase CLI slug.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Ascii => "ascii",
            Self::Headless => "headless",
            Self::Window => "window",
        }
    }
}

impl fmt::Display for PresentationMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// Execution driver mode inferred from CLI flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    /// Fixed-frame deterministic run (default when no driver flag is given).
    Run,
    /// Autonomous showcase across all 3 built-in demo ROMs (`--demo`).
    Demo,
    /// Scripted command sequence (`--scripted <cmds>`).
    Scripted,
    /// `WCIS` v1 input stream replay (`--replay-stream <path>`).
    Replay,
}

impl RunMode {
    /// Canonical lowercase CLI slug.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Demo => "demo",
            Self::Scripted => "scripted",
            Self::Replay => "replay",
        }
    }
}

/// Cartridge source selected via `--rom` or `--gb`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RomSource {
    /// Clean-room built-in demo ROM (`testcard`, `sprite-mover`, `stat-raster`).
    BuiltIn(DemoRomKind),
    /// External DMG (`.gb`) file path capped at `MAX_GB_FILE_BYTES`.
    ExternalGb(PathBuf),
}

/// Validated configuration parsed from command-line arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GbCliConfig {
    /// Selected ROM source (`BuiltIn(Testcard)` by default).
    pub rom_source: RomSource,
    /// Presentation target (`ascii`, `headless`, or `window`).
    pub mode: PresentationMode,
    /// Execution driver (`run`, `demo`, `scripted`, or `replay`).
    pub run_mode: RunMode,
    /// Frame count (`1..=1024`).
    pub frames: u32,
    /// DMG APU audio sample rate in Hz (`8_000..=192_000`).
    pub sample_rate_hz: u32,
    /// Terminal ASCII viewport width in columns (`16..=160`).
    pub width: u16,
    /// Terminal ASCII viewport height in rows (`8..=64`).
    pub height: u16,
    /// DMG LCD palette preset (`DmgGreen` or `DmgGrey`).
    pub palette: DmgPalettePreset,
    /// Inline scripted commands (or `"-"` for bounded stdin) when `--scripted` is used.
    pub scripted: Option<String>,
    /// Optional `WCIS` v1 recording output path.
    pub record_stream: Option<PathBuf>,
    /// Optional `WCIS` v1 replay input path.
    pub replay_stream: Option<PathBuf>,
    /// Emit DMG stereo PCM16 audio meter telemetry across all modes.
    pub audio_meter: bool,
}

impl Default for GbCliConfig {
    fn default() -> Self {
        Self {
            rom_source: RomSource::BuiltIn(DemoRomKind::Testcard),
            mode: PresentationMode::Ascii,
            run_mode: RunMode::Run,
            frames: DEFAULT_FRAMES,
            sample_rate_hz: DEFAULT_SAMPLE_RATE_HZ,
            width: DEFAULT_ASCII_WIDTH,
            height: DEFAULT_ASCII_HEIGHT,
            palette: DmgPalettePreset::DmgGreen,
            scripted: None,
            record_stream: None,
            replay_stream: None,
            audio_meter: false,
        }
    }
}

/// Top-level CLI dispatch action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    /// Print `--help` / `-h` text and exit `0`.
    Help,
    /// Print `--version` / `-V` text and exit `0`.
    Version,
    /// Execute `play-gameboy` with the validated configuration.
    Run(GbCliConfig),
}

/// Typed CLI parsing error (exit code `2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// An OS argument contained invalid non-UTF-8 sequences (`CWE-20`).
    InvalidUtf8Argument,
    /// Unrecognized flag was passed.
    UnknownFlag(String),
    /// Unexpected positional argument was passed.
    UnexpectedPositional(String),
    /// Flag requiring a value was given without one.
    MissingValue(&'static str),
    /// `--rom` value was not `testcard`, `sprite-mover`, or `stat-raster`.
    InvalidRom(String),
    /// `--mode` value was not `ascii`, `headless`, or `window`.
    InvalidMode(String),
    /// `--palette` value was not `green` or `grey`.
    InvalidPalette(String),
    /// `--frames` could not be parsed as `u32` or was outside `1..=1024`.
    InvalidFrames(String),
    /// `--sample-rate` could not be parsed as `u32` or was outside `8000..=192000`.
    InvalidSampleRate(String),
    /// `--width` could not be parsed as `u16` or was outside `16..=160`.
    InvalidWidth(String),
    /// `--height` could not be parsed as `u16` or was outside `8..=64`.
    InvalidHeight(String),
    /// `--gb`, `--record-stream`, or `--replay-stream` path was empty, had NUL, or exceeded `MAX_PATH_BYTES`.
    InvalidPath(&'static str),
    /// `--scripted` argument exceeded `MAX_SCRIPT_BYTES`.
    ScriptTooLong,
    /// Mutually exclusive CLI flags were combined.
    ConflictingModes(&'static str),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8Argument => write!(f, "argument contains invalid non-UTF-8 bytes"),
            Self::UnknownFlag(flag) => write!(f, "unknown flag: {flag}"),
            Self::UnexpectedPositional(arg) => write!(f, "unexpected positional argument: {arg}"),
            Self::MissingValue(flag) => write!(f, "missing value for {flag}"),
            Self::InvalidRom(val) => {
                write!(
                    f,
                    "invalid --rom '{val}' (expected: testcard, sprite-mover, stat-raster)"
                )
            }
            Self::InvalidMode(val) => {
                write!(
                    f,
                    "invalid --mode '{val}' (expected: ascii, headless, window)"
                )
            }
            Self::InvalidPalette(val) => {
                write!(f, "invalid --palette '{val}' (expected: green, grey)")
            }
            Self::InvalidFrames(val) => {
                write!(
                    f,
                    "invalid --frames '{val}' (expected integer in {MIN_FRAMES}..={MAX_FRAMES})"
                )
            }
            Self::InvalidSampleRate(val) => write!(
                f,
                "invalid --sample-rate '{val}' (expected integer in {MIN_SAMPLE_RATE_HZ}..={MAX_SAMPLE_RATE_HZ})"
            ),
            Self::InvalidWidth(val) => write!(
                f,
                "invalid --width '{val}' (expected integer in {MIN_ASCII_WIDTH}..={MAX_ASCII_WIDTH})"
            ),
            Self::InvalidHeight(val) => write!(
                f,
                "invalid --height '{val}' (expected integer in {MIN_ASCII_HEIGHT}..={MAX_ASCII_HEIGHT})"
            ),
            Self::InvalidPath(msg) => write!(f, "invalid path: {msg}"),
            Self::ScriptTooLong => {
                write!(f, "--scripted payload exceeds {MAX_SCRIPT_BYTES} bytes")
            }
            Self::ConflictingModes(msg) => write!(f, "conflicting options: {msg}"),
        }
    }
}

impl std::error::Error for CliError {}

/// Static `--help` usage text.
pub const fn help_text() -> &'static str {
    "play-gameboy 0.1.0 - Deterministic Game Boy (DMG) Console Shell\n\
\n\
USAGE:\n\
  play-gameboy [OPTIONS]\n\
\n\
OPTIONS:\n\
  --rom <testcard|sprite-mover|stat-raster>  Select built-in demo ROM (default: testcard)\n\
  --gb <PATH>                                Load external DMG .gb ROM file (<= 8 MiB)\n\
  --demo                                     Run short showcase of all 3 built-in ROMs\n\
  --mode <ascii|headless|window>             Presentation mode (default: ascii)\n\
  --frames <1..=1024>                        Number of DMG frames to simulate (default: 8)\n\
  --sample-rate <8000..=192000>              DMG APU PCM sample rate in Hz (default: 44100)\n\
  --width <16..=160>                         ASCII viewport columns (default: 80)\n\
  --height <8..=64>                          ASCII viewport rows incl. HUD (default: 24)\n\
  --palette <green|grey>                     DMG LCD 4-shade palette preset (default: green)\n\
  --scripted <CMDS>                          Run scripted commands (or '-' for stdin)\n\
  --record-stream <PATH>                     Record WCIS v1 input stream (<= 4 MiB)\n\
  --replay-stream <PATH>                     Replay and verify WCIS v1 input stream (<= 4 MiB)\n\
  --audio-meter                              Emit DMG stereo PCM16 peak/RMS/SHA-256 meter\n\
  -h, --help                                 Show this help text\n\
  -V, --version                              Show version string\n"
}

/// Static `--version` banner.
pub const fn version_text() -> &'static str {
    "play-gameboy 0.1.0\n"
}

/// Parse OS arguments safely without panicking on non-UTF-8 arguments.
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

    let mut cfg = GbCliConfig::default();
    let mut rom_explicit = false;
    let mut gb_path: Option<PathBuf> = None;
    let mut demo_flag = false;
    let mut frames_explicit = false;
    let mut idx = 0usize;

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
        if token == "--audio-meter" {
            cfg.audio_meter = true;
            idx += 1;
            continue;
        }

        let (flag, inline_val) = split_flag_value(token);
        match flag {
            "--rom" => {
                let val = take_value("--rom", inline_val, &raw_strings, &mut idx)?;
                let kind = DemoRomKind::from_slug(val)
                    .ok_or_else(|| CliError::InvalidRom(val.to_string()))?;
                cfg.rom_source = RomSource::BuiltIn(kind);
                rom_explicit = true;
            }
            "--gb" => {
                let val = take_value("--gb", inline_val, &raw_strings, &mut idx)?;
                gb_path = Some(validate_path(val)?);
            }
            "--mode" => {
                let val = take_value("--mode", inline_val, &raw_strings, &mut idx)?;
                cfg.mode = parse_mode(val)?;
            }
            "--palette" => {
                let val = take_value("--palette", inline_val, &raw_strings, &mut idx)?;
                cfg.palette = parse_palette(val)?;
            }
            "--frames" => {
                let val = take_value("--frames", inline_val, &raw_strings, &mut idx)?;
                let frames = val
                    .parse::<u32>()
                    .map_err(|_| CliError::InvalidFrames(val.to_string()))?;
                if !(MIN_FRAMES..=MAX_FRAMES).contains(&frames) {
                    return Err(CliError::InvalidFrames(val.to_string()));
                }
                cfg.frames = frames;
                frames_explicit = true;
            }
            "--sample-rate" => {
                let val = take_value("--sample-rate", inline_val, &raw_strings, &mut idx)?;
                let hz = val
                    .parse::<u32>()
                    .map_err(|_| CliError::InvalidSampleRate(val.to_string()))?;
                if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&hz) {
                    return Err(CliError::InvalidSampleRate(val.to_string()));
                }
                cfg.sample_rate_hz = hz;
            }
            "--width" => {
                let val = take_value("--width", inline_val, &raw_strings, &mut idx)?;
                let w = val
                    .parse::<u16>()
                    .map_err(|_| CliError::InvalidWidth(val.to_string()))?;
                if !(MIN_ASCII_WIDTH..=MAX_ASCII_WIDTH).contains(&w) {
                    return Err(CliError::InvalidWidth(val.to_string()));
                }
                cfg.width = w;
            }
            "--height" => {
                let val = take_value("--height", inline_val, &raw_strings, &mut idx)?;
                let h = val
                    .parse::<u16>()
                    .map_err(|_| CliError::InvalidHeight(val.to_string()))?;
                if !(MIN_ASCII_HEIGHT..=MAX_ASCII_HEIGHT).contains(&h) {
                    return Err(CliError::InvalidHeight(val.to_string()));
                }
                cfg.height = h;
            }
            "--scripted" => {
                let val = take_value("--scripted", inline_val, &raw_strings, &mut idx)?;
                if val.len() > MAX_SCRIPT_BYTES {
                    return Err(CliError::ScriptTooLong);
                }
                cfg.scripted = Some(val.to_string());
            }
            "--record-stream" => {
                let val = take_value("--record-stream", inline_val, &raw_strings, &mut idx)?;
                cfg.record_stream = Some(validate_path(val)?);
            }
            "--replay-stream" => {
                let val = take_value("--replay-stream", inline_val, &raw_strings, &mut idx)?;
                cfg.replay_stream = Some(validate_path(val)?);
            }
            _ if token.starts_with('-') => {
                return Err(CliError::UnknownFlag(token.to_string()));
            }
            _ => {
                return Err(CliError::UnexpectedPositional(token.to_string()));
            }
        }
    }

    // Fail-closed conflicting mode checks (zero silent flag drops).
    if rom_explicit && gb_path.is_some() {
        return Err(CliError::ConflictingModes(
            "--rom and --gb cannot be used together",
        ));
    }
    if demo_flag && rom_explicit {
        return Err(CliError::ConflictingModes(
            "--demo and --rom cannot be used together",
        ));
    }
    if demo_flag && gb_path.is_some() {
        return Err(CliError::ConflictingModes(
            "--demo and --gb cannot be used together",
        ));
    }
    if cfg.record_stream.is_some() && cfg.replay_stream.is_some() {
        return Err(CliError::ConflictingModes(
            "--record-stream and --replay-stream cannot be used together",
        ));
    }
    if demo_flag && cfg.scripted.is_some() {
        return Err(CliError::ConflictingModes(
            "--demo and --scripted cannot be used together",
        ));
    }
    if demo_flag && cfg.record_stream.is_some() {
        return Err(CliError::ConflictingModes(
            "--demo and --record-stream cannot be used together",
        ));
    }
    if demo_flag && cfg.replay_stream.is_some() {
        return Err(CliError::ConflictingModes(
            "--demo and --replay-stream cannot be used together",
        ));
    }
    if demo_flag && cfg.mode == PresentationMode::Window {
        return Err(CliError::ConflictingModes(
            "--demo and --mode window cannot be used together",
        ));
    }
    if cfg.mode == PresentationMode::Window && cfg.scripted.is_some() {
        return Err(CliError::ConflictingModes(
            "--mode window and --scripted cannot be used together",
        ));
    }
    if cfg.mode == PresentationMode::Window && cfg.record_stream.is_some() {
        return Err(CliError::ConflictingModes(
            "--mode window and --record-stream cannot be used together",
        ));
    }
    if cfg.mode == PresentationMode::Window && cfg.replay_stream.is_some() {
        return Err(CliError::ConflictingModes(
            "--mode window and --replay-stream cannot be used together",
        ));
    }
    if frames_explicit && cfg.scripted.is_some() {
        return Err(CliError::ConflictingModes(
            "--frames and --scripted cannot be used together",
        ));
    }
    if frames_explicit && cfg.replay_stream.is_some() {
        return Err(CliError::ConflictingModes(
            "--frames and --replay-stream cannot be used together",
        ));
    }

    if let Some(path) = gb_path {
        cfg.rom_source = RomSource::ExternalGb(path);
    }

    cfg.run_mode = if cfg.replay_stream.is_some() {
        RunMode::Replay
    } else if cfg.scripted.is_some() {
        RunMode::Scripted
    } else if demo_flag {
        RunMode::Demo
    } else {
        RunMode::Run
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

fn parse_mode(val: &str) -> Result<PresentationMode, CliError> {
    match val {
        "ascii" => Ok(PresentationMode::Ascii),
        "headless" => Ok(PresentationMode::Headless),
        "window" => Ok(PresentationMode::Window),
        _ => Err(CliError::InvalidMode(val.to_string())),
    }
}

fn parse_palette(val: &str) -> Result<DmgPalettePreset, CliError> {
    match val {
        "green" => Ok(DmgPalettePreset::DmgGreen),
        "grey" | "gray" => Ok(DmgPalettePreset::DmgGrey),
        _ => Err(CliError::InvalidPalette(val.to_string())),
    }
}

fn validate_path(val: &str) -> Result<PathBuf, CliError> {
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

/// Write `text` to `writer`, treating `ErrorKind::BrokenPipe` as a clean `Ok(())`.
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

/// Errors raised by [`read_line_bounded`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundedReadError {
    /// A single line exceeded `MAX_INPUT_LINE_BYTES` before `\n`.
    LineTooLong,
    /// Input exceeded `MAX_INPUT_LINE_BYTES + MAX_LINE_DRAIN_BYTES` without `\n` (`CWE-835`).
    StreamFlood,
    /// Input line bytes were not valid UTF-8.
    InvalidUtf8,
    /// Underlying I/O error.
    IoError(String),
}

impl fmt::Display for BoundedReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LineTooLong => write!(f, "input line exceeded {MAX_INPUT_LINE_BYTES} bytes"),
            Self::StreamFlood => write!(
                f,
                "input stream exceeded {MAX_LINE_DRAIN_BYTES} drain bytes without newline"
            ),
            Self::InvalidUtf8 => write!(f, "input line contains invalid UTF-8"),
            Self::IoError(msg) => write!(f, "input read error: {msg}"),
        }
    }
}

impl std::error::Error for BoundedReadError {}

/// Read at most `max_bytes` for one `\n`-terminated UTF-8 line from `reader` (`CWE-400` / `CWE-835`).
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
    let mut drained = initial_drained;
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
