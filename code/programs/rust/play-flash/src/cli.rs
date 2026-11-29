//! Hardened CLI parser, scripted command parser, and bounded I/O helpers for `play-flash`.

use std::ffi::OsString;
use std::fmt;
use std::fs::File;
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};

use swf_conformance_corpus::CorpusId;

/// Hard upper bound for external `.swf` files read by `--swf` (`16 MiB`, `CWE-400`).
pub const MAX_SWF_FILE_BYTES: usize = 16 * 1024 * 1024;

/// Hard upper bound for `UI11b` stream files read or written (`4 MiB`, `CWE-400`).
pub const MAX_STREAM_FILE_BYTES: usize = 4 * 1024 * 1024;

/// Maximum bytes accepted on any single interactive/scripted input line (`4 KiB`).
pub const MAX_INPUT_LINE_BYTES: usize = 4096;

/// Maximum bytes drained past [`MAX_INPUT_LINE_BYTES`] while searching for `\n` (`1 MiB`).
pub const MAX_LINE_DRAIN_BYTES: usize = 1_048_576;

/// Maximum length of the inline `--scripted` argument string (`64 KiB`).
pub const MAX_SCRIPTED_BYTES: usize = 65_536;

/// Maximum number of commands accepted in a single `--scripted` invocation (`1024`).
pub const MAX_SCRIPTED_COMMANDS: usize = 1024;

/// Minimum allowed `--frames` count.
pub const MIN_FRAMES: u32 = 1;

/// Maximum allowed `--frames` count.
pub const MAX_FRAMES: u32 = 1024;

/// Default frame count when `--frames` is omitted.
pub const DEFAULT_FRAMES: u32 = 4;

/// Minimum allowed `--fps` rate.
pub const MIN_FPS: u16 = 1;

/// Maximum allowed `--fps` rate.
pub const MAX_FPS: u16 = 240;

/// Default FPS when `--fps` is omitted.
pub const DEFAULT_FPS: u16 = 24;

/// Minimum allowed `--width` in terminal columns.
pub const MIN_ASCII_WIDTH: usize = 16;

/// Maximum allowed `--width` in terminal columns.
pub const MAX_ASCII_WIDTH: usize = 160;

/// Default terminal viewport width in columns.
pub const DEFAULT_ASCII_WIDTH: usize = 80;

/// Minimum allowed `--height` in terminal rows.
pub const MIN_ASCII_HEIGHT: usize = 8;

/// Maximum allowed `--height` in terminal rows.
pub const MAX_ASCII_HEIGHT: usize = 64;

/// Default terminal viewport height in rows.
pub const DEFAULT_ASCII_HEIGHT: usize = 24;

/// Maximum absolute finite pointer coordinate accepted by the shell (`1e9`).
pub const MAX_POINTER_COORD: f64 = 1.0e9;

/// Maximum byte length for a single key name token.
const MAX_KEY_NAME_BYTES: usize = 32;

/// Maximum byte length for a `fscommand` or `url` argument token.
const MAX_ARG_TOKEN_BYTES: usize = 2048;

/// Presentation mode selected via `--mode <ascii|headless|window>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellMode {
    /// Render each stepped frame to ASCII via `paint-vm-ascii`.
    Ascii,
    /// Step deterministically offscreen and emit SHA-256 digests without ASCII viewport art.
    Headless,
    /// Host via `window-core` (`FlashHostSession` with `WindowBackend`).
    Window,
}

/// High-level execution action derived from validated CLI flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunAction {
    /// Print CLI help and exit cleanly.
    Help,
    /// Deterministic multi-frame showcase (`--demo`).
    Demo,
    /// Run all 6 positive + 9 adversarial `SWF08` corpus checks (`--verify-corpus`).
    VerifyCorpus,
    /// Replay a recorded `UI11b` stream (`--replay-stream`).
    ReplayStream,
    /// Execute inline `--scripted` commands.
    Scripted,
    /// Step a selected `--movie` or `--swf` (or windowed session) for `--frames`.
    Playback,
    /// Read bounded interactive commands from `BufRead`.
    Interactive,
}

