//! # play-lunar-lander
//!
//! Hardened interactive CLI and live `5x76` ASCII telemetry HUD driving
//! `lunar-lander` (`GAME02`) and `paint-vm-ascii` (`P2D02`).
//!
//! ## Architecture
//!
//! ```text
//!   CLI args ──▶ parse_cli_args() ──▶ CliConfig { seed, mode }
//!                                         │
//!   stdin    ──▶ read_line_bounded()      ▼
//!            ──▶ parse_burn_line() ─▶ run_session() ──▶ lunar_lander::step_burn()
//!                                         │
//!                                         ▼
//!                     lunar_lander::to_paint_scene() ──▶ paint_vm_ascii::render()
//!                                         │
//!                                         ▼
//!                                 stdout (5x76 ASCII HUD)
//! ```
//!
//! All CLI flag parsing, bounded input handling, fixed-point autopilot
//! guidance, and ASCII HUD rendering helpers live in this library crate so
//! integration tests and hostile-input suites can drive them deterministically.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::ffi::OsString;
use std::fmt;
use std::io::{BufRead, Write};

use lunar_lander::{
    isqrt_u128, new_flight, step_burn, to_paint_scene, validate_burn, BurnCommand, FlightStatus,
    LanderError, LanderState, LandingOutcome, MAX_BURN_RATE_LBS_S, MAX_DURATION_S, MIN_DURATION_S,
};
use paint_vm_ascii::{render, AsciiOptions, PaintVmAsciiError};

/// Default mission seed honoring the 1969 Apollo 11 lunar landing.
pub const DEFAULT_SEED: u64 = 1969;

/// Maximum bytes accepted on any single line from `stdin` (4 KiB).
pub const MAX_INPUT_LINE_BYTES: usize = 4096;

/// Maximum bytes drained past [`MAX_INPUT_LINE_BYTES`] while searching for `\n` (1 MiB).
pub const MAX_LINE_DRAIN_BYTES: usize = 1_048_576;

/// Maximum consecutive invalid attempts allowed per interactive prompt.
pub const MAX_INVALID_ATTEMPTS: usize = 1_024;

/// Execution mode selected via CLI flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    /// Interactive turn-by-turn burn prompts with live `5x76` ASCII HUD.
    Interactive,
    /// Scripted autopilot demonstration (`--demo` or `--auto-land`).
    Demo,
    /// Non-interactive scripted mode reading commands from `stdin` (fail-fast).
    Scripted,
    /// Print command-line usage information and exit cleanly.
    Help,
}

/// Parsed command-line configuration for `play-lunar-lander`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliConfig {
    /// Mission seed identifier displayed in the telemetry header.
    pub seed: u64,
    /// Selected execution mode.
    pub mode: RunMode,
}

impl Default for CliConfig {
    fn default() -> Self {
        Self {
            seed: DEFAULT_SEED,
            mode: RunMode::Interactive,
        }
    }
}

/// Errors produced when parsing CLI arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// Received an unrecognized flag.
    UnknownFlag(String),
    /// Received an unexpected positional argument.
    UnexpectedArgument(String),
    /// `--seed` was passed without a following value.
    MissingSeedValue,
    /// `--seed` value could not be parsed as an unsigned 64-bit integer.
    InvalidSeed(String),
    /// Conflicting run modes (e.g. `--demo` and `--scripted`) were combined.
    ConflictingModes,
    /// An OS command-line argument was not valid UTF-8.
    InvalidUtf8Argument,
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFlag(flag) => write!(f, "unknown flag: {flag}"),
            Self::UnexpectedArgument(arg) => write!(f, "unexpected argument: {arg}"),
            Self::MissingSeedValue => write!(f, "--seed requires an unsigned integer value"),
            Self::InvalidSeed(val) => {
                write!(
                    f,
                    "invalid --seed value '{val}' (expected 0..={})",
                    u64::MAX
                )
            }
            Self::ConflictingModes => {
                write!(
                    f,
                    "--demo/--auto-land and --scripted cannot be used together"
                )
            }
            Self::InvalidUtf8Argument => {
                write!(f, "command-line argument contains invalid UTF-8")
            }
        }
    }
}

impl std::error::Error for CliError {}

