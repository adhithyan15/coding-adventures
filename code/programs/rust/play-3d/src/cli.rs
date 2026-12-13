//! # Hardened CLI & Bounded Stream Input Layer (`play-3d`)
//!
//! Provides OS-safe argument parsing (`std::env::args_os`), broken-pipe-safe
//! stdout/stderr writing, and bounded line reading (`CWE-400` / `CWE-835`) so
//! hostile non-Unicode arguments, closed pipes, and continuous non-newline
//! streams fail cleanly with typed errors and zero panics.

use game_flight_sim::CameraMode;
use game_labyrinth3d::RenderMode;
use std::ffi::OsString;
use std::fmt;
use std::io::{self, BufRead, ErrorKind, Write};
use std::path::PathBuf;
use window_cadence_input::RefreshRate;

/// Hard upper bound on simulated frames in demo, scripted, or replay runs (`CWE-400`).
pub const MAX_DEMO_FRAMES: u32 = 60_000;

/// Default frame count for `--demo` when `--frames` is omitted (3 seconds at 60 Hz).
pub const DEFAULT_DEMO_FRAMES: u32 = 180;

/// Default deterministic PRNG seed (`1992`).
pub const DEFAULT_SEED: u64 = 1992;

/// Default deterministic terrain heightfield seed (`42`).
pub const DEFAULT_TERRAIN_SEED: u64 = 42;

/// Default display refresh cadence in Hz.
pub const DEFAULT_REFRESH_HZ: u16 = 60;

/// Default software 3D framebuffer width in pixels.
pub const DEFAULT_FRAME_WIDTH: u32 = 320;

/// Default software 3D framebuffer height in pixels.
pub const DEFAULT_FRAME_HEIGHT: u32 = 200;

/// Maximum permitted software 3D framebuffer width in pixels (`CWE-400`).
pub const MAX_FRAME_WIDTH: u32 = 1_024;

/// Maximum permitted software 3D framebuffer height in pixels (`CWE-400`).
pub const MAX_FRAME_HEIGHT: u32 = 1_024;

/// Maximum UTF-8 bytes accepted for a single scripted or interactive input line (`CWE-400`).
pub const MAX_INPUT_LINE_BYTES: usize = 4_096;

/// Maximum bytes drained past `MAX_INPUT_LINE_BYTES` while seeking `\n` or EOF (`CWE-835`).
///
/// A continuous non-newline stream aborts cleanly once `MAX_LINE_DRAIN_BYTES`
/// is reached rather than spinning forever.
pub const MAX_LINE_DRAIN_BYTES: usize = 1_048_576;

/// Maximum consecutive invalid commands allowed in interactive mode before aborting (`CWE-835`).
pub const MAX_INVALID_ATTEMPTS: usize = 1_024;

/// Maximum raw `WindowEvent` entries admitted per rendered frame (`CWE-400`).
pub const MAX_EVENTS_PER_FRAME: usize = 256;

/// Maximum byte length permitted for `--record-stream`, `--replay-stream`,
/// `--record-fdr`, and `--replay-fdr` file paths.
pub const MAX_PATH_BYTES: usize = 4_096;

/// Which executable entry point is parsing CLI arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryKind {
    /// Unified `play-3d` launcher (`--game labyrinth|flight`).
    Launcher,
    /// Dedicated `play-labyrinth3d` executable.
    Labyrinth3d,
    /// Dedicated `play-flight-sim` executable.
    FlightSim,
}

impl BinaryKind {
    /// Executable binary name for help, version, and diagnostics.
    pub const fn bin_name(self) -> &'static str {
        match self {
            Self::Launcher => "play-3d",
            Self::Labyrinth3d => "play-labyrinth3d",
            Self::FlightSim => "play-flight-sim",
        }
    }

    /// Default game title associated with this binary.
    pub const fn default_title(self) -> GameTitle {
        match self {
            Self::Launcher | Self::Labyrinth3d => GameTitle::Labyrinth3d,
            Self::FlightSim => GameTitle::FlightSim,
        }
    }
}