/// A parsed scripted or interactive host command.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptCommand {
    /// Advance the Flash player by one frame (`step`).
    Step,
    /// Move the pointer to logical stage coordinates (`move <x> <y>`).
    Move {
        /// Logical X stage coordinate.
        x: f64,
        /// Logical Y stage coordinate.
        y: f64,
    },
    /// Move pointer and press+release primary mouse button (`click <x> <y>`).
    Click {
        /// Logical X stage coordinate.
        x: f64,
        /// Logical Y stage coordinate.
        y: f64,
    },
    /// Press and release a key (`key <name>`).
    Key {
        /// Key name (e.g. `Enter`, `Space`, `ArrowLeft`, `a`).
        name: String,
    },
    /// Dispatch `fscommand(command, args)` through `FlashPlayer::player_dispatch_fscommand`.
    FsCommand {
        /// Command verb.
        command: String,
        /// Optional command argument string.
        args: String,
    },
    /// Dispatch `getURL` / `navigateToURL` through `FlashPlayer::player_navigate_url`.
    Url {
        /// Target URI string.
        uri: String,
        /// Target frame/window name.
        target: String,
    },
    /// Request shell termination (`quit`).
    Quit,
}

/// Validated CLI configuration for `play-flash`.
#[derive(Debug, Clone, PartialEq)]
pub struct CliConfig {
    /// Built-in `SWF08` corpus movie selected via `--movie`.
    pub movie: Option<CorpusId>,
    /// External `.swf` file path selected via `--swf`.
    pub swf_path: Option<PathBuf>,
    /// Whether `--demo` was requested.
    pub demo: bool,
    /// Whether `--verify-corpus` was requested.
    pub verify_corpus: bool,
    /// Selected presentation mode (`ascii`, `headless`, or `window`).
    pub mode: ShellMode,
    /// Number of frames to step (`1..=1024`).
    pub frames: u32,
    /// Whether `--frames` was explicitly supplied.
    pub frames_explicit: bool,
    /// Target frame cadence in Hz (`1..=240`).
    pub fps: u16,
    /// Whether `--fps` was explicitly supplied.
    pub fps_explicit: bool,
    /// ASCII viewport width in columns (`16..=160`).
    pub width: usize,
    /// ASCII viewport height in rows (`8..=64`).
    pub height: usize,
    /// Inline scripted commands (`--scripted`).
    pub scripted: Option<Vec<ScriptCommand>>,
    /// Path to write recorded `UI11b` stream (`--record-stream`).
    pub record_stream: Option<PathBuf>,
    /// Path to read `UI11b` stream (`--replay-stream`).
    pub replay_stream: Option<PathBuf>,
    /// Whether to display the PCM16 ring-buffer peak/RMS audio meter (`--audio-meter`).
    pub audio_meter: bool,
    /// Whether `-h` / `--help` was requested.
    pub help: bool,
}

impl Default for CliConfig {
    fn default() -> Self {
        Self {
            movie: None,
            swf_path: None,
            demo: false,
            verify_corpus: false,
            mode: ShellMode::Ascii,
            frames: DEFAULT_FRAMES,
            frames_explicit: false,
            fps: DEFAULT_FPS,
            fps_explicit: false,
            width: DEFAULT_ASCII_WIDTH,
            height: DEFAULT_ASCII_HEIGHT,
            scripted: None,
            record_stream: None,
            replay_stream: None,
            audio_meter: false,
            help: false,
        }
    }
}

impl CliConfig {
    /// Returns the resolved [`RunAction`] for this validated configuration.
    #[must_use]
    pub fn action(&self) -> RunAction {
        if self.help {
            RunAction::Help
        } else if self.verify_corpus {
            RunAction::VerifyCorpus
        } else if self.demo {
            RunAction::Demo
        } else if self.replay_stream.is_some() {
            RunAction::ReplayStream
        } else if self.scripted.is_some() {
            RunAction::Scripted
        } else if self.movie.is_some()
            || self.swf_path.is_some()
            || self.mode == ShellMode::Window
            || self.frames_explicit
            || self.record_stream.is_some()
            || self.audio_meter
        {
            RunAction::Playback
        } else {
            RunAction::Interactive
        }
    }
}