/// Returns the CLI usage help string.
#[must_use]
pub fn help_text() -> &'static str {
    "play-lunar-lander - Interactive Apollo LM descent with 5x76 ASCII HUD (GAME02)\n\
     \n\
     USAGE:\n\
       play-lunar-lander [OPTIONS]\n\
     \n\
     OPTIONS:\n\
       --seed <N>     Set mission seed identifier (u64, default: 1969)\n\
       --demo         Run scripted autopilot landing demonstration\n\
       --auto-land    Alias for --demo (closed-loop fixed-point autopilot)\n\
       --scripted     Read non-interactive burn commands from stdin (fail-fast)\n\
       -h, --help     Show this help message and exit\n\
     \n\
     CONTROLS:\n\
       Each turn, enter:\n\
         <burn_rate> <duration>   Burn rate 0..=200 lb/s for 1..=10 seconds\n\
         <burn_rate>              Burn rate 0..=200 lb/s (prompts for duration)\n\
         quit / q / exit          Abort mission and exit cleanly\n"
}

/// Parses OS command-line arguments (excluding `argv[0]`) without panicking on
/// non-Unicode argument strings.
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

/// Parses command-line arguments (excluding `argv[0]`) into a [`CliConfig`].
pub fn parse_cli_args<I, S>(args: I) -> Result<CliConfig, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut seed = DEFAULT_SEED;
    let mut mode: Option<RunMode> = None;
    let mut help_requested = false;
    let mut iter = args.into_iter();

    while let Some(raw) = iter.next() {
        let arg = raw.as_ref();
        match arg {
            "-h" | "--help" => {
                help_requested = true;
            }
            "--demo" | "--auto-land" => {
                if mode == Some(RunMode::Scripted) {
                    return Err(CliError::ConflictingModes);
                }
                mode = Some(RunMode::Demo);
            }
            "--scripted" => {
                if mode == Some(RunMode::Demo) {
                    return Err(CliError::ConflictingModes);
                }
                mode = Some(RunMode::Scripted);
            }
            "--seed" => {
                let next_val = iter.next().ok_or(CliError::MissingSeedValue)?;
                seed = parse_seed_str(next_val.as_ref())?;
            }
            _ => {
                if let Some(val) = arg.strip_prefix("--seed=") {
                    seed = parse_seed_str(val)?;
                } else if arg.starts_with('-') {
                    return Err(CliError::UnknownFlag(arg.to_string()));
                } else {
                    return Err(CliError::UnexpectedArgument(arg.to_string()));
                }
            }
        }
    }

    let resolved_mode = if help_requested {
        RunMode::Help
    } else if let Some(explicit_mode) = mode {
        explicit_mode
    } else {
        RunMode::Interactive
    };

    Ok(CliConfig {
        seed,
        mode: resolved_mode,
    })
}

fn parse_seed_str(raw: &str) -> Result<u64, CliError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('+') || trimmed.starts_with('-') {
        return Err(CliError::InvalidSeed(raw.to_string()));
    }
    trimmed
        .parse::<u64>()
        .map_err(|_| CliError::InvalidSeed(raw.to_string()))
}

/// Errors produced while reading or parsing pilot input lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputError {
    /// Underlying `BufRead` failed with an I/O error.
    IoReadFailed,
    /// Input line exceeded [`MAX_INPUT_LINE_BYTES`].
    LineTooLong,
    /// Input exceeded [`MAX_LINE_DRAIN_BYTES`] without a newline terminator.
    StreamFlood,
    /// Input bytes were not valid UTF-8.
    InvalidUtf8,
    /// Input line was empty or whitespace-only.
    EmptyInput,
    /// Expected a non-negative integer, but received a negative sign.
    NegativeValue,
    /// Input could not be parsed as a base-10 integer.
    InvalidInteger,
    /// Parsed integer exceeded `u32` bounds (for example `i64::MAX`).
    OutOfRange,
    /// Received an unexpected number of whitespace-separated tokens on one line.
    InvalidTokenCount,
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IoReadFailed => write!(f, "failed reading from stdin"),
            Self::LineTooLong => write!(
                f,
                "input line exceeds maximum allowed length of {MAX_INPUT_LINE_BYTES} bytes"
            ),
            Self::StreamFlood => write!(
                f,
                "input stream exceeded {MAX_LINE_DRAIN_BYTES} bytes without a newline"
            ),
            Self::InvalidUtf8 => write!(f, "input line contains invalid UTF-8"),
            Self::EmptyInput => {
                write!(f, "please enter a burn rate (0..=200) or 'quit' to abort")
            }
            Self::NegativeValue => write!(f, "value cannot be negative"),
            Self::InvalidInteger => write!(f, "expected a whole non-negative integer"),
            Self::OutOfRange => write!(f, "integer is outside the supported u32 range"),
            Self::InvalidTokenCount => {
                write!(f, "expected '<burn_rate>' or '<burn_rate> <duration>'")
            }
        }
    }
}

