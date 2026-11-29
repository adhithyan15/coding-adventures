//! # play-hamurabi
//!
//! Hardened interactive CLI and pure parser/session library driving the
//! deterministic `hamurabi` simulation core (`GAME01`).
//!
//! ## Architecture
//!
//! ```text
//!   CLI args ──▶ parse_cli_args() ──▶ CliConfig { seed, mode }
//!                                         │
//!   stdin    ──▶ read_line_bounded()      ▼
//!            ──▶ parse_turn_tokens() ─▶ run_session() ──▶ hamurabi::step_year()
//!                                         │
//!                                         ▼
//!                                 stdout (teletype reports)
//! ```
//!
//! All parsing and game-loop state live in this library crate so unit tests,
//! integration tests, and hostile-input fuzzers can exercise the full CLI
//! behavior deterministically without spawning terminals.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::ffi::OsString;
use std::fmt;
use std::io::{BufRead, Write};

use hamurabi::{
    format_report, new_game, step_year, validate_order, GameStatus, HamurabiError, HamurabiState,
    TurnOrder,
};

/// Default PRNG seed honoring the 1968 DEC PDP-8 FOCAL Hamurabi release.
pub const DEFAULT_SEED: u64 = 1968;

/// Maximum bytes accepted on any single line from `stdin` (4 KiB).
///
/// Bounding line length prevents unbounded heap growth when an adversarial
/// caller pipes megabytes of non-newline data.
pub const MAX_INPUT_LINE_BYTES: usize = 4096;

/// Maximum bytes drained past [`MAX_INPUT_LINE_BYTES`] while searching for `\n` (1 MiB).
///
/// Prevents infinite draining on continuous non-newline streams (such as `/dev/zero`).
pub const MAX_LINE_DRAIN_BYTES: usize = 1_048_576;

/// Maximum consecutive invalid attempts allowed per interactive prompt.
///
/// Prevents infinite retry loops when piped malformed lines continuously.
pub const MAX_INVALID_ATTEMPTS: usize = 1_024;

/// Execution mode selected via CLI flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    /// Interactive year-by-year prompts on `stdin`/`stdout`.
    Interactive,
    /// Non-interactive 10-year steward demonstration.
    Demo,
    /// Non-interactive scripted mode: fails fast on bad input or mid-turn EOF.
    Scripted,
    /// Print command-line usage information and exit cleanly.
    Help,
}

/// Parsed command-line configuration for `play-hamurabi`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliConfig {
    /// Deterministic PCG32 seed passed to `hamurabi::new_game`.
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
    /// Multiple incompatible run modes (`--demo` and `--scripted`) were combined.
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
                write!(f, "--demo and --scripted cannot be used together")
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
    "play-hamurabi - Interactive Sumerian resource allocation game (GAME01)\n\
     \n\
     USAGE:\n\
       play-hamurabi [OPTIONS]\n\
     \n\
     OPTIONS:\n\
       --seed <N>    Set deterministic PCG32 seed (u64, default: 1968)\n\
       --demo        Run a non-interactive 10-year steward demonstration\n\
       --scripted    Read non-interactive orders from stdin (fail-fast on error)\n\
       -h, --help    Show this help message and exit\n\
     \n\
     GAMEPLAY:\n\
       Each year for 10 years, decide:\n\
         1. Acres to buy (+N) or sell (-N) at the current market price\n\
         2. Bushels to feed the population (20 bushels per citizen)\n\
         3. Acres to plant with grain (1 citizen tends 10 acres; 1 bushel seeds 2 acres)\n\
       At the first prompt, enter either a single integer or all three values\n\
       separated by spaces (e.g. '0 2000 1000'). Type 'quit' or 'q' to abdicate.\n"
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
            "--demo" => {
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

/// Errors produced while reading or parsing player input lines.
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
    /// Parsed integer exceeded the target type's valid range (`i32` or `u32`).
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
            Self::EmptyInput => write!(f, "please enter a number (or 'quit' to abdicate)"),
            Self::NegativeValue => write!(f, "value cannot be negative"),
            Self::InvalidInteger => write!(f, "expected a whole integer"),
            Self::OutOfRange => write!(f, "integer is outside the supported range"),
            Self::InvalidTokenCount => {
                write!(f, "expected either 1 value or 3 space-separated values")
            }
        }
    }
}