/// Errors produced when parsing CLI arguments or scripted commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// An OS argument contained invalid UTF-8 (must exit with code `2`).
    InvalidUtf8Argument,
    /// Encountered an unrecognized flag.
    UnknownFlag(String),
    /// Encountered an unexpected positional argument.
    UnexpectedArgument(String),
    /// A value-taking flag lacked its value.
    MissingFlagValue(String),
    /// A flag was supplied more than once.
    DuplicateFlag(String),
    /// `--movie` slug did not match any of the 6 `SWF08` movies.
    InvalidMovieSlug(String),
    /// `--mode` did not match `ascii`, `headless`, or `window`.
    InvalidMode(String),
    /// `--frames` was outside `1..=1024` or non-numeric.
    InvalidFrames(String),
    /// `--fps` was outside `1..=240` or non-numeric.
    InvalidFps(String),
    /// `--width` was outside `16..=160` or non-numeric.
    InvalidWidth(String),
    /// `--height` was outside `8..=64` or non-numeric.
    InvalidHeight(String),
    /// `--swf` and `--movie` were supplied simultaneously.
    ConflictingMovieSource,
    /// `--record-stream` and `--replay-stream` were supplied simultaneously.
    ConflictingStreamModes,
    /// Incompatible flags/modes were combined.
    ConflictingModes(String),
    /// `--scripted` or interactive command syntax/bounds failed.
    InvalidScriptCommand(String),
    /// `--swf` or stream path was blank or contained NUL bytes.
    InvalidPath(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8Argument => {
                write!(f, "command-line argument contains invalid UTF-8")
            }
            Self::UnknownFlag(flag) => write!(f, "unknown flag: {flag}"),
            Self::UnexpectedArgument(arg) => write!(f, "unexpected positional argument: {arg}"),
            Self::MissingFlagValue(flag) => write!(f, "{flag} requires a value"),
            Self::DuplicateFlag(flag) => write!(f, "duplicate flag: {flag}"),
            Self::InvalidMovieSlug(slug) => write!(
                f,
                "unknown movie slug '{slug}' (expected shapes|timeline|buttons|avm1|avm2|audio or corpus-01-shapes..corpus-06-streaming-audio)"
            ),
            Self::InvalidMode(mode) => {
                write!(f, "invalid --mode '{mode}' (expected ascii|headless|window)")
            }
            Self::InvalidFrames(val) => {
                write!(f, "invalid --frames '{val}' (expected {MIN_FRAMES}..={MAX_FRAMES})")
            }
            Self::InvalidFps(val) => {
                write!(f, "invalid --fps '{val}' (expected {MIN_FPS}..={MAX_FPS})")
            }
            Self::InvalidWidth(val) => write!(
                f,
                "invalid --width '{val}' (expected {MIN_ASCII_WIDTH}..={MAX_ASCII_WIDTH})"
            ),
            Self::InvalidHeight(val) => write!(
                f,
                "invalid --height '{val}' (expected {MIN_ASCII_HEIGHT}..={MAX_ASCII_HEIGHT})"
            ),
            Self::ConflictingMovieSource => {
                write!(f, "--movie and --swf cannot be used together")
            }
            Self::ConflictingStreamModes => {
                write!(f, "--record-stream and --replay-stream cannot be used together")
            }
            Self::ConflictingModes(msg) => write!(f, "conflicting CLI options: {msg}"),
            Self::InvalidScriptCommand(msg) => write!(f, "invalid scripted command: {msg}"),
            Self::InvalidPath(msg) => write!(f, "invalid file path: {msg}"),
        }
    }
}

impl std::error::Error for CliError {}

/// Errors produced by bounded input/file reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundedReadError {
    /// Input line exceeded [`MAX_INPUT_LINE_BYTES`].
    LineTooLong,
    /// Overflow drain exceeded [`MAX_LINE_DRAIN_BYTES`].
    StreamFlood,
    /// Input bytes were not valid UTF-8.
    InvalidUtf8,
    /// File exceeded the allowed byte cap.
    FileTooLarge {
        /// Configured byte ceiling.
        limit: usize,
    },
    /// File was empty (`0` bytes).
    EmptyFile,
    /// Underlying filesystem or stream I/O failure.
    Io(String),
}

impl fmt::Display for BoundedReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LineTooLong => write!(f, "input line exceeded {MAX_INPUT_LINE_BYTES} bytes"),
            Self::StreamFlood => write!(
                f,
                "unterminated line flood exceeded {MAX_LINE_DRAIN_BYTES} bytes"
            ),
            Self::InvalidUtf8 => write!(f, "input contained invalid UTF-8"),
            Self::FileTooLarge { limit } => {
                write!(f, "file exceeded maximum size of {limit} bytes")
            }
            Self::EmptyFile => write!(f, "file is empty"),
            Self::Io(msg) => write!(f, "I/O read error: {msg}"),
        }
    }
}

impl std::error::Error for BoundedReadError {}

