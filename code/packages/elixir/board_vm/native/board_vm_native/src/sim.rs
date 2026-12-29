//! # The virtual board, as Elixir holds it
//!
//! There is one virtual board, the Rust crate `board-vm-virtual`: the
//! firmware's own dispatcher, interpreter and HAL adapters over fake
//! peripherals. This file adds nothing to it. It turns Elixir terms into
//! its options, its outcomes into terms, and puts it behind a lock.
//!
//! The boards it can be, and the scenario text that wires one, are that
//! crate's [`Profile`] and [`VirtualBoard::from_scenario`], so there is no
//! second list of names and no second parser here.
//!
//! ## Bounding what one call can cost
//!
//! The NIFs here that do work run on dirty CPU schedulers, and the work is
//! still bounded:
//!
//! * a term is measured before it is looked at: a profile name, a scenario
//!   ([`MAX_SCENARIO_BYTES`]) and the bytes of one exchange
//!   ([`MAX_WIRE_BYTES`]) have ceilings;
//! * `VirtualBoard` bounds the rest: the frames and instruction budgets of
//!   one exchange, the bytes that may wait, and the events it keeps;
//! * `max_instruction_budget` and `max_events` above their ceilings are
//!   refused here rather than quietly clamped.

use std::sync::Mutex;

use board_vm_fake_peripherals::AttachError;
use board_vm_runtime::{GpioMode, RuntimeErrorKind, Value as RuntimeValue};
use board_vm_virtual::{
    Event, ExchangeError, Options, Outcome, Profile, SharedClock, VirtualBoard, MAX_BUDGET_CEILING,
    MAX_EVENTS_CEILING, MAX_SCENARIO_BYTES, SLICES_PER_EXCHANGE,
};
use erl_nif_bridge::{ErlNifEnv, ERL_NIF_TERM};

use crate::terms::*;
use crate::wire::MAX_WIRE_BYTES;

/// Longer than any profile name; a longer binary is not looked at.
const MAX_PROFILE_BYTES: usize = 32;

/// The board's options, read from an Elixir map (missing keys take the
/// crate's defaults).
unsafe fn read_options(env: ErlNifEnv, opts: ERL_NIF_TERM) -> TermResult<Options> {
    let mut options = Options::default();
    if let Some(term) = map_option(env, opts, "max_instruction_budget")? {
        options.max_budget = get_int_in(env, term, 0, i64::from(MAX_BUDGET_CEILING))? as u32;
    }
    if let Some(term) = map_option(env, opts, "max_events")? {
        options.max_events = get_int_in(env, term, 0, MAX_EVENTS_CEILING as i64)? as usize;
    }
    if let Some(term) = map_option(env, opts, "board_nonce")? {
        options.nonce = get_u32(env, term)?;
    }
    Ok(options)
}

/// A board from `%{profile: name}` or `%{scenario: text}` (one of the two),
/// plus the options above. The clock is the board's own and virtual, so
/// `time.sleep_ms` takes no real time.
pub unsafe fn build(
    env: ErlNifEnv,
    opts: ERL_NIF_TERM,
) -> TermResult<Result<VirtualBoard, ERL_NIF_TERM>> {
    let options = read_options(env, opts)?;
    let clock = SharedClock::default();
    let profile = map_option(env, opts, "profile")?;
    let scenario = map_option(env, opts, "scenario")?;
    match (profile, scenario) {
        (Some(name), None) => {
            let name = get_binary(env, name, MAX_PROFILE_BYTES)?;
            let profile = std::str::from_utf8(name).ok().and_then(Profile::from_name);
            Ok(match profile {
                Some(profile) => Ok(VirtualBoard::new(profile, clock, options)),
                None => Err(make_atom(env, "unknown_profile")),
            })
        }
        (None, Some(text)) => {
            let text = get_binary(env, text, MAX_SCENARIO_BYTES)?;
            let Ok(text) = std::str::from_utf8(text) else {
                return Ok(Err(make_atom(env, "scenario_not_utf8")));
            };
            Ok(
                VirtualBoard::from_scenario(text, clock, options).map_err(|refused| {
                    make_tuple(
                        env,
                        &[
                            make_atom(env, "scenario"),
                            make_int(env, refused.line as i64),
                            make_binary(env, refused.reason.as_bytes()),
                        ],
                    )
                }),
            )
        }
        _ => Err(Badarg),
    }
}

/// The atom for a refused exchange or poll; a poll over the cap also says
/// what was asked for.
pub unsafe fn refusal(env: ErlNifEnv, error: ExchangeError, budget: u32) -> ERL_NIF_TERM {
    match error {
        ExchangeError::InputOverflow => make_atom(env, "input_overflow"),
        ExchangeError::BudgetTooLarge => make_tuple(
            env,
            &[
                make_atom(env, "instruction_budget"),
                make_int(env, i64::from(budget)),
            ],
        ),
    }
}