impl std::error::Error for InputError {}

/// Parsed result of a single player input token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerInput<T> {
    /// Numeric value entered by the player.
    Value(T),
    /// Player requested to quit (`q`, `quit`, or `exit`).
    Quit,
}

/// Parsed first-prompt command: either a single land trade delta, a full 3-tuple, or quit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstPromptCommand {
    /// Only `acres_delta` was entered; follow-up prompts should ask for feed & plant.
    AcresDelta(i32),
    /// Full turn order entered on one line (`<acres_delta> <bushels_to_feed> <acres_to_plant>`).
    FullOrder(TurnOrder),
    /// Player asked to quit.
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

/// Parses a signed `i32` token (or quit command), rejecting overflow such as `i64::MAX`.
pub fn parse_signed_i32_token(token: &str) -> Result<PlayerInput<i32>, InputError> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(InputError::EmptyInput);
    }
    if is_quit_keyword(trimmed) {
        return Ok(PlayerInput::Quit);
    }

    let val = parse_strict_i64(trimmed)?;
    i32::try_from(val)
        .map(PlayerInput::Value)
        .map_err(|_| InputError::OutOfRange)
}

/// Parses an unsigned `u32` token (or quit command), rejecting negatives and `> u32::MAX`.
pub fn parse_unsigned_u32_token(token: &str) -> Result<PlayerInput<u32>, InputError> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(InputError::EmptyInput);
    }
    if is_quit_keyword(trimmed) {
        return Ok(PlayerInput::Quit);
    }
    if let Some(rest) = trimmed.strip_prefix('-') {
        // Distinguish "-abc" from "-5": if the rest are digits, report NegativeValue.
        if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
            return Err(InputError::NegativeValue);
        }
        return Err(InputError::InvalidInteger);
    }

    let val = parse_strict_i64(trimmed)?;
    u32::try_from(val)
        .map(PlayerInput::Value)
        .map_err(|_| InputError::OutOfRange)
}

fn parse_strict_i64(trimmed: &str) -> Result<i64, InputError> {
    let (neg, digits) = if let Some(rest) = trimmed.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        (false, rest)
    } else {
        (false, trimmed)
    };

    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(InputError::InvalidInteger);
    }

    if neg {
        let with_sign = format!("-{digits}");
        with_sign.parse::<i64>().map_err(|_| InputError::OutOfRange)
    } else {
        digits.parse::<i64>().map_err(|_| InputError::OutOfRange)
    }
}

/// Parses the first prompt line: `quit`, a single `acres_delta`, or `<acres> <feed> <plant>`.
pub fn parse_first_prompt_line(line: &str) -> Result<FirstPromptCommand, InputError> {
    let tokens: Vec<&str> = line.split_ascii_whitespace().collect();
    match tokens.as_slice() {
        [] => Err(InputError::EmptyInput),
        [single] => match parse_signed_i32_token(single)? {
            PlayerInput::Quit => Ok(FirstPromptCommand::Quit),
            PlayerInput::Value(delta) => Ok(FirstPromptCommand::AcresDelta(delta)),
        },
        [a, b, c] => {
            let acres_delta = match parse_signed_i32_token(a)? {
                PlayerInput::Quit => return Ok(FirstPromptCommand::Quit),
                PlayerInput::Value(v) => v,
            };
            let bushels_to_feed = match parse_unsigned_u32_token(b)? {
                PlayerInput::Quit => return Ok(FirstPromptCommand::Quit),
                PlayerInput::Value(v) => v,
            };
            let acres_to_plant = match parse_unsigned_u32_token(c)? {
                PlayerInput::Quit => return Ok(FirstPromptCommand::Quit),
                PlayerInput::Value(v) => v,
            };
            Ok(FirstPromptCommand::FullOrder(TurnOrder {
                acres_delta,
                bushels_to_feed,
                acres_to_plant,
            }))
        }
        _ => Err(InputError::InvalidTokenCount),
    }
}