/// Returns the CLI usage help string.
#[must_use]
pub fn help_text() -> &'static str {
    "play-flash - Playable Flash SWF shell (SWF07/SWF08/UI11b/P2D02/MUS08)\n\
     \n\
     USAGE:\n\
       play-flash [OPTIONS]\n\
     \n\
     OPTIONS:\n\
       --movie <slug>          Built-in SWF08 movie: shapes|timeline|buttons|avm1|avm2|audio\n\
                               (or corpus-01-shapes..corpus-06-streaming-audio)\n\
       --swf <path>            Load external .swf file (bounded <= 16 MiB)\n\
       --demo                  Run deterministic multi-frame showcase\n\
       --verify-corpus         Run all 6 SWF08 positive + 9 CWE adversarial checks\n\
       --mode <mode>           Presentation mode: ascii (default) | headless | window\n\
       --frames <1..=1024>     Number of frames to step (default: 4)\n\
       --fps <1..=240>         Target cadence in Hz (default: 24)\n\
       --width <16..=160>      ASCII viewport columns (default: 80)\n\
       --height <8..=64>       ASCII viewport rows (default: 24)\n\
       --scripted <cmds>       Semicolon/newline-separated commands:\n\
                               step | move x y | click x y | key <name> |\n\
                               fscommand <cmd> [args] | url <uri> | quit\n\
       --record-stream <path>  Record UI11b deterministic input stream (<= 4 MiB)\n\
       --replay-stream <path>  Replay & verify UI11b deterministic input stream (<= 4 MiB)\n\
       --audio-meter           Render PCM16 ring-buffer SHA-256 + peak/RMS meter\n\
       -h, --help              Show this help message and exit\n"
}

/// Maps a built-in movie slug or short alias to a [`CorpusId`].
pub fn parse_movie_slug(slug: &str) -> Result<CorpusId, CliError> {
    match slug {
        "shapes" | "corpus-01-shapes" => Ok(CorpusId::Shapes),
        "timeline" | "corpus-02-timeline" => Ok(CorpusId::Timeline),
        "buttons" | "corpus-03-buttons" => Ok(CorpusId::Buttons),
        "avm1" | "corpus-04-avm1-math" => Ok(CorpusId::Avm1Math),
        "avm2" | "corpus-05-avm2-oop" => Ok(CorpusId::Avm2Oop),
        "audio" | "corpus-06-streaming-audio" => Ok(CorpusId::StreamingAudio),
        _ => Err(CliError::InvalidMovieSlug(slug.to_string())),
    }
}

/// Parses OS command-line arguments (excluding `argv[0]`), rejecting invalid UTF-8 cleanly.
pub fn parse_cli_args_os<I>(args: I) -> Result<CliConfig, CliError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut utf8_args = Vec::new();
    for raw in args {
        let s = raw
            .into_string()
            .map_err(|_| CliError::InvalidUtf8Argument)?;
        utf8_args.push(s);
    }
    parse_cli_args(utf8_args)
}

/// Parses command-line arguments (excluding `argv[0]`) into a validated [`CliConfig`].
pub fn parse_cli_args<I, S>(args: I) -> Result<CliConfig, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut cfg = CliConfig::default();
    let mut mode_seen = false;
    let mut width_seen = false;
    let mut height_seen = false;
    let mut iter = args.into_iter();

    while let Some(raw) = iter.next() {
        let arg = raw.as_ref();
        match arg {
            "-h" | "--help" => {
                cfg.help = true;
            }
            "--demo" => {
                if cfg.demo {
                    return Err(CliError::DuplicateFlag("--demo".to_string()));
                }
                cfg.demo = true;
            }
            "--verify-corpus" => {
                if cfg.verify_corpus {
                    return Err(CliError::DuplicateFlag("--verify-corpus".to_string()));
                }
                cfg.verify_corpus = true;
            }
            "--audio-meter" => {
                if cfg.audio_meter {
                    return Err(CliError::DuplicateFlag("--audio-meter".to_string()));
                }
                cfg.audio_meter = true;
            }
            "--movie" => {
                let val = take_value(&mut iter, "--movie")?;
                set_movie(&mut cfg, &val)?;
            }
            "--swf" => {
                let val = take_value(&mut iter, "--swf")?;
                set_swf(&mut cfg, &val)?;
            }
            "--mode" => {
                let val = take_value(&mut iter, "--mode")?;
                set_mode(&mut cfg, &mut mode_seen, &val)?;
            }
            "--frames" => {
                let val = take_value(&mut iter, "--frames")?;
                set_frames(&mut cfg, &val)?;
            }
            "--fps" => {
                let val = take_value(&mut iter, "--fps")?;
                set_fps(&mut cfg, &val)?;
            }
            "--width" => {
                let val = take_value(&mut iter, "--width")?;
                set_width(&mut cfg, &mut width_seen, &val)?;
            }
            "--height" => {
                let val = take_value(&mut iter, "--height")?;
                set_height(&mut cfg, &mut height_seen, &val)?;
            }
            "--scripted" => {
                let val = take_value(&mut iter, "--scripted")?;
                set_scripted(&mut cfg, &val)?;
            }
            "--record-stream" => {
                let val = take_value(&mut iter, "--record-stream")?;
                set_record_stream(&mut cfg, &val)?;
            }
            "--replay-stream" => {
                let val = take_value(&mut iter, "--replay-stream")?;
                set_replay_stream(&mut cfg, &val)?;
            }
            _ => {
                if let Some(val) = arg.strip_prefix("--movie=") {
                    set_movie(&mut cfg, val)?;
                } else if let Some(val) = arg.strip_prefix("--swf=") {
                    set_swf(&mut cfg, val)?;
                } else if let Some(val) = arg.strip_prefix("--mode=") {
                    set_mode(&mut cfg, &mut mode_seen, val)?;
                } else if let Some(val) = arg.strip_prefix("--frames=") {
                    set_frames(&mut cfg, val)?;
                } else if let Some(val) = arg.strip_prefix("--fps=") {
                    set_fps(&mut cfg, val)?;
                } else if let Some(val) = arg.strip_prefix("--width=") {
                    set_width(&mut cfg, &mut width_seen, val)?;
                } else if let Some(val) = arg.strip_prefix("--height=") {
                    set_height(&mut cfg, &mut height_seen, val)?;
                } else if let Some(val) = arg.strip_prefix("--scripted=") {
                    set_scripted(&mut cfg, val)?;
                } else if let Some(val) = arg.strip_prefix("--record-stream=") {
                    set_record_stream(&mut cfg, val)?;
                } else if let Some(val) = arg.strip_prefix("--replay-stream=") {
                    set_replay_stream(&mut cfg, val)?;
                } else if arg.starts_with('-') {
                    return Err(CliError::UnknownFlag(arg.to_string()));
                } else {
                    return Err(CliError::UnexpectedArgument(arg.to_string()));
                }
            }
        }
    }

    validate_flag_combinations(&cfg)?;
    Ok(cfg)
}