/// Selectable 3D simulation titles hosted by `play-3d`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameTitle {
    /// First-person 2.5D/3D dungeon crawler (`game-labyrinth3d`).
    Labyrinth3d,
    /// 6-DOF terrain + cockpit HUD flight simulator (`game-flight-sim`).
    FlightSim,
}

impl GameTitle {
    /// Canonical lowercase CLI slug for this title.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Labyrinth3d => "labyrinth",
            Self::FlightSim => "flight",
        }
    }

    /// Human-readable title name for window titles and reports.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Labyrinth3d => "Labyrinth 3D",
            Self::FlightSim => "6-DOF Flight Simulator",
        }
    }
}

impl fmt::Display for GameTitle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// Software renderer backend for `game-labyrinth3d`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabyrinthRenderer {
    /// Classic 2.5D DDA column raycaster (`RenderMode::Raycast25D`).
    Raycast25d,
    /// Perspective 3D Z-buffered triangle rasterizer (`RenderMode::Software3D`).
    Soft3d,
}

impl LabyrinthRenderer {
    /// Canonical lowercase CLI slug for this renderer.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Raycast25d => "raycast",
            Self::Soft3d => "soft3d",
        }
    }

    /// Convert to `game_labyrinth3d::RenderMode`.
    pub const fn to_render_mode(self) -> RenderMode {
        match self {
            Self::Raycast25d => RenderMode::Raycast25D,
            Self::Soft3d => RenderMode::Software3D,
        }
    }
}

impl fmt::Display for LabyrinthRenderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// Initial flight scenario for `game-flight-sim`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlightScenario {
    /// Aircraft parked at departure threshold (`sim_init_on_runway`).
    Runway,
    /// Aircraft trimmed in steady airborne level flight (`sim_init_level_flight`).
    Level,
}

impl FlightScenario {
    /// Canonical lowercase CLI slug for this scenario.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Runway => "runway",
            Self::Level => "level",
        }
    }
}

impl fmt::Display for FlightScenario {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// Camera perspective for `game-flight-sim`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlightCamera {
    /// First-person cockpit forward view (`CameraMode::Cockpit`).
    Cockpit,
    /// Third-person trailing chase camera (`CameraMode::Chase`).
    Chase,
}

impl FlightCamera {
    /// Canonical lowercase CLI slug for this camera mode.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Cockpit => "cockpit",
            Self::Chase => "chase",
        }
    }

    /// Convert to `game_flight_sim::CameraMode`.
    pub const fn to_camera_mode(self) -> CameraMode {
        match self {
            Self::Cockpit => CameraMode::Cockpit,
            Self::Chase => CameraMode::Chase,
        }
    }
}

impl fmt::Display for FlightCamera {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// Output presentation mode for the 3D shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentationMode {
    /// Pure deterministic headless execution emitting a summary report.
    Headless,
    /// Terminal ASCII viewport (downsampled framebuffer + `paint-vm-ascii` HUD).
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
    ReplayStream,
    /// Deterministic black-box replay and bit-exact verification from a `GFDR` v1 file.
    ReplayFdr,
}

impl RunMode {
    /// Canonical lowercase CLI slug for this run mode.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Demo => "demo",
            Self::Scripted => "scripted",
            Self::Interactive => "interactive",
            Self::ReplayStream => "replay-stream",
            Self::ReplayFdr => "replay-fdr",
        }
    }
}

/// Validated runtime configuration produced by CLI parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellConfig {
    /// Selected 3D title (`Labyrinth3d` or `FlightSim`).
    pub title: GameTitle,
    /// Deterministic initial PRNG seed.
    pub seed: u64,
    /// Deterministic terrain heightfield seed (Flight Simulator).
    pub terrain_seed: u64,
    /// Display refresh cadence (`60`, `120`, or `240` Hz).
    pub refresh_rate: RefreshRate,
    /// Maximum frames to execute (`0..=MAX_DEMO_FRAMES`).
    pub frames: u32,
    /// Software framebuffer width in pixels (`1..=MAX_FRAME_WIDTH`).
    pub width: u32,
    /// Software framebuffer height in pixels (`1..=MAX_FRAME_HEIGHT`).
    pub height: u32,
    /// Labyrinth 3D renderer (`Raycast25d` or `Soft3d`).
    pub renderer: LabyrinthRenderer,
    /// Flight Simulator initial scenario (`Runway` or `Level`).
    pub scenario: FlightScenario,
    /// Flight Simulator camera viewpoint (`Cockpit` or `Chase`).
    pub camera: FlightCamera,
    /// Presentation output mode.
    pub mode: PresentationMode,
    /// Execution driver mode.
    pub run_mode: RunMode,
    /// Optional output path for `WCIS` v1 input stream recording.
    pub record_stream: Option<PathBuf>,
    /// Optional input path for `WCIS` v1 input stream replay.
    pub replay_stream: Option<PathBuf>,
    /// Optional output path for `GFDR` v1 black-box recording (Flight Simulator).
    pub record_fdr: Option<PathBuf>,
    /// Optional input path for `GFDR` v1 black-box replay (Flight Simulator).
    pub replay_fdr: Option<PathBuf>,
}