impl std::error::Error for InputError {}

/// Parsed result of a single unsigned input token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PilotInput<T> {
    /// Numeric value entered by the pilot.
    Value(T),
    /// Pilot requested to quit (`q`, `quit`, or `exit`).
    Quit,
}

/// Parsed first-prompt command: burn rate only, full burn command, or quit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BurnPromptCommand {
    /// Only `burn_rate_lbs_s` was supplied; prompt for `duration_seconds`.
    BurnRateOnly(u32),
    /// Both `burn_rate_lbs_s` and `duration_seconds` were supplied on one line.
    FullCommand(BurnCommand),
    /// Pilot asked to quit.
    Quit,
}

/// Reads a single `\n`-terminated line up to `max_bytes` without unbounded allocation.
///
/// Returns `Ok(None)` when at EOF with zero bytes read. If a line exceeds
/// `max_bytes`, up to [`MAX_LINE_DRAIN_BYTES`] bytes are drained searching for `\n`
/// before returning `Err(InputError::LineTooLong)`; continuous non-newline floods
/// past [`MAX_LINE_DRAIN_BYTES`] abort immediately with `Err(InputError::StreamFlood)`.
pub fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<Option<String>, InputError> {
    let mut bytes = Vec::new();
    let mut too_long = false;
    let mut saw_any = false;
    let mut total_seen: usize = 0;

    loop {
        let chunk = reader.fill_buf().map_err(|_| InputError::IoReadFailed)?;
        if chunk.is_empty() {
            break;
        }
        saw_any = true;

        if let Some(nl_pos) = chunk.iter().position(|&b| b == b'\n') {
            let slice = &chunk[..nl_pos];
            if !too_long {
                if bytes.len().saturating_add(slice.len()) > max_bytes {
                    too_long = true;
                } else {
                    bytes.extend_from_slice(slice);
                }
            }
            reader.consume(nl_pos + 1);
            break;
        }

        let len = chunk.len();
        total_seen = total_seen.saturating_add(len);
        if !too_long {
            if bytes.len().saturating_add(len) > max_bytes {
                too_long = true;
            } else {
                bytes.extend_from_slice(chunk);
            }
        }
        reader.consume(len);
        if too_long && total_seen > MAX_LINE_DRAIN_BYTES {
            return Err(InputError::StreamFlood);
        }
    }

    if !saw_any {
        return Ok(None);
    }
    if too_long {
        return Err(InputError::LineTooLong);
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| InputError::InvalidUtf8)
}

fn is_quit_keyword(token: &str) -> bool {
    token.eq_ignore_ascii_case("q")
        || token.eq_ignore_ascii_case("quit")
        || token.eq_ignore_ascii_case("exit")
}

/// Parses an unsigned `u32` token (or quit command), rejecting negatives and `> u32::MAX`.
pub fn parse_unsigned_u32_token(token: &str) -> Result<PilotInput<u32>, InputError> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(InputError::EmptyInput);
    }
    if is_quit_keyword(trimmed) {
        return Ok(PilotInput::Quit);
    }
    if let Some(rest) = trimmed.strip_prefix('-') {
        if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
            return Err(InputError::NegativeValue);
        }
        return Err(InputError::InvalidInteger);
    }

    let digits = trimmed.strip_prefix('+').unwrap_or(trimmed);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(InputError::InvalidInteger);
    }
    digits
        .parse::<u32>()
        .map(PilotInput::Value)
        .map_err(|_| InputError::OutOfRange)
}