/// Why a level could not be held on a pin.
pub unsafe fn set_input_error(env: ErlNifEnv, error: AttachError) -> ERL_NIF_TERM {
    make_atom(
        env,
        match error {
            AttachError::NoSuchPin => "no_such_pin",
            // The scenario gave this pin a fault a held level cannot act out.
            _ => "pin_refused",
        },
    )
}

// -- terms ------------------------------------------------------------------------

fn mode_name(mode: GpioMode) -> &'static str {
    match mode {
        GpioMode::Input => "input",
        GpioMode::Output => "output",
        GpioMode::InputPullup => "input_pullup",
        GpioMode::InputPulldown => "input_pulldown",
    }
}

unsafe fn event_term(env: ErlNifEnv, event: &Event) -> ERL_NIF_TERM {
    let int = |n: i64| make_int(env, n);
    match *event {
        Event::GpioOpen { pin, mode } => make_tuple(
            env,
            &[
                make_atom(env, "gpio_open"),
                int(pin as i64),
                make_atom(env, mode_name(mode)),
            ],
        ),
        Event::GpioWrite { pin, high } => make_tuple(
            env,
            &[
                make_atom(env, "gpio_write"),
                int(pin as i64),
                make_bool(env, high),
            ],
        ),
        Event::GpioRead { pin, high } => make_tuple(
            env,
            &[
                make_atom(env, "gpio_read"),
                int(pin as i64),
                make_bool(env, high),
            ],
        ),
        Event::GpioClose { pin } => {
            make_tuple(env, &[make_atom(env, "gpio_close"), int(pin as i64)])
        }
        Event::GpioCloseFailed { pin } => make_tuple(
            env,
            &[make_atom(env, "gpio_close_failed"), int(pin as i64)],
        ),
        Event::SleepMs(ms) => make_tuple(env, &[make_atom(env, "sleep_ms"), int(ms as i64)]),
    }
}

unsafe fn events_term(env: ErlNifEnv, events: &[Event]) -> ERL_NIF_TERM {
    let terms: Vec<ERL_NIF_TERM> = events.iter().map(|e| event_term(env, e)).collect();
    make_list_of(env, &terms)
}

pub unsafe fn outcome_term(env: ErlNifEnv, outcome: &Outcome) -> ERL_NIF_TERM {
    let refused: Vec<ERL_NIF_TERM> = outcome
        .refused
        .iter()
        .map(|budget| {
            make_tuple(
                env,
                &[
                    make_atom(env, "instruction_budget"),
                    make_int(env, *budget as i64),
                ],
            )
        })
        .collect();
    make_atom_map(
        env,
        &[
            ("reply", make_binary(env, &outcome.reply)),
            ("events", events_term(env, &outcome.events)),
            (
                "events_dropped",
                make_int(env, outcome.dropped_events.min(i64::MAX as u64) as i64),
            ),
            ("refused", make_list_of(env, &refused)),
            ("stream_errors", make_int(env, outcome.stream_errors as i64)),
            ("pending", make_int(env, outcome.pending as i64)),
        ],
    )
}

/// One background slice, as the map `Sim.poll/2` returns.
pub unsafe fn poll(
    env: ErlNifEnv,
    board: &mut VirtualBoard,
    budget: u32,
) -> Result<ERL_NIF_TERM, ExchangeError> {
    let polled = board.poll(budget)?;
    let report = match polled.report {
        Ok(None) => make_atom(env, "idle"),
        Ok(Some(report)) => {
            let returns = runtime_returns(env, report.return_value);
            make_atom_map(
                env,
                &[
                    ("program_id", make_int(env, report.program_id as i64)),
                    (
                        "status",
                        make_atom(env, crate::wire::run_status_atom(report.status)),
                    ),
                    (
                        "instructions_executed",
                        make_int(env, report.instructions_executed as i64),
                    ),
                    ("elapsed_ms", make_int(env, report.elapsed_ms as i64)),
                    ("stack_depth", make_int(env, report.stack_depth as i64)),
                    ("open_handles", make_int(env, report.open_handles as i64)),
                    ("returns", returns),
                ],
            )
        }
        Err(e) => tagged(env, "error", background_error_term(env, e)),
    };
    Ok(make_atom_map(
        env,
        &[
            ("report", report),
            ("events", events_term(env, &polled.events)),
            (
                "events_dropped",
                make_int(env, polled.dropped_events.min(i64::MAX as u64) as i64),
            ),
        ],
    ))
}