impl ShellConfig {
    /// Construct default configuration for a specific [`BinaryKind`].
    pub fn default_for(kind: BinaryKind) -> Self {
        Self {
            title: kind.default_title(),
            seed: DEFAULT_SEED,
            terrain_seed: DEFAULT_TERRAIN_SEED,
            refresh_rate: RefreshRate::Hz60,
            frames: DEFAULT_DEMO_FRAMES,
            width: DEFAULT_FRAME_WIDTH,
            height: DEFAULT_FRAME_HEIGHT,
            renderer: LabyrinthRenderer::Raycast25d,
            scenario: FlightScenario::Runway,
            camera: FlightCamera::Cockpit,
            mode: PresentationMode::Headless,
            run_mode: RunMode::Interactive,
            record_stream: None,
            replay_stream: None,
            record_fdr: None,
            replay_fdr: None,
        }
    }
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self::default_for(BinaryKind::Launcher)
    }
}

/// Top-level CLI dispatch action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    /// Print `--help` / `-h` usage text and exit `0`.
    Help(BinaryKind),
    /// Print `--version` / `-V` identifier and exit `0`.
    Version(BinaryKind),
    /// Execute the 3D shell with the validated configuration.
    Run(ShellConfig),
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
    /// `--game` value was not `labyrinth` or `flight`.
    InvalidGame(String),
    /// `--seed` value could not be parsed as `u64`.
    InvalidSeed(String),
    /// `--terrain-seed` value could not be parsed as `u64`.
    InvalidTerrainSeed(String),
    /// `--hz` value was not `60`, `120`, or `240`.
    InvalidHz(String),
    /// `--frames` value could not be parsed as `u32`.
    InvalidFrames(String),
    /// `--frames` exceeded `MAX_DEMO_FRAMES`.
    FramesOutOfRange(u32),
    /// `--width` or `--height` value could not be parsed as `u32`.
    InvalidDimension {
        /// Flag name (`--width` or `--height`).
        flag: &'static str,
        /// Unparsed argument value.
        value: String,
    },
    /// `--width` or `--height` was `0` or exceeded `MAX_FRAME_WIDTH`/`MAX_FRAME_HEIGHT`.
    DimensionsOutOfRange {
        /// Flag name (`--width` or `--height`).
        flag: &'static str,
        /// Out-of-bounds value.
        value: u32,
    },
    /// `--renderer` value was not `raycast` or `soft3d`.
    InvalidRenderer(String),
    /// `--scenario` value was not `runway` or `level`.
    InvalidScenario(String),
    /// `--camera` value was not `cockpit` or `chase`.
    InvalidCamera(String),
    /// `--mode` value was not `headless`, `ascii`, or `window`.
    InvalidMode(String),
    /// Mutually exclusive execution flags were combined.
    ConflictingModes(&'static str),
    /// Stream or FDR file path was empty, contained NUL, or was oversized.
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
                write!(f, "invalid --game '{val}' (expected: labyrinth, flight)")
            }
            Self::InvalidSeed(val) => write!(f, "invalid --seed '{val}' (expected u64)"),
            Self::InvalidTerrainSeed(val) => {
                write!(f, "invalid --terrain-seed '{val}' (expected u64)")
            }
            Self::InvalidHz(val) => write!(f, "invalid --hz '{val}' (expected 60, 120, or 240)"),
            Self::InvalidFrames(val) => write!(f, "invalid --frames '{val}' (expected u32)"),
            Self::FramesOutOfRange(n) => {
                write!(
                    f,
                    "--frames {n} exceeds MAX_DEMO_FRAMES ({MAX_DEMO_FRAMES})"
                )
            }
            Self::InvalidDimension { flag, value } => {
                write!(f, "invalid {flag} '{value}' (expected u32)")
            }
            Self::DimensionsOutOfRange { flag, value } => {
                write!(
                    f,
                    "{flag} {value} out of range (expected 1..={MAX_FRAME_WIDTH})"
                )
            }
            Self::InvalidRenderer(val) => {
                write!(f, "invalid --renderer '{val}' (expected: raycast, soft3d)")
            }
            Self::InvalidScenario(val) => {
                write!(f, "invalid --scenario '{val}' (expected: runway, level)")
            }
            Self::InvalidCamera(val) => {
                write!(f, "invalid --camera '{val}' (expected: cockpit, chase)")
            }
            Self::InvalidMode(val) => {
                write!(
                    f,
                    "invalid --mode '{val}' (expected: headless, ascii, window)"
                )
            }
            Self::ConflictingModes(msg) => write!(f, "conflicting options: {msg}"),
            Self::InvalidPath(msg) => write!(f, "invalid file path: {msg}"),
        }
    }
}