/// Parses a first-prompt burn line (`quit`, `<burn_rate>`, or `<burn_rate> <duration>`).
pub fn parse_burn_prompt_line(line: &str) -> Result<BurnPromptCommand, InputError> {
    let tokens: Vec<&str> = line.split_ascii_whitespace().collect();
    match tokens.as_slice() {
        [] => Err(InputError::EmptyInput),
        [single] => match parse_unsigned_u32_token(single)? {
            PilotInput::Quit => Ok(BurnPromptCommand::Quit),
            PilotInput::Value(rate) => Ok(BurnPromptCommand::BurnRateOnly(rate)),
        },
        [rate_tok, dur_tok] => {
            let burn_rate_lbs_s = match parse_unsigned_u32_token(rate_tok)? {
                PilotInput::Quit => return Ok(BurnPromptCommand::Quit),
                PilotInput::Value(v) => v,
            };
            let duration_seconds = match parse_unsigned_u32_token(dur_tok)? {
                PilotInput::Quit => return Ok(BurnPromptCommand::Quit),
                PilotInput::Value(v) => v,
            };
            Ok(BurnPromptCommand::FullCommand(BurnCommand {
                burn_rate_lbs_s,
                duration_seconds,
            }))
        }
        _ => Err(InputError::InvalidTokenCount),
    }
}

/// Errors produced during rendering or game session execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayLanderError {
    /// Input parsing or bounded read failure (in `--scripted` mode).
    Input(InputError),
    /// Physics command rejected by `lunar_lander`.
    Simulation(LanderError),
    /// Rendering the `5x76` HUD via `paint-vm-ascii` failed.
    Render(String),
    /// `stdin` reached EOF mid-turn in `--scripted` mode.
    UnexpectedEofMidTurn {
        /// Mission elapsed time when EOF occurred.
        time_seconds: u32,
    },
    /// Exceeded [`MAX_INVALID_ATTEMPTS`] consecutive invalid inputs at a prompt.
    TooManyInvalidAttempts {
        /// Maximum consecutive invalid inputs permitted.
        limit: usize,
    },
    /// Downstream `stdout` pipe was closed (`ErrorKind::BrokenPipe`).
    BrokenPipe,
    /// Writing to `stdout` failed.
    IoWriteFailed,
}

impl fmt::Display for PlayLanderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(err) => write!(f, "{err}"),
            Self::Simulation(err) => write!(f, "{err}"),
            Self::Render(msg) => write!(f, "HUD render failed: {msg}"),
            Self::UnexpectedEofMidTurn { time_seconds } => {
                write!(f, "unexpected end of input mid-turn at T+{time_seconds}s")
            }
            Self::TooManyInvalidAttempts { limit } => {
                write!(f, "too many consecutive invalid inputs (limit: {limit})")
            }
            Self::BrokenPipe => write!(f, "output pipe closed"),
            Self::IoWriteFailed => write!(f, "failed writing to output stream"),
        }
    }
}

impl std::error::Error for PlayLanderError {}

impl From<PaintVmAsciiError> for PlayLanderError {
    fn from(err: PaintVmAsciiError) -> Self {
        Self::Render(format!("{err:?}"))
    }
}

/// Outcome of a completed `play-lunar-lander` session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionOutcome {
    /// Craft reached the lunar surface (`FlightStatus::Landed`).
    Landed(LanderState),
    /// Pilot explicitly typed `quit`/`q`/`exit`.
    Quit(LanderState),
    /// Input stream reached EOF at a clean turn boundary (or interactively mid-turn).
    Eof(LanderState),
}

/// Renders the live `5x76` ASCII telemetry HUD for `state` via `lunar-lander`
/// and `paint-vm-ascii`.
pub fn render_hud(
    state: &LanderState,
    last_burn_rate_lbs_s: u32,
) -> Result<String, PlayLanderError> {
    let scene = to_paint_scene(state, last_burn_rate_lbs_s);
    render(
        &scene,
        AsciiOptions {
            scale_x: 1,
            scale_y: 1,
        },
    )
    .map_err(PlayLanderError::from)
}

/// Formats a human-readable landing debrief message.
#[must_use]
pub fn format_landing_summary(state: &LanderState) -> String {
    let impact_fps = state.impact_velocity_mft_s.unwrap_or(state.velocity_mft_s) / 1_000;
    match state.status {
        FlightStatus::InFlight => "MISSION STILL IN FLIGHT".to_string(),
        FlightStatus::Landed(outcome) => {
            let verdict = match outcome {
                LandingOutcome::Perfect => "PERFECT LANDING! The Eagle has landed safely.",
                LandingOutcome::Hard => "HARD LANDING! Landing gear stressed, crew unharmed.",
                LandingOutcome::Crash => "CRASH LANDING! Craft damaged, crew survived.",
                LandingOutcome::Fatal => "FATAL IMPACT! Lunar Module destroyed on contact.",
                LandingOutcome::Crater => "CRATER IMPACT! You blasted a new crater on the Moon.",
            };
            format!(
                "{verdict}\nTouchdown T+{}s | Impact velocity: {} ft/s | Fuel remaining: {} lbs\n",
                state.time_seconds, impact_fps, state.fuel_lbs
            )
        }
    }
}