/// Errors produced during a game session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayError {
    /// Input parsing or bounded read failure (in `--scripted` mode).
    Input(InputError),
    /// Simulation order rejection (in `--scripted` mode or demo failure).
    Simulation(HamurabiError),
    /// `stdin` reached EOF mid-turn in `--scripted` mode.
    UnexpectedEofMidTurn {
        /// Year in which EOF interrupted the turn.
        year: u8,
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

impl fmt::Display for PlayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(err) => write!(f, "{err}"),
            Self::Simulation(err) => write!(f, "{err}"),
            Self::UnexpectedEofMidTurn { year } => {
                write!(f, "unexpected end of input mid-turn in year {year}")
            }
            Self::TooManyInvalidAttempts { limit } => {
                write!(f, "too many consecutive invalid inputs (limit: {limit})")
            }
            Self::BrokenPipe => write!(f, "output pipe closed"),
            Self::IoWriteFailed => write!(f, "failed writing to output stream"),
        }
    }
}

impl std::error::Error for PlayError {}

/// Outcome of a completed `play-hamurabi` session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionOutcome {
    /// Game reached a terminal `HamurabiState` (Won, Impeached, or Extinction).
    Completed(HamurabiState),
    /// Player explicitly typed `quit`/`q`/`exit`.
    Quit(HamurabiState),
    /// Input stream reached EOF at a clean turn boundary (or interactively mid-turn).
    Eof(HamurabiState),
}

/// Deterministic AI steward policy used by `--demo`.
///
/// Balances feeding every citizen (20 bushels/person), selling land during
/// shortages, buying modest acreage when grain reserves are plentiful and prices
/// are favorable, and planting as much land as labor and seed allow.
#[must_use]
pub fn demo_steward_order(state: &HamurabiState) -> TurnOrder {
    let feed_needed = state.population.saturating_mul(20);
    let price = state.land_price.max(1);

    let acres_delta = if state.bushels < feed_needed.saturating_add(400) {
        let deficit = feed_needed
            .saturating_add(400)
            .saturating_sub(state.bushels);
        let to_sell = deficit.div_ceil(price).min(state.acres);
        -(to_sell.min(i32::MAX as u32) as i32)
    } else if state.bushels > feed_needed.saturating_add(1500) && price <= 22 {
        let surplus = state.bushels - feed_needed - 1000;
        let to_buy = (surplus / price).min(50);
        to_buy as i32
    } else {
        0
    };

    let acres_after_trade = if acres_delta >= 0 {
        state.acres.saturating_add(acres_delta as u32)
    } else {
        let sold = (-(acres_delta as i64)) as u32;
        state.acres.saturating_sub(sold)
    };

    let bushels_after_trade = if acres_delta > 0 {
        let cost = (acres_delta as u64).saturating_mul(price as u64);
        (state.bushels as u64).saturating_sub(cost) as u32
    } else if acres_delta < 0 {
        let sold = (-(acres_delta as i64)) as u64;
        let revenue = sold.saturating_mul(price as u64);
        (state.bushels as u64)
            .saturating_add(revenue)
            .min(u32::MAX as u64) as u32
    } else {
        state.bushels
    };

    let bushels_to_feed = feed_needed.min(bushels_after_trade);
    let bushels_remaining = bushels_after_trade.saturating_sub(bushels_to_feed);
    let max_labor = state.population.saturating_mul(10);
    let max_seed = bushels_remaining.saturating_mul(2);
    let acres_to_plant = acres_after_trade.min(max_labor).min(max_seed);

    TurnOrder {
        acres_delta,
        bushels_to_feed,
        acres_to_plant,
    }
}