/// The slices that pass on a link while one request crosses it
/// ([`SLICES_PER_EXCHANGE`], none on a profile that does not advance runs),
/// as the map `Sim.link_time/1` returns.
pub unsafe fn link_time(env: ErlNifEnv, board: &mut VirtualBoard) -> ERL_NIF_TERM {
    let (events, dropped) = board.main_loop(SLICES_PER_EXCHANGE);
    make_atom_map(
        env,
        &[
            ("events", events_term(env, &events)),
            (
                "events_dropped",
                make_int(env, dropped.min(i64::MAX as u64) as i64),
            ),
        ],
    )
}

/// Why a background run ended early: `:invalid_program`,
/// `:invalid_bytecode`, or `{:runtime, kind, ip}` with the runtime's own
/// fault kind and the bytecode offset it stopped at — the same facts a
/// foreground fault's ERROR frame carries, so neither path loses them.
unsafe fn background_error_term(
    env: ErlNifEnv,
    error: board_vm_device::BackgroundRunError,
) -> ERL_NIF_TERM {
    match error {
        board_vm_device::BackgroundRunError::InvalidProgram => make_atom(env, "invalid_program"),
        board_vm_device::BackgroundRunError::InvalidBytecode => make_atom(env, "invalid_bytecode"),
        board_vm_device::BackgroundRunError::Runtime(e) => make_tuple(
            env,
            &[
                make_atom(env, "runtime"),
                make_atom(env, runtime_error_kind_name(e.kind)),
                make_int(env, e.ip.min(i64::MAX as usize) as i64),
            ],
        ),
    }
}

/// Exhaustive on purpose: a new runtime fault kind fails this build
/// instead of reaching Elixir under a vague name.
fn runtime_error_kind_name(kind: RuntimeErrorKind) -> &'static str {
    match kind {
        RuntimeErrorKind::InvalidBytecode => "invalid_bytecode",
        RuntimeErrorKind::ValidationFailed => "validation_failed",
        RuntimeErrorKind::StackOverflow => "stack_overflow",
        RuntimeErrorKind::StackUnderflow => "stack_underflow",
        RuntimeErrorKind::TypeMismatch => "type_mismatch",
        RuntimeErrorKind::UnsupportedCapability => "unsupported_capability",
        RuntimeErrorKind::HandleNotFound => "handle_not_found",
        RuntimeErrorKind::ResourceBusy => "resource_busy",
        RuntimeErrorKind::InvalidPin => "invalid_pin",
        RuntimeErrorKind::UnsupportedMode => "unsupported_mode",
        RuntimeErrorKind::BoardFault => "board_fault",
        RuntimeErrorKind::ByteBufferTooLarge => "byte_buffer_too_large",
        RuntimeErrorKind::EntryDepthMismatch => "entry_depth_mismatch",
        RuntimeErrorKind::CleanupFailed => "cleanup_failed",
        RuntimeErrorKind::CleanupPending => "cleanup_pending",
    }
}

/// A background run's result as the `returns` list a RUN_REPORT gives: empty
/// for unit, else one `{kind, value}`. Handles and byte buffers are encoded
/// as `board-vm-device` puts them on the wire (handle = index | generation
/// << 8), so a background report and a foreground RUN_REPORT agree.
/// Exhaustive, so a new runtime value kind fails this build.
unsafe fn runtime_returns(env: ErlNifEnv, value: RuntimeValue) -> ERL_NIF_TERM {
    let one = |kind: &str, v: ERL_NIF_TERM| {
        make_list_of(env, &[make_tuple(env, &[make_atom(env, kind), v])])
    };
    match value {
        RuntimeValue::Unit => make_list_of(env, &[]),
        RuntimeValue::Bool(b) => one("bool", make_bool(env, b)),
        RuntimeValue::U8(n) => one("u8", make_int(env, n as i64)),
        RuntimeValue::U16(n) => one("u16", make_int(env, n as i64)),
        RuntimeValue::U32(n) => one("u32", make_int(env, n as i64)),
        RuntimeValue::I16(n) => one("i16", make_int(env, n as i64)),
        RuntimeValue::Handle(h) => one(
            "handle",
            make_int(
                env,
                (u16::from(h.index) | (u16::from(h.generation) << 8)) as i64,
            ),
        ),
        RuntimeValue::Bytes(bytes) => one("bytes", make_binary(env, bytes.as_slice())),
    }
}

/// The resource the BEAM holds: the board behind a lock, because dirty
/// schedulers can call into the same board from several processes at once.
pub type SimResource = Mutex<VirtualBoard>;

pub fn exchange_limit() -> usize {
    MAX_WIRE_BYTES
}