impl std::error::Error for CliError {}

/// Returns the static `--help` usage banner for `kind`.
pub const fn help_text_for(kind: BinaryKind) -> &'static str {
    match kind {
        BinaryKind::Launcher => {
            "play-3d 0.1.0 - Unified Deterministic 3D Shell (Labyrinth 3D & 6-DOF Flight Simulator)\n\
\n\
USAGE:\n\
  play-3d [OPTIONS]\n\
\n\
OPTIONS:\n\
  --game <labyrinth|flight>        Select 3D simulation title (default: labyrinth)\n\
  --seed <N>                       Deterministic u64 seed (default: 1992)\n\
  --terrain-seed <N>               Terrain synthesis seed for flight (default: 42)\n\
  --hz <60|120|240>                Display cadence in Hz (default: 60)\n\
  --frames <N>                     Max frames to execute, 0..=60000 (default: 180)\n\
  --width <N>                      Framebuffer width, 1..=1024 (default: 320)\n\
  --height <N>                     Framebuffer height, 1..=1024 (default: 200)\n\
  --renderer <raycast|soft3d>      Labyrinth 3D renderer (default: raycast)\n\
  --scenario <runway|level>        Flight Simulator initial scenario (default: runway)\n\
  --camera <cockpit|chase>         Flight Simulator camera mode (default: cockpit)\n\
  --mode <headless|ascii|window>   Presentation mode (default: headless)\n\
  --demo                           Run autonomous deterministic demo\n\
  --scripted                       Read bounded command lines from stdin\n\
  --record-stream <PATH>           Write WCIS v1 input stream to PATH\n\
  --replay-stream <PATH>           Replay and verify WCIS v1 input stream from PATH\n\
  --record-fdr <PATH>              Write GFDR v1 black-box flight recording to PATH\n\
  --replay-fdr <PATH>              Replay and verify GFDR v1 black-box flight file\n\
  -h, --help                       Show this help message\n\
  -V, --version                    Show version string\n"
        }
        BinaryKind::Labyrinth3d => {
            "play-labyrinth3d 0.1.0 - Deterministic 2.5D/3D Labyrinth Shell\n\
\n\
USAGE:\n\
  play-labyrinth3d [OPTIONS]\n\
\n\
OPTIONS:\n\
  --seed <N>                       Deterministic u64 seed (default: 1992)\n\
  --hz <60|120|240>                Display cadence in Hz (default: 60)\n\
  --frames <N>                     Max frames to execute, 0..=60000 (default: 180)\n\
  --width <N>                      Framebuffer width, 1..=1024 (default: 320)\n\
  --height <N>                     Framebuffer height, 1..=1024 (default: 200)\n\
  --renderer <raycast|soft3d>      Labyrinth 3D renderer (default: raycast)\n\
  --mode <headless|ascii|window>   Presentation mode (default: headless)\n\
  --demo                           Run autonomous deterministic demo\n\
  --scripted                       Read bounded command lines from stdin\n\
  --record-stream <PATH>           Write WCIS v1 input stream to PATH\n\
  --replay-stream <PATH>           Replay and verify WCIS v1 input stream from PATH\n\
  -h, --help                       Show this help message\n\
  -V, --version                    Show version string\n"
        }
        BinaryKind::FlightSim => {
            "play-flight-sim 0.1.0 - Deterministic 6-DOF Flight Simulator Shell\n\
\n\
USAGE:\n\
  play-flight-sim [OPTIONS]\n\
\n\
OPTIONS:\n\
  --seed <N>                       Deterministic u64 seed (default: 1992)\n\
  --terrain-seed <N>               Terrain synthesis seed (default: 42)\n\
  --hz <60|120|240>                Display cadence in Hz (default: 60)\n\
  --frames <N>                     Max frames to execute, 0..=60000 (default: 180)\n\
  --width <N>                      Framebuffer width, 1..=1024 (default: 320)\n\
  --height <N>                     Framebuffer height, 1..=1024 (default: 200)\n\
  --scenario <runway|level>        Flight Simulator initial scenario (default: runway)\n\
  --camera <cockpit|chase>         Flight Simulator camera mode (default: cockpit)\n\
  --mode <headless|ascii|window>   Presentation mode (default: headless)\n\
  --demo                           Run autonomous deterministic demo\n\
  --scripted                       Read bounded command lines from stdin\n\
  --record-stream <PATH>           Write WCIS v1 input stream to PATH\n\
  --replay-stream <PATH>           Replay and verify WCIS v1 input stream from PATH\n\
  --record-fdr <PATH>              Write GFDR v1 black-box flight recording to PATH\n\
  --replay-fdr <PATH>              Replay and verify GFDR v1 black-box flight file\n\
  -h, --help                       Show this help message\n\
  -V, --version                    Show version string\n"
        }
    }
}