fn write_flushed<W: Write>(writer: &mut W, text: &str) -> Result<(), PlayError> {
    let map_write_err = |err: std::io::Error| {
        if err.kind() == std::io::ErrorKind::BrokenPipe {
            PlayError::BrokenPipe
        } else {
            PlayError::IoWriteFailed
        }
    };
    writer.write_all(text.as_bytes()).map_err(map_write_err)?;
    writer.flush().map_err(map_write_err)
}

enum PromptTurnOutcome {
    Order(TurnOrder),
    Quit,
    Eof,
}

fn record_invalid_attempt(attempts: &mut usize) -> Result<(), PlayError> {
    *attempts = attempts.saturating_add(1);
    if *attempts >= MAX_INVALID_ATTEMPTS {
        return Err(PlayError::TooManyInvalidAttempts {
            limit: MAX_INVALID_ATTEMPTS,
        });
    }
    Ok(())
}

fn prompt_for_u32<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    prompt: &str,
    interactive: bool,
    year: u8,
) -> Result<Option<PlayerInput<u32>>, PlayError> {
    let mut attempts = 0usize;
    loop {
        if interactive {
            write_flushed(writer, prompt)?;
        }
        match read_line_bounded(reader, MAX_INPUT_LINE_BYTES) {
            Ok(None) => {
                if interactive {
                    return Ok(None);
                }
                return Err(PlayError::UnexpectedEofMidTurn { year });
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
                    return Err(PlayError::Input(err));
                }
                match parse_unsigned_u32_token(tokens[0]) {
                    Ok(val) => return Ok(Some(val)),
                    Err(err) => {
                        if interactive {
                            write_flushed(writer, &format!("Invalid input: {err}\n"))?;
                            record_invalid_attempt(&mut attempts)?;
                            continue;
                        }
                        return Err(PlayError::Input(err));
                    }
                }
            }
            Err(InputError::StreamFlood) => {
                return Err(PlayError::Input(InputError::StreamFlood));
            }
            Err(err) => {
                if interactive {
                    write_flushed(writer, &format!("Invalid input: {err}\n"))?;
                    record_invalid_attempt(&mut attempts)?;
                    continue;
                }
                return Err(PlayError::Input(err));
            }
        }
    }
}

fn prompt_turn_order<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    state: &HamurabiState,
    interactive: bool,
) -> Result<PromptTurnOutcome, PlayError> {
    let mut attempts = 0usize;
    loop {
        if interactive {
            write_flushed(
                writer,
                "Acres to buy (+) or sell (-), or '<acres> <feed> <plant>' (q to quit): ",
            )?;
        }

        let first_line = match read_line_bounded(reader, MAX_INPUT_LINE_BYTES) {
            Ok(None) => return Ok(PromptTurnOutcome::Eof),
            Ok(Some(line)) => line,
            Err(InputError::StreamFlood) => {
                return Err(PlayError::Input(InputError::StreamFlood));
            }
            Err(err) => {
                if interactive {
                    write_flushed(writer, &format!("Invalid input: {err}\n"))?;
                    record_invalid_attempt(&mut attempts)?;
                    continue;
                }
                return Err(PlayError::Input(err));
            }
        };

        let order = match parse_first_prompt_line(&first_line) {
            Ok(FirstPromptCommand::Quit) => return Ok(PromptTurnOutcome::Quit),
            Ok(FirstPromptCommand::FullOrder(ord)) => ord,
            Ok(FirstPromptCommand::AcresDelta(acres_delta)) => {
                let bushels_to_feed = match prompt_for_u32(
                    reader,
                    writer,
                    "How many bushels do you wish to feed your people? ",
                    interactive,
                    state.year,
                )? {
                    None => return Ok(PromptTurnOutcome::Eof),
                    Some(PlayerInput::Quit) => return Ok(PromptTurnOutcome::Quit),
                    Some(PlayerInput::Value(v)) => v,
                };
                let acres_to_plant = match prompt_for_u32(
                    reader,
                    writer,
                    "How many acres do you wish to plant with seed? ",
                    interactive,
                    state.year,
                )? {
                    None => return Ok(PromptTurnOutcome::Eof),
                    Some(PlayerInput::Quit) => return Ok(PromptTurnOutcome::Quit),
                    Some(PlayerInput::Value(v)) => v,
                };
                TurnOrder {
                    acres_delta,
                    bushels_to_feed,
                    acres_to_plant,
                }
            }
            Err(err) => {
                if interactive {
                    write_flushed(writer, &format!("Invalid input: {err}\n"))?;
                    record_invalid_attempt(&mut attempts)?;
                    continue;
                }
                return Err(PlayError::Input(err));
            }
        };

        match validate_order(state, &order) {
            Ok(()) => return Ok(PromptTurnOutcome::Order(order)),
            Err(err) => {
                if interactive {
                    write_flushed(writer, &format!("Hamurabi, think again! {err}.\n"))?;
                    record_invalid_attempt(&mut attempts)?;
                    continue;
                }
                return Err(PlayError::Simulation(err));
            }
        }
    }
}