fn take_value<I, S>(iter: &mut I, flag: &str) -> Result<String, CliError>
where
    I: Iterator<Item = S>,
    S: AsRef<str>,
{
    iter.next()
        .map(|s| s.as_ref().to_string())
        .ok_or_else(|| CliError::MissingFlagValue(flag.to_string()))
}

fn validate_path_str(raw: &str, flag: &str) -> Result<PathBuf, CliError> {
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(CliError::InvalidPath(format!(
            "{flag} path must be non-empty and free of NUL bytes"
        )));
    }
    Ok(PathBuf::from(raw))
}

fn set_movie(cfg: &mut CliConfig, val: &str) -> Result<(), CliError> {
    if cfg.movie.is_some() {
        return Err(CliError::DuplicateFlag("--movie".to_string()));
    }
    if cfg.swf_path.is_some() {
        return Err(CliError::ConflictingMovieSource);
    }
    cfg.movie = Some(parse_movie_slug(val)?);
    Ok(())
}

fn set_swf(cfg: &mut CliConfig, val: &str) -> Result<(), CliError> {
    if cfg.swf_path.is_some() {
        return Err(CliError::DuplicateFlag("--swf".to_string()));
    }
    if cfg.movie.is_some() {
        return Err(CliError::ConflictingMovieSource);
    }
    cfg.swf_path = Some(validate_path_str(val, "--swf")?);
    Ok(())
}

fn set_mode(cfg: &mut CliConfig, seen: &mut bool, val: &str) -> Result<(), CliError> {
    if *seen {
        return Err(CliError::DuplicateFlag("--mode".to_string()));
    }
    *seen = true;
    cfg.mode = match val {
        "ascii" => ShellMode::Ascii,
        "headless" => ShellMode::Headless,
        "window" => ShellMode::Window,
        _ => return Err(CliError::InvalidMode(val.to_string())),
    };
    Ok(())
}

fn set_frames(cfg: &mut CliConfig, val: &str) -> Result<(), CliError> {
    if cfg.frames_explicit {
        return Err(CliError::DuplicateFlag("--frames".to_string()));
    }
    let parsed = val
        .parse::<u32>()
        .map_err(|_| CliError::InvalidFrames(val.to_string()))?;
    if !(MIN_FRAMES..=MAX_FRAMES).contains(&parsed) {
        return Err(CliError::InvalidFrames(val.to_string()));
    }
    cfg.frames = parsed;
    cfg.frames_explicit = true;
    Ok(())
}

fn set_fps(cfg: &mut CliConfig, val: &str) -> Result<(), CliError> {
    if cfg.fps_explicit {
        return Err(CliError::DuplicateFlag("--fps".to_string()));
    }
    let parsed = val
        .parse::<u16>()
        .map_err(|_| CliError::InvalidFps(val.to_string()))?;
    if !(MIN_FPS..=MAX_FPS).contains(&parsed) {
        return Err(CliError::InvalidFps(val.to_string()));
    }
    cfg.fps = parsed;
    cfg.fps_explicit = true;
    Ok(())
}