/// Returns the static `--help` usage banner for the unified `play-3d` launcher.
pub const fn help_text() -> &'static str {
    help_text_for(BinaryKind::Launcher)
}

/// Returns the static `--version` string for `kind`.
pub const fn version_text_for(kind: BinaryKind) -> &'static str {
    match kind {
        BinaryKind::Launcher => "play-3d 0.1.0\n",
        BinaryKind::Labyrinth3d => "play-labyrinth3d 0.1.0\n",
        BinaryKind::FlightSim => "play-flight-sim 0.1.0\n",
    }
}

/// Returns the static `--version` string for the unified `play-3d` launcher.
pub const fn version_text() -> &'static str {
    version_text_for(BinaryKind::Launcher)
}

/// Parse OS arguments safely for the unified `play-3d` launcher.
///
/// Callers should pass `std::env::args_os().skip(1)` so `argv[0]` is excluded.
pub fn parse_cli_args_os<I>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = OsString>,
{
    parse_cli_args_os_for(args, BinaryKind::Launcher)
}

/// Parse OS arguments safely for a specific [`BinaryKind`] without panicking on non-Unicode entries.
///
/// Callers should pass `std::env::args_os().skip(1)` so `argv[0]` is excluded.
pub fn parse_cli_args_os_for<I>(args: I, kind: BinaryKind) -> Result<CliAction, CliError>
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

    let mut cfg = ShellConfig::default_for(kind);
    let mut demo_flag = false;
    let mut scripted_flag = false;
    let mut idx = 0;

    while idx < raw_strings.len() {
        let token = raw_strings[idx].as_str();
        if token == "-h" || token == "--help" {
            return Ok(CliAction::Help(kind));
        }
        if token == "-V" || token == "--version" {
            return Ok(CliAction::Version(kind));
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
                let parsed = parse_title(val)?;
                match kind {
                    BinaryKind::Launcher => cfg.title = parsed,
                    BinaryKind::Labyrinth3d if parsed == GameTitle::Labyrinth3d => {
                        cfg.title = parsed;
                    }
                    BinaryKind::FlightSim if parsed == GameTitle::FlightSim => {
                        cfg.title = parsed;
                    }
                    _ => {
                        return Err(CliError::ConflictingModes(
                            "--game does not match dedicated binary title",
                        ));
                    }
                }
            }
            "--seed" => {
                let val = take_value("--seed", inline_val, &raw_strings, &mut idx)?;
                cfg.seed = val
                    .parse::<u64>()
                    .map_err(|_| CliError::InvalidSeed(val.to_string()))?;
            }
            "--terrain-seed" => {
                let val = take_value("--terrain-seed", inline_val, &raw_strings, &mut idx)?;
                cfg.terrain_seed = val
                    .parse::<u64>()
                    .map_err(|_| CliError::InvalidTerrainSeed(val.to_string()))?;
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
            "--width" => {
                let val = take_value("--width", inline_val, &raw_strings, &mut idx)?;
                cfg.width = parse_dim("--width", val, MAX_FRAME_WIDTH)?;
            }
            "--height" => {
                let val = take_value("--height", inline_val, &raw_strings, &mut idx)?;
                cfg.height = parse_dim("--height", val, MAX_FRAME_HEIGHT)?;
            }
            "--renderer" => {
                let val = take_value("--renderer", inline_val, &raw_strings, &mut idx)?;
                cfg.renderer = parse_renderer(val)?;
            }
            "--scenario" => {
                let val = take_value("--scenario", inline_val, &raw_strings, &mut idx)?;
                cfg.scenario = parse_scenario(val)?;
            }
            "--camera" => {
                let val = take_value("--camera", inline_val, &raw_strings, &mut idx)?;
                cfg.camera = parse_camera(val)?;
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
            "--record-fdr" => {
                let val = take_value("--record-fdr", inline_val, &raw_strings, &mut idx)?;
                cfg.record_fdr = Some(validate_stream_path(val)?);
            }
            "--replay-fdr" => {
                let val = take_value("--replay-fdr", inline_val, &raw_strings, &mut idx)?;
                cfg.replay_fdr = Some(validate_stream_path(val)?);
            }
            _ if token.starts_with('-') => {
                return Err(CliError::UnknownFlag(token.to_string()));
            }
            _ => {
                return Err(CliError::UnexpectedPositional(token.to_string()));
            }
        }
    }

    validate_config_conflicts(&cfg, demo_flag, scripted_flag)?;

    cfg.run_mode = if cfg.replay_fdr.is_some() {
        RunMode::ReplayFdr
    } else if cfg.replay_stream.is_some() {
        RunMode::ReplayStream
    } else if demo_flag {
        RunMode::Demo
    } else if scripted_flag {
        RunMode::Scripted
    } else {
        RunMode::Interactive
    };

    Ok(CliAction::Run(cfg))
}