/// Computes the target downward velocity in millifeet/s for altitude `alt_mft`.
///
/// Uses a conservative fixed-point braking envelope (`a_ref = 30 ft/s^2`,
/// floor `-2.5 ft/s`) so the closed-loop autopilot reaches the surface gently.
fn target_velocity_mft_s(alt_mft: i64) -> i64 {
    if alt_mft <= 0 {
        return -2_500;
    }
    let alt_u = alt_mft as u128;
    // v^2 = 2 * a_ref * h with a_ref = 30_000 mft/s^2
    let v_mag = isqrt_u128(60_000_u128.saturating_mul(alt_u)) as i64;
    let clamped = v_mag.max(2_500);
    -clamped
}

/// Closed-loop deterministic fixed-point autopilot command selector.
///
/// Evaluates candidate commands directly through `lunar_lander::step_burn` to
/// select either an immediate `LandingOutcome::Perfect` touchdown or the
/// trajectory step that best tracks the safe braking curve.
#[must_use]
pub fn auto_land_command(state: &LanderState) -> BurnCommand {
    // Near the surface, check if any single burn achieves LandingOutcome::Perfect.
    if state.altitude_mft <= 500_000 {
        let mut best_perfect: Option<(u32, u64, BurnCommand)> = None;
        for dt in MIN_DURATION_S..=MAX_DURATION_S {
            for rate in 0..=MAX_BURN_RATE_LBS_S {
                let cmd = BurnCommand {
                    burn_rate_lbs_s: rate,
                    duration_seconds: dt,
                };
                if let Ok(next) = step_burn(state, &cmd) {
                    if next.status == FlightStatus::Landed(LandingOutcome::Perfect) {
                        let speed = next.velocity_mft_s.unsigned_abs();
                        let fuel_used = u32::MAX - next.fuel_lbs;
                        let better = match best_perfect {
                            None => true,
                            Some((best_fuel_used, best_speed, _)) => {
                                (fuel_used, speed) < (best_fuel_used, best_speed)
                            }
                        };
                        if better {
                            best_perfect = Some((fuel_used, speed, cmd));
                        }
                    }
                }
            }
        }
        if let Some((_, _, cmd)) = best_perfect {
            return cmd;
        }
    }

    let dt = if state.altitude_mft > 15_000_000 {
        10
    } else if state.altitude_mft > 2_000_000 {
        5
    } else if state.altitude_mft > 250_000 {
        2
    } else {
        1
    };

    let mut best_inflight: Option<(u64, BurnCommand)> = None;
    let mut best_touchdown: Option<(u64, BurnCommand)> = None;

    for rate in 0..=MAX_BURN_RATE_LBS_S {
        let cmd = BurnCommand {
            burn_rate_lbs_s: rate,
            duration_seconds: dt,
        };
        if let Ok(next) = step_burn(state, &cmd) {
            match next.status {
                FlightStatus::InFlight => {
                    let target = target_velocity_mft_s(next.altitude_mft);
                    let err = next.velocity_mft_s.abs_diff(target);
                    let better = match best_inflight {
                        None => true,
                        Some((best_err, _)) => err < best_err,
                    };
                    if better {
                        best_inflight = Some((err, cmd));
                    }
                }
                FlightStatus::Landed(_) => {
                    let speed = next.velocity_mft_s.unsigned_abs();
                    let better = match best_touchdown {
                        None => true,
                        Some((best_speed, _)) => speed < best_speed,
                    };
                    if better {
                        best_touchdown = Some((speed, cmd));
                    }
                }
            }
        }
    }

    if let Some((_, cmd)) = best_inflight {
        return cmd;
    }
    if let Some((_, cmd)) = best_touchdown {
        return cmd;
    }

    BurnCommand {
        burn_rate_lbs_s: 0,
        duration_seconds: MIN_DURATION_S,
    }
}

fn write_flushed<W: Write>(writer: &mut W, text: &str) -> Result<(), PlayLanderError> {
    let map_write_err = |err: std::io::Error| {
        if err.kind() == std::io::ErrorKind::BrokenPipe {
            PlayLanderError::BrokenPipe
        } else {
            PlayLanderError::IoWriteFailed
        }
    };
    writer.write_all(text.as_bytes()).map_err(map_write_err)?;
    writer.flush().map_err(map_write_err)
}