fn set_width(cfg: &mut CliConfig, seen: &mut bool, val: &str) -> Result<(), CliError> {
    if *seen {
        return Err(CliError::DuplicateFlag("--width".to_string()));
    }
    *seen = true;
    let parsed = val
        .parse::<usize>()
        .map_err(|_| CliError::InvalidWidth(val.to_string()))?;
    if !(MIN_ASCII_WIDTH..=MAX_ASCII_WIDTH).contains(&parsed) {
        return Err(CliError::InvalidWidth(val.to_string()));
    }
    cfg.width = parsed;
    Ok(())
}

fn set_height(cfg: &mut CliConfig, seen: &mut bool, val: &str) -> Result<(), CliError> {
    if *seen {
        return Err(CliError::DuplicateFlag("--height".to_string()));
    }
    *seen = true;
    let parsed = val
        .parse::<usize>()
        .map_err(|_| CliError::InvalidHeight(val.to_string()))?;
    if !(MIN_ASCII_HEIGHT..=MAX_ASCII_HEIGHT).contains(&parsed) {
        return Err(CliError::InvalidHeight(val.to_string()));
    }
    cfg.height = parsed;
    Ok(())
}

fn set_scripted(cfg: &mut CliConfig, val: &str) -> Result<(), CliError> {
    if cfg.scripted.is_some() {
        return Err(CliError::DuplicateFlag("--scripted".to_string()));
    }
    cfg.scripted = Some(parse_script_commands(val)?);
    Ok(())
}

fn set_record_stream(cfg: &mut CliConfig, val: &str) -> Result<(), CliError> {
    if cfg.record_stream.is_some() {
        return Err(CliError::DuplicateFlag("--record-stream".to_string()));
    }
    if cfg.replay_stream.is_some() {
        return Err(CliError::ConflictingStreamModes);
    }
    cfg.record_stream = Some(validate_path_str(val, "--record-stream")?);
    Ok(())
}

fn set_replay_stream(cfg: &mut CliConfig, val: &str) -> Result<(), CliError> {
    if cfg.replay_stream.is_some() {
        return Err(CliError::DuplicateFlag("--replay-stream".to_string()));
    }
    if cfg.record_stream.is_some() {
        return Err(CliError::ConflictingStreamModes);
    }
    cfg.replay_stream = Some(validate_path_str(val, "--replay-stream")?);
    Ok(())
}

fn validate_flag_combinations(cfg: &CliConfig) -> Result<(), CliError> {
    if cfg.help {
        return Ok(());
    }
    if cfg.verify_corpus {
        if cfg.demo {
            return Err(CliError::ConflictingModes(
                "--verify-corpus cannot be combined with --demo".to_string(),
            ));
        }
        if cfg.movie.is_some() || cfg.swf_path.is_some() {
            return Err(CliError::ConflictingModes(
                "--verify-corpus cannot be combined with --movie or --swf".to_string(),
            ));
        }
        if cfg.scripted.is_some() {
            return Err(CliError::ConflictingModes(
                "--verify-corpus cannot be combined with --scripted".to_string(),
            ));
        }
        if cfg.record_stream.is_some() || cfg.replay_stream.is_some() {
            return Err(CliError::ConflictingModes(
                "--verify-corpus cannot be combined with --record-stream or --replay-stream"
                    .to_string(),
            ));
        }
        if cfg.mode == ShellMode::Window {
            return Err(CliError::ConflictingModes(
                "--verify-corpus cannot be combined with --mode window".to_string(),
            ));
        }
    }
    if cfg.demo {
        if cfg.scripted.is_some() {
            return Err(CliError::ConflictingModes(
                "--demo cannot be combined with --scripted".to_string(),
            ));
        }
        if cfg.record_stream.is_some() {
            return Err(CliError::ConflictingModes(
                "--demo cannot be combined with --record-stream".to_string(),
            ));
        }
        if cfg.replay_stream.is_some() {
            return Err(CliError::ConflictingModes(
                "--demo cannot be combined with --replay-stream".to_string(),
            ));
        }
        if cfg.mode == ShellMode::Window {
            return Err(CliError::ConflictingModes(
                "--demo cannot be combined with --mode window".to_string(),
            ));
        }
    }
    if cfg.mode == ShellMode::Window {
        if cfg.scripted.is_some() {
            return Err(CliError::ConflictingModes(
                "--mode window cannot be combined with --scripted".to_string(),
            ));
        }
        if cfg.record_stream.is_some() {
            return Err(CliError::ConflictingModes(
                "--mode window cannot be combined with --record-stream".to_string(),
            ));
        }
        if cfg.replay_stream.is_some() {
            return Err(CliError::ConflictingModes(
                "--mode window cannot be combined with --replay-stream".to_string(),
            ));
        }
    }
    if cfg.scripted.is_some() && cfg.replay_stream.is_some() {
        return Err(CliError::ConflictingModes(
            "--scripted cannot be combined with --replay-stream".to_string(),
        ));
    }
    if cfg.frames_explicit && (cfg.scripted.is_some() || cfg.replay_stream.is_some()) {
        return Err(CliError::ConflictingModes(
            "--frames cannot be combined with --scripted or --replay-stream".to_string(),
        ));
    }
    Ok(())
}