fn validate_config_conflicts(
    cfg: &ShellConfig,
    demo_flag: bool,
    scripted_flag: bool,
) -> Result<(), CliError> {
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
    if cfg.replay_fdr.is_some() && (demo_flag || scripted_flag) {
        return Err(CliError::ConflictingModes(
            "--replay-fdr cannot be combined with --demo or --scripted",
        ));
    }
    if cfg.replay_stream.is_some() && cfg.record_stream.is_some() {
        return Err(CliError::ConflictingModes(
            "--replay-stream and --record-stream cannot be used together",
        ));
    }
    if cfg.replay_fdr.is_some() && cfg.record_fdr.is_some() {
        return Err(CliError::ConflictingModes(
            "--replay-fdr and --record-fdr cannot be used together",
        ));
    }
    if cfg.replay_stream.is_some() && cfg.replay_fdr.is_some() {
        return Err(CliError::ConflictingModes(
            "--replay-stream and --replay-fdr cannot be used together",
        ));
    }
    if cfg.replay_stream.is_some() && cfg.record_fdr.is_some() {
        return Err(CliError::ConflictingModes(
            "--replay-stream and --record-fdr cannot be used together",
        ));
    }
    if cfg.replay_fdr.is_some() && cfg.record_stream.is_some() {
        return Err(CliError::ConflictingModes(
            "--replay-fdr and --record-stream cannot be used together",
        ));
    }
    if cfg.title == GameTitle::Labyrinth3d && (cfg.record_fdr.is_some() || cfg.replay_fdr.is_some())
    {
        return Err(CliError::ConflictingModes(
            "--record-fdr and --replay-fdr are only valid for Flight Simulator",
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
    if cfg.mode == PresentationMode::Window && cfg.replay_fdr.is_some() {
        return Err(CliError::ConflictingModes(
            "--mode window cannot be combined with --replay-fdr",
        ));
    }
    Ok(())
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
    inline: Option<&'a str>,
    raw: &'a [String],
    idx: &mut usize,
) -> Result<&'a str, CliError> {
    if let Some(v) = inline {
        *idx += 1;
        return Ok(v);
    }
    let next = *idx + 1;
    if next >= raw.len() {
        return Err(CliError::MissingValue(flag));
    }
    *idx += 2;
    Ok(raw[next].as_str())
}

fn parse_title(val: &str) -> Result<GameTitle, CliError> {
    match val.to_ascii_lowercase().as_str() {
        "labyrinth" | "labyrinth3d" | "labyrinth-3d" => Ok(GameTitle::Labyrinth3d),
        "flight" | "flight-sim" | "flightsim" => Ok(GameTitle::FlightSim),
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

fn parse_dim(flag: &'static str, val: &str, max_dim: u32) -> Result<u32, CliError> {
    let parsed = val.parse::<u32>().map_err(|_| CliError::InvalidDimension {
        flag,
        value: val.to_string(),
    })?;
    if parsed == 0 || parsed > max_dim {
        return Err(CliError::DimensionsOutOfRange {
            flag,
            value: parsed,
        });
    }
    Ok(parsed)
}

fn parse_renderer(val: &str) -> Result<LabyrinthRenderer, CliError> {
    match val.to_ascii_lowercase().as_str() {
        "raycast" | "raycast25d" | "2.5d" => Ok(LabyrinthRenderer::Raycast25d),
        "soft3d" | "software3d" | "3d" => Ok(LabyrinthRenderer::Soft3d),
        _ => Err(CliError::InvalidRenderer(val.to_string())),
    }
}

fn parse_scenario(val: &str) -> Result<FlightScenario, CliError> {
    match val.to_ascii_lowercase().as_str() {
        "runway" => Ok(FlightScenario::Runway),
        "level" | "airborne" => Ok(FlightScenario::Level),
        _ => Err(CliError::InvalidScenario(val.to_string())),
    }
}

fn parse_camera(val: &str) -> Result<FlightCamera, CliError> {
    match val.to_ascii_lowercase().as_str() {
        "cockpit" => Ok(FlightCamera::Cockpit),
        "chase" => Ok(FlightCamera::Chase),
        _ => Err(CliError::InvalidCamera(val.to_string())),
    }
}

fn parse_mode(val: &str) -> Result<PresentationMode, CliError> {
    match val.to_ascii_lowercase().as_str() {
        "headless" => Ok(PresentationMode::Headless),
        "ascii" => Ok(PresentationMode::Ascii),
        "window" => Ok(PresentationMode::Window),
        _ => Err(CliError::InvalidMode(val.to_string())),
    }
}

fn validate_stream_path(val: &str) -> Result<PathBuf, CliError> {
    if val.is_empty() {
        return Err(CliError::InvalidPath("path cannot be empty"));
    }
    if val.contains('\0') {
        return Err(CliError::InvalidPath("path cannot contain NUL bytes"));
    }
    if val.len() > MAX_PATH_BYTES {
        return Err(CliError::InvalidPath("path exceeds MAX_PATH_BYTES"));
    }
    Ok(PathBuf::from(val))
}

/// Write `text` to `writer`, treating [`ErrorKind::BrokenPipe`] as clean completion (`Ok(())`).
pub fn write_locked_safe<W: Write>(writer: &mut W, text: &str) -> io::Result<()> {
    match writer.write_all(text.as_bytes()) {
        Ok(()) => match writer.flush() {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::BrokenPipe => Ok(()),
            Err(e) => Err(e),
        },
        Err(e) if e.kind() == ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(e),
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