fn record_invalid_attempt(attempts: &mut usize) -> Result<(), PlayLanderError> {
    *attempts = attempts.saturating_add(1);
    if *attempts >= MAX_INVALID_ATTEMPTS {
        return Err(PlayLanderError::TooManyInvalidAttempts {
            limit: MAX_INVALID_ATTEMPTS,
        });
    }
    Ok(())
}

enum PromptTurnOutcome {
    Command(BurnCommand),
    Quit,
    Eof,
}

fn prompt_duration<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    interactive: bool,
    time_seconds: u32,
) -> Result<Option<PilotInput<u32>>, PlayLanderError> {
    let mut attempts = 0usize;
    loop {
        if interactive {
            write_flushed(
                writer,
                &format!("Burn duration ({MIN_DURATION_S}..={MAX_DURATION_S} sec): "),
            )?;
        }
        match read_line_bounded(reader, MAX_INPUT_LINE_BYTES) {
            Ok(None) => {
                if interactive {
                    return Ok(None);
                }
                return Err(PlayLanderError::UnexpectedEofMidTurn { time_seconds });
            }
            Ok(Some(line)) => {
                let tokens: Vec<&str> = line.split_ascii_whitespace().collect();
                if tokens.len() != 1 {
                    let err = if tokens.is_empty() {
                        InputError::EmptyInput
                    } else {
                        InputError::InvalidTokenCount
                    };
                    if interactive {
                        write_flushed(writer, &format!("Invalid input: {err}\n"))?;
                        record_invalid_attempt(&mut attempts)?;
                        continue;
                    }
                    return Err(PlayLanderError::Input(err));
                }
                match parse_unsigned_u32_token(tokens[0]) {
                    Ok(val) => return Ok(Some(val)),
                    Err(err) => {
                        if interactive {
                            write_flushed(writer, &format!("Invalid input: {err}\n"))?;
                            record_invalid_attempt(&mut attempts)?;
                            continue;
                        }
                        return Err(PlayLanderError::Input(err));
                    }
                }
            }
            Err(InputError::StreamFlood) => {
                return Err(PlayLanderError::Input(InputError::StreamFlood));
            }
            Err(err) => {
                if interactive {
                    write_flushed(writer, &format!("Invalid input: {err}\n"))?;
                    record_invalid_attempt(&mut attempts)?;
                    continue;
                }
                return Err(PlayLanderError::Input(err));
            }
        }
    }
}

fn prompt_burn_command<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    state: &LanderState,
    interactive: bool,
) -> Result<PromptTurnOutcome, PlayLanderError> {
    let mut attempts = 0usize;
    loop {
        if interactive {
            write_flushed(
                writer,
                "Burn rate (0..=200 lb/s) or '<rate> <secs>' (q to abort): ",
            )?;
        }

        let first_line = match read_line_bounded(reader, MAX_INPUT_LINE_BYTES) {
            Ok(None) => return Ok(PromptTurnOutcome::Eof),
            Ok(Some(line)) => line,
            Err(InputError::StreamFlood) => {
                return Err(PlayLanderError::Input(InputError::StreamFlood));
            }
            Err(err) => {
                if interactive {
                    write_flushed(writer, &format!("Invalid input: {err}\n"))?;
                    record_invalid_attempt(&mut attempts)?;
                    continue;
                }
                return Err(PlayLanderError::Input(err));
            }
        };

        let cmd = match parse_burn_prompt_line(&first_line) {
            Ok(BurnPromptCommand::Quit) => return Ok(PromptTurnOutcome::Quit),
            Ok(BurnPromptCommand::FullCommand(c)) => c,
            Ok(BurnPromptCommand::BurnRateOnly(burn_rate_lbs_s)) => {
                // Validate burn rate upfront when interactive so invalid rates fail before asking duration.
                if interactive && burn_rate_lbs_s > MAX_BURN_RATE_LBS_S {
                    write_flushed(
                        writer,
                        &format!(
                            "Invalid command: burn rate must be <= {MAX_BURN_RATE_LBS_S} lb/s.\n"
                        ),
                    )?;
                    record_invalid_attempt(&mut attempts)?;
                    continue;
                }
                let duration_seconds =
                    match prompt_duration(reader, writer, interactive, state.time_seconds)? {
                        None => return Ok(PromptTurnOutcome::Eof),
                        Some(PilotInput::Quit) => return Ok(PromptTurnOutcome::Quit),
                        Some(PilotInput::Value(d)) => d,
                    };
                BurnCommand {
                    burn_rate_lbs_s,
                    duration_seconds,
                }
            }
            Err(err) => {
                if interactive {
                    write_flushed(writer, &format!("Invalid input: {err}\n"))?;
                    record_invalid_attempt(&mut attempts)?;
                    continue;
                }
                return Err(PlayLanderError::Input(err));
            }
        };

        match validate_burn(state, &cmd) {
            Ok(()) => return Ok(PromptTurnOutcome::Command(cmd)),
            Err(err) => {
                if interactive {
                    write_flushed(writer, &format!("Command rejected: {err}.\n"))?;
                    record_invalid_attempt(&mut attempts)?;
                    continue;
                }
                return Err(PlayLanderError::Simulation(err));
            }
        }
    }
}