/// Parses a semicolon- or newline-delimited list of scripted commands.
pub fn parse_script_commands(raw: &str) -> Result<Vec<ScriptCommand>, CliError> {
    if raw.len() > MAX_SCRIPTED_BYTES {
        return Err(CliError::InvalidScriptCommand(format!(
            "scripted input exceeded {MAX_SCRIPTED_BYTES} bytes"
        )));
    }
    let mut out = Vec::new();
    for segment in raw.split([';', '\n']) {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            continue;
        }
        if out.len() >= MAX_SCRIPTED_COMMANDS {
            return Err(CliError::InvalidScriptCommand(format!(
                "exceeded maximum of {MAX_SCRIPTED_COMMANDS} commands"
            )));
        }
        out.push(parse_single_script_command(trimmed)?);
    }
    if out.is_empty() {
        return Err(CliError::InvalidScriptCommand(
            "command list must contain at least one command".to_string(),
        ));
    }
    Ok(out)
}

/// Parses a single scripted or interactive command line.
pub fn parse_single_script_command(line: &str) -> Result<ScriptCommand, CliError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Err(CliError::InvalidScriptCommand("empty command".to_string()));
    }
    let mut parts = trimmed.split_ascii_whitespace();
    let verb = parts
        .next()
        .ok_or_else(|| CliError::InvalidScriptCommand("missing command verb".to_string()))?;

    match verb {
        "step" => {
            if parts.next().is_some() {
                return Err(CliError::InvalidScriptCommand(
                    "'step' takes no arguments".to_string(),
                ));
            }
            Ok(ScriptCommand::Step)
        }
        "quit" | "q" | "exit" => {
            if parts.next().is_some() {
                return Err(CliError::InvalidScriptCommand(
                    "'quit' takes no arguments".to_string(),
                ));
            }
            Ok(ScriptCommand::Quit)
        }
        "move" => {
            let (x, y) = parse_xy(&mut parts, "move")?;
            Ok(ScriptCommand::Move { x, y })
        }
        "click" => {
            let (x, y) = parse_xy(&mut parts, "click")?;
            Ok(ScriptCommand::Click { x, y })
        }
        "key" => {
            let name = parts.next().ok_or_else(|| {
                CliError::InvalidScriptCommand("'key' requires a key name".to_string())
            })?;
            if parts.next().is_some() {
                return Err(CliError::InvalidScriptCommand(
                    "'key' takes exactly one key name".to_string(),
                ));
            }
            if name.len() > MAX_KEY_NAME_BYTES {
                return Err(CliError::InvalidScriptCommand(
                    "key name exceeds 32 bytes".to_string(),
                ));
            }
            Ok(ScriptCommand::Key {
                name: name.to_string(),
            })
        }
        "fscommand" => {
            let cmd = parts.next().ok_or_else(|| {
                CliError::InvalidScriptCommand("'fscommand' requires a command verb".to_string())
            })?;
            if cmd.len() > MAX_ARG_TOKEN_BYTES {
                return Err(CliError::InvalidScriptCommand(
                    "fscommand verb too long".to_string(),
                ));
            }
            let args = parts.collect::<Vec<_>>().join(" ");
            if args.len() > MAX_ARG_TOKEN_BYTES {
                return Err(CliError::InvalidScriptCommand(
                    "fscommand arguments too long".to_string(),
                ));
            }
            Ok(ScriptCommand::FsCommand {
                command: cmd.to_string(),
                args,
            })
        }
        "url" => {
            let uri = parts.next().ok_or_else(|| {
                CliError::InvalidScriptCommand("'url' requires a URI".to_string())
            })?;
            let target = parts.next().unwrap_or("_self");
            if parts.next().is_some() {
                return Err(CliError::InvalidScriptCommand(
                    "'url' accepts at most <uri> [target]".to_string(),
                ));
            }
            if uri.len() > MAX_ARG_TOKEN_BYTES || target.len() > MAX_KEY_NAME_BYTES {
                return Err(CliError::InvalidScriptCommand(
                    "url arguments exceed allowed length".to_string(),
                ));
            }
            Ok(ScriptCommand::Url {
                uri: uri.to_string(),
                target: target.to_string(),
            })
        }
        other => Err(CliError::InvalidScriptCommand(format!(
            "unknown command '{other}'"
        ))),
    }
}