/// Runs a complete `play-hamurabi` session according to `config`.
pub fn run_session<R: BufRead, W: Write>(
    config: &CliConfig,
    reader: &mut R,
    writer: &mut W,
) -> Result<SessionOutcome, PlayError> {
    if config.mode == RunMode::Help {
        write_flushed(writer, help_text())?;
        return Ok(SessionOutcome::Completed(new_game(config.seed)));
    }

    let mut state = new_game(config.seed);

    match config.mode {
        RunMode::Help => unreachable_free_noop(state),
        RunMode::Demo => {
            write_flushed(
                writer,
                &format!("=== HAMURABI (DEMO STEWARD, SEED {}) ===\n\n", config.seed),
            )?;
            while state.status == GameStatus::Playing {
                write_flushed(writer, &format_report(&state))?;
                let order = demo_steward_order(&state);
                write_flushed(
                    writer,
                    &format!(
                        "Steward orders -> Land: {:+}, Feed: {}, Plant: {}\n\n",
                        order.acres_delta, order.bushels_to_feed, order.acres_to_plant
                    ),
                )?;
                state = step_year(&state, &order).map_err(PlayError::Simulation)?;
            }
            write_flushed(writer, &format_report(&state))?;
            Ok(SessionOutcome::Completed(state))
        }
        RunMode::Interactive | RunMode::Scripted => {
            let interactive = config.mode == RunMode::Interactive;
            if interactive {
                write_flushed(
                    writer,
                    &format!(
                        "=== HAMURABI: GOVERN LAGASH (SEED {}) ===\n\
                         20 bushels feed 1 person; 1 person tends 10 acres; 1 bushel seeds 2 acres.\n\n",
                        config.seed
                    ),
                )?;
            }

            while state.status == GameStatus::Playing {
                write_flushed(writer, &format_report(&state))?;
                match prompt_turn_order(reader, writer, &state, interactive)? {
                    PromptTurnOutcome::Order(order) => {
                        state = step_year(&state, &order).map_err(PlayError::Simulation)?;
                        if interactive {
                            write_flushed(writer, "\n")?;
                        }
                    }
                    PromptTurnOutcome::Quit => {
                        write_flushed(writer, "You have abdicated the throne of Lagash.\n")?;
                        return Ok(SessionOutcome::Quit(state));
                    }
                    PromptTurnOutcome::Eof => {
                        if interactive {
                            write_flushed(writer, "\nEnd of input reached. Farewell.\n")?;
                        }
                        return Ok(SessionOutcome::Eof(state));
                    }
                }
            }

            write_flushed(writer, &format_report(&state))?;
            Ok(SessionOutcome::Completed(state))
        }
    }
}

fn unreachable_free_noop(state: HamurabiState) -> Result<SessionOutcome, PlayError> {
    Ok(SessionOutcome::Completed(state))
}