/// Runs a complete `play-lunar-lander` session according to `config`.
pub fn run_session<R: BufRead, W: Write>(
    config: &CliConfig,
    reader: &mut R,
    writer: &mut W,
) -> Result<SessionOutcome, PlayLanderError> {
    if config.mode == RunMode::Help {
        write_flushed(writer, help_text())?;
        return Ok(SessionOutcome::Landed(new_flight()));
    }

    let mut state = new_flight();
    let mut last_burn_rate = 0_u32;

    match config.mode {
        RunMode::Help => Ok(SessionOutcome::Landed(state)),
        RunMode::Demo => {
            write_flushed(
                writer,
                &format!(
                    "=== LUNAR LANDER: AUTOPILOT DEMO (SEED {}) ===\n",
                    config.seed
                ),
            )?;
            let initial_hud = render_hud(&state, last_burn_rate)?;
            write_flushed(writer, &format!("{initial_hud}\n"))?;

            while state.status == FlightStatus::InFlight {
                let cmd = auto_land_command(&state);
                write_flushed(
                    writer,
                    &format!(
                        "Autopilot -> burn {} lb/s for {}s\n",
                        cmd.burn_rate_lbs_s, cmd.duration_seconds
                    ),
                )?;
                last_burn_rate = cmd.burn_rate_lbs_s;
                state = step_burn(&state, &cmd).map_err(PlayLanderError::Simulation)?;
                let hud = render_hud(&state, last_burn_rate)?;
                write_flushed(writer, &format!("{hud}\n"))?;
            }

            write_flushed(writer, &format_landing_summary(&state))?;
            Ok(SessionOutcome::Landed(state))
        }
        RunMode::Interactive | RunMode::Scripted => {
            let interactive = config.mode == RunMode::Interactive;
            if interactive {
                write_flushed(
                    writer,
                    &format!(
                        "=== LUNAR LANDER: APOLLO DESCENT (SEED {}) ===\n\
                         Max burn rate: {MAX_BURN_RATE_LBS_S} lb/s | Turn duration: {MIN_DURATION_S}..={MAX_DURATION_S} s\n",
                        config.seed
                    ),
                )?;
            }

            while state.status == FlightStatus::InFlight {
                let hud = render_hud(&state, last_burn_rate)?;
                write_flushed(writer, &format!("{hud}\n"))?;

                match prompt_burn_command(reader, writer, &state, interactive)? {
                    PromptTurnOutcome::Command(cmd) => {
                        last_burn_rate = cmd.burn_rate_lbs_s;
                        state = step_burn(&state, &cmd).map_err(PlayLanderError::Simulation)?;
                    }
                    PromptTurnOutcome::Quit => {
                        write_flushed(writer, "Mission aborted by pilot.\n")?;
                        return Ok(SessionOutcome::Quit(state));
                    }
                    PromptTurnOutcome::Eof => {
                        if interactive {
                            write_flushed(writer, "\nEnd of input reached. Telemetry paused.\n")?;
                        }
                        return Ok(SessionOutcome::Eof(state));
                    }
                }
            }

            let final_hud = render_hud(&state, last_burn_rate)?;
            write_flushed(writer, &format!("{final_hud}\n"))?;
            write_flushed(writer, &format_landing_summary(&state))?;
            Ok(SessionOutcome::Landed(state))
        }
    }
}