fn parse_xy<'a, I>(parts: &mut I, cmd_name: &str) -> Result<(f64, f64), CliError>
where
    I: Iterator<Item = &'a str>,
{
    let sx = parts
        .next()
        .ok_or_else(|| CliError::InvalidScriptCommand(format!("'{cmd_name}' requires <x> <y>")))?;
    let sy = parts
        .next()
        .ok_or_else(|| CliError::InvalidScriptCommand(format!("'{cmd_name}' requires <x> <y>")))?;
    if parts.next().is_some() {
        return Err(CliError::InvalidScriptCommand(format!(
            "'{cmd_name}' takes exactly two coordinates"
        )));
    }
    let x = parse_finite_coord(sx, cmd_name)?;
    let y = parse_finite_coord(sy, cmd_name)?;
    Ok((x, y))
}

fn parse_finite_coord(raw: &str, cmd_name: &str) -> Result<f64, CliError> {
    let val = raw.parse::<f64>().map_err(|_| {
        CliError::InvalidScriptCommand(format!("'{cmd_name}' invalid coordinate '{raw}'"))
    })?;
    if !val.is_finite() || val.abs() > MAX_POINTER_COORD {
        return Err(CliError::InvalidScriptCommand(format!(
            "'{cmd_name}' coordinate '{raw}' must be finite and within +/-{MAX_POINTER_COORD}"
        )));
    }
    Ok(val)
}

/// Reads up to `max_bytes` from `path` using [`Read::take`] (`max_bytes + 1`), rejecting oversized or empty files.
pub fn read_bounded_file(path: &Path, max_bytes: usize) -> Result<Vec<u8>, BoundedReadError> {
    let file = File::open(path).map_err(|e| BoundedReadError::Io(e.to_string()))?;
    let cap = (max_bytes as u64).saturating_add(1);
    let mut limited = file.take(cap);
    let mut buf = Vec::new();
    limited
        .read_to_end(&mut buf)
        .map_err(|e| BoundedReadError::Io(e.to_string()))?;
    if buf.len() > max_bytes {
        return Err(BoundedReadError::FileTooLarge { limit: max_bytes });
    }
    if buf.is_empty() {
        return Err(BoundedReadError::EmptyFile);
    }
    Ok(buf)
}

/// Reads a single `\n`-terminated line from `reader` bounded by `max_len` bytes.
pub fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    max_len: usize,
) -> Result<Option<String>, BoundedReadError> {
    let mut collected = Vec::new();
    let mut saw_any = false;

    loop {
        let available = reader
            .fill_buf()
            .map_err(|e| BoundedReadError::Io(e.to_string()))?;
        if available.is_empty() {
            if !saw_any {
                return Ok(None);
            }
            break;
        }
        saw_any = true;

        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let new_len = collected.len().saturating_add(pos);
            if new_len > max_len {
                reader.consume(pos + 1);
                return Err(BoundedReadError::LineTooLong);
            }
            collected.extend_from_slice(&available[..pos]);
            reader.consume(pos + 1);
            break;
        }

        let chunk_len = available.len();
        if collected.len().saturating_add(chunk_len) > max_len {
            reader.consume(chunk_len);
            drain_until_newline(reader)?;
            return Err(BoundedReadError::LineTooLong);
        }
        collected.extend_from_slice(available);
        reader.consume(chunk_len);
    }

    if collected.last() == Some(&b'\r') {
        collected.pop();
    }

    let text = String::from_utf8(collected).map_err(|_| BoundedReadError::InvalidUtf8)?;
    Ok(Some(text))
}

fn drain_until_newline<R: BufRead>(reader: &mut R) -> Result<(), BoundedReadError> {
    let mut drained = 0usize;
    loop {
        let available = reader
            .fill_buf()
            .map_err(|e| BoundedReadError::Io(e.to_string()))?;
        if available.is_empty() {
            return Ok(());
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            reader.consume(pos + 1);
            return Ok(());
        }
        let len = available.len();
        reader.consume(len);
        drained = drained.saturating_add(len);
        if drained > MAX_LINE_DRAIN_BYTES {
            return Err(BoundedReadError::StreamFlood);
        }
    }
}
