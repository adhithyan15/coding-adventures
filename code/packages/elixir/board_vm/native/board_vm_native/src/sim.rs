//! # The virtual board: the firmware's dispatcher on a recording HAL
//!
//! A real Board VM board is three layers of Rust:
//!
//! ```text
//!   bytes on a UART / USB / TCP link
//!        │
//!   DeviceStreamEndpoint   splits the byte stream at 0x00, decodes COBS,
//!        │                 writes replies back                (board-vm-device)
//!   BoardVmDevice          admits requests, uploads, validates, runs (board-vm-device)
//!        │
//!   Runtime<Hal>           executes BVM1 bytecode             (board-vm-runtime)
//!        │
//!   BoardHal               touches the pins                   (per board)
//! ```
//!
//! The virtual board keeps the top three layers exactly and replaces only
//! the bottom one: `SimHal` records what a program did to the pins instead
//! of doing it. The byte stream is an in-memory queue. So a frame sent to
//! the virtual board meets the same parser, the same admission rules, the
//! same validator and the same interpreter that an ESP32 runs.
//!
//! ## Why not `board-vm-loopback`?
//!
//! `board-vm-cli`'s `sim://` uses `board-vm-loopback`. Its RUN_REPORT always
//! carries `return_count: 0`, so a program's result would be invisible, and
//! its HAL keeps only 128 events per exchange. `board-vm-device` is the code
//! boards ship and has neither limit.
//!
//! ## Bounding what one call can cost
//!
//! The NIFs here run on dirty CPU schedulers, and still bound their work:
//!
//! * RUN requests above `max_instruction_budget` are refused through the
//!   device's own admission hook (`DeviceRequestAdmission::admit_run`). A
//!   refused request is consumed, gets no reply, and changes no state, just as
//!   a board with a stricter policy would behave.
//!   `max_instruction_budget` itself is at most `MAX_MAX_BUDGET`.
//! * One `sim_exchange` serves at most `MAX_FRAMES_PER_CALL` frames, and stops
//!   serving once the RUN budgets it admitted reach `max_instruction_budget`:
//!   one call runs fewer than twice that many instructions. Any further
//!   bytes wait in the queue for the next call.
//! * The input queue holds at most `MAX_QUEUED_BYTES`.
//! * The HAL records at most `max_events` events and counts the rest.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use board_vm_device::{
    BoardVmDevice, DeviceByteStream, DeviceDescriptor, DeviceRequestAdmission,
    DeviceStreamAdmissionError, DeviceStreamEndpoint, DeviceStreamPoll,
};
use board_vm_ir::features::FeatureSet;
use board_vm_protocol::{Frame, RunRequest};
use board_vm_runtime::{
    BoardHal, BusKind, BusLines, GpioMode, HalError, Level, RuntimeErrorKind, Value as RuntimeValue,
};
use erl_nif_bridge::{ErlNifEnv, ERL_NIF_TERM};

use crate::terms::*;
use crate::wire::MAX_WIRE_BYTES;

/// Program bytes, stack values and handles. These are const generics of
/// `BoardVmDevice`, so they are fixed when this crate is compiled. They match
/// the ESP32 benchmark firmware's stack bound and a generous program buffer.
pub const MAX_PROGRAM_BYTES: usize = 4096;
pub const MAX_STACK: usize = 32;
pub const MAX_HANDLES: usize = 8;

const BOARD_ID: &str = "beam-sim";
const DEFAULT_NONCE: u32 = 0x5EED_0001;
const DEFAULT_MAX_BUDGET: u32 = 1_000_000;
const DEFAULT_MAX_EVENTS: usize = 100_000;
/// Ceiling on `max_events`, so one board cannot be told to keep a billion
/// (each event becomes a term; a million is tens of megabytes).
const MAX_MAX_EVENTS: usize = 1_000_000;
/// Ceiling on `max_instruction_budget`. A hundred million instructions is a
/// fraction of a second here; a u32 budget would hold a dirty scheduler and
/// the board's lock for minutes.
const MAX_MAX_BUDGET: u32 = 100_000_000;
const MAX_FRAMES_PER_CALL: usize = 32;
const MAX_QUEUED_BYTES: usize = 1 << 20;
/// Tokens and input levels the HAL will remember. A program can hold at most
/// `MAX_HANDLES` pins open; inputs are set by the host, one per pin.
const MAX_INPUTS: usize = 4096;

// -- the recording HAL --------------------------------------------------------

/// One thing a program did to the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimEvent {
    GpioOpen { pin: u16, mode: GpioMode },
    GpioWrite { pin: u16, high: bool },
    GpioRead { pin: u16, high: bool },
    GpioClose { pin: u16 },
    SleepMs(u16),
}

/// A `BoardHal` that records instead of driving pins.
///
/// * `gpio_open` hands out a token and remembers its pin, so events name
///   pins (what a developer cares about), not tokens.
/// * `gpio_read` returns the level the host set with `sim_set_input`, so
///   programs that read inputs can be tested. A pin nobody set reads as an
///   unconnected pin does: high when opened with a pull-up, low otherwise.
/// * `sleep_ms` advances a virtual clock and takes no time.
/// * Every other capability is the trait's default: unsupported. The
///   board advertises GPIO and time only.
#[derive(Debug)]
pub struct SimHal {
    now_ms: u32,
    next_token: u32,
    pins: HashMap<u32, (u16, GpioMode)>,
    inputs: HashMap<u16, bool>,
    events: Vec<SimEvent>,
    max_events: usize,
    dropped: u64,
}

impl SimHal {
    pub fn new(max_events: usize) -> Self {
        Self {
            now_ms: 0,
            next_token: 1,
            pins: HashMap::new(),
            inputs: HashMap::new(),
            events: Vec::new(),
            max_events,
            dropped: 0,
        }
    }

    fn record(&mut self, event: SimEvent) {
        if self.events.len() < self.max_events {
            self.events.push(event);
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
    }

    fn pin(&self, token: u32) -> Result<(u16, GpioMode), HalError> {
        self.pins.get(&token).copied().ok_or(HalError::InvalidPin)
    }

    /// Hand over the events recorded since the last call, and the count
    /// dropped since then.
    pub fn drain(&mut self) -> (Vec<SimEvent>, u64) {
        let dropped = std::mem::take(&mut self.dropped);
        (std::mem::take(&mut self.events), dropped)
    }

    pub fn set_input(&mut self, pin: u16, high: bool) -> Result<(), HalError> {
        if !self.inputs.contains_key(&pin) && self.inputs.len() >= MAX_INPUTS {
            return Err(HalError::ResourceBusy);
        }
        self.inputs.insert(pin, high);
        Ok(())
    }
}

impl BoardHal for SimHal {
    /// The HAL takes any pin number; only PWM and DAC, which it does not
    /// offer, are checked against this, and 256 is the most allowed.
    const PIN_COUNT: u16 = 256;
    const FEATURES: FeatureSet = FeatureSet::blink_mvp();

    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        if self.pins.len() >= MAX_INPUTS {
            return Err(HalError::ResourceBusy);
        }
        let token = self.next_token;
        // Tokens are never 0 and wrap; a wrapped token still open is skipped.
        loop {
            self.next_token = self.next_token.wrapping_add(1).max(1);
            if !self.pins.contains_key(&self.next_token) {
                break;
            }
        }
        self.pins.insert(token, (pin, mode));
        self.record(SimEvent::GpioOpen { pin, mode });
        Ok(token)
    }

    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        let (pin, _mode) = self.pin(token)?;
        self.record(SimEvent::GpioWrite {
            pin,
            high: level == Level::High,
        });
        Ok(())
    }

    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        let (pin, mode) = self.pin(token)?;
        let floating = mode == GpioMode::InputPullup;
        let high = self.inputs.get(&pin).copied().unwrap_or(floating);
        self.record(SimEvent::GpioRead { pin, high });
        Ok(if high { Level::High } else { Level::Low })
    }

    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        // Closing what was never opened succeeds (BVM22's release contract).
        if let Some((pin, _mode)) = self.pins.remove(&token) {
            self.record(SimEvent::GpioClose { pin });
        }
        Ok(())
    }

    // The rest of the release contract. GPIO is all this HAL drives, so
    // there is never anything else to let go of, and no bus takes a pin.
    fn pwm_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }

    fn dac_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }

    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }

    fn i2c_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }

    fn spi_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }

    fn uart_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }

    fn can_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }

    fn bus_lines(&self, _kind: BusKind, _bus: u16) -> BusLines {
        BusLines::NONE
    }

    fn fault_stop(&mut self) -> bool {
        let mut open: Vec<u32> = self.pins.keys().copied().collect();
        open.sort_unstable();
        for token in open {
            let _ = self.gpio_close(token);
        }
        true
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.now_ms = self.now_ms.wrapping_add(duration_ms as u32);
        self.record(SimEvent::SleepMs(duration_ms));
        Ok(())
    }

    fn now_ms(&self) -> u32 {
        self.now_ms
    }
}

// -- the byte stream ----------------------------------------------------------

/// The link: bytes the host sent wait in `input`; the board's replies
/// collect in `output` until the NIF hands them back.
#[derive(Debug, Default)]
pub struct SimStream {
    input: VecDeque<u8>,
    output: Vec<u8>,
}

/// The in-memory stream never fails; reading an empty queue is "no byte
/// yet", which `serve_available` treats as idle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Empty;

impl DeviceByteStream for SimStream {
    type Error = Empty;

    fn read_byte(&mut self) -> Result<u8, Empty> {
        self.input.pop_front().ok_or(Empty)
    }

    fn try_read_byte(&mut self) -> Result<Option<u8>, Empty> {
        Ok(self.input.pop_front())
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), Empty> {
        self.output.extend_from_slice(bytes);
        Ok(())
    }
}

// -- admission ----------------------------------------------------------------

/// The virtual board's policy: no RUN may ask for more than `max_budget`
/// instructions. Everything else is admitted. `admitted` sums the budgets
/// admitted during one `exchange`, which stops serving once it reaches
/// `max_budget`.
struct BudgetCap {
    max_budget: u32,
    admitted: u64,
}

impl DeviceRequestAdmission for BudgetCap {
    type Refusal = u32;

    fn admit_payload(&mut self, _frame: Frame<'_>) -> Result<(), u32> {
        Ok(())
    }

    fn admit_run(&mut self, _frame: Frame<'_>, run: RunRequest) -> Result<(), u32> {
        if run.instruction_budget > self.max_budget {
            Err(run.instruction_budget)
        } else {
            self.admitted = self
                .admitted
                .saturating_add(u64::from(run.instruction_budget));
            Ok(())
        }
    }
}

// -- the board ------------------------------------------------------------------

type Device = BoardVmDevice<'static, SimHal, MAX_PROGRAM_BYTES, MAX_STACK, MAX_HANDLES>;

pub struct SimBoard {
    device: Box<Device>,
    endpoint: Box<DeviceStreamEndpoint<SimStream>>,
    admission: BudgetCap,
}

/// What one call to the board produced, before it becomes a term.
pub struct Outcome {
    pub reply: Vec<u8>,
    pub events: Vec<SimEvent>,
    pub dropped: u64,
    pub refused: Vec<u32>,
    pub stream_errors: u32,
    pub pending: usize,
}

impl SimBoard {
    pub fn new(max_budget: u32, max_events: usize, nonce: u32) -> Self {
        let mut device = Box::new(BoardVmDevice::new(
            DeviceDescriptor::blink_mvp(BOARD_ID, nonce),
            SimHal::new(max_events),
        ));
        device.set_board_nonce(nonce);
        Self {
            device,
            endpoint: Box::new(DeviceStreamEndpoint::new(SimStream::default())),
            admission: BudgetCap {
                max_budget,
                admitted: 0,
            },
        }
    }

    /// Set the level `gpio_read` reports for `pin`.
    pub fn set_input(&mut self, pin: u16, high: bool) -> Result<(), HalError> {
        self.device.hal_mut().set_input(pin, high)
    }

    /// Queue `bytes` and serve whatever complete frames are now available.
    pub fn exchange(&mut self, bytes: &[u8]) -> Result<Outcome, &'static str> {
        let queued = self.endpoint.inner().input.len();
        if queued.saturating_add(bytes.len()) > MAX_QUEUED_BYTES {
            return Err("input_overflow");
        }
        self.endpoint
            .inner_mut()
            .input
            .extend(bytes.iter().copied());

        let mut refused = Vec::new();
        let mut stream_errors = 0u32;
        let mut frames = 0;
        self.admission.admitted = 0;
        // Each pass consumes at least one byte or serves a frame, so the
        // loop ends; the frame cap and the admitted-budget cap bound the work
        // it can buy (each admitted RUN is at most max_budget, so a call runs
        // fewer than 2 * max_budget instructions, plus at most one per
        // frame from background slices, which the device clamps to at least
        // one instruction). The floor of 1 keeps a zero-budget board
        // serving: its foreground RUNs execute nothing.
        let call_cap = u64::from(self.admission.max_budget).max(1);
        while frames < MAX_FRAMES_PER_CALL
            && self.admission.admitted < call_cap
            && !self.endpoint.inner().input.is_empty()
        {
            match self
                .endpoint
                .serve_available_with_admission(&mut self.device, &mut self.admission)
            {
                Ok(DeviceStreamPoll::Served(_)) => frames += 1,
                Ok(DeviceStreamPoll::Idle) => {}
                Err(DeviceStreamAdmissionError::Refused(budget)) => {
                    frames += 1;
                    refused.push(budget);
                }
                // A frame the endpoint could not parse is consumed without a
                // reply, as on a board; the count lets tests see it happened.
                Err(DeviceStreamAdmissionError::Stream(_)) => {
                    frames += 1;
                    stream_errors = stream_errors.saturating_add(1);
                }
            }
        }
        let reply = std::mem::take(&mut self.endpoint.inner_mut().output);
        let (events, dropped) = self.device.hal_mut().drain();
        Ok(Outcome {
            reply,
            events,
            dropped,
            refused,
            stream_errors,
            pending: self.endpoint.inner().input.len(),
        })
    }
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

pub unsafe fn event_term(env: ErlNifEnv, event: &SimEvent) -> ERL_NIF_TERM {
    let int = |n: i64| make_int(env, n);
    match *event {
        SimEvent::GpioOpen { pin, mode } => make_tuple(
            env,
            &[
                make_atom(env, "gpio_open"),
                int(pin as i64),
                make_atom(env, mode_name(mode)),
            ],
        ),
        SimEvent::GpioWrite { pin, high } => make_tuple(
            env,
            &[
                make_atom(env, "gpio_write"),
                int(pin as i64),
                make_bool(env, high),
            ],
        ),
        SimEvent::GpioRead { pin, high } => make_tuple(
            env,
            &[
                make_atom(env, "gpio_read"),
                int(pin as i64),
                make_bool(env, high),
            ],
        ),
        SimEvent::GpioClose { pin } => {
            make_tuple(env, &[make_atom(env, "gpio_close"), int(pin as i64)])
        }
        SimEvent::SleepMs(ms) => make_tuple(env, &[make_atom(env, "sleep_ms"), int(ms as i64)]),
    }
}

unsafe fn events_term(env: ErlNifEnv, events: &[SimEvent]) -> ERL_NIF_TERM {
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
                make_int(env, outcome.dropped.min(i64::MAX as u64) as i64),
            ),
            ("refused", make_list_of(env, &refused)),
            ("stream_errors", make_int(env, outcome.stream_errors as i64)),
            ("pending", make_int(env, outcome.pending as i64)),
        ],
    )
}

/// The board's options, read from an Elixir map (missing keys take defaults).
pub unsafe fn read_options(env: ErlNifEnv, opts: ERL_NIF_TERM) -> TermResult<(u32, usize, u32)> {
    let budget = match map_option(env, opts, "max_instruction_budget")? {
        Some(term) => get_int_in(env, term, 0, MAX_MAX_BUDGET as i64)? as u32,
        None => DEFAULT_MAX_BUDGET,
    };
    let events = match map_option(env, opts, "max_events")? {
        Some(term) => get_int_in(env, term, 0, MAX_MAX_EVENTS as i64)? as usize,
        None => DEFAULT_MAX_EVENTS,
    };
    let nonce = match map_option(env, opts, "board_nonce")? {
        Some(term) => get_u32(env, term)?,
        None => DEFAULT_NONCE,
    };
    Ok((budget, events, nonce))
}

/// Largest instruction budget one `sim_poll` may give a background run.
pub fn poll_budget_cap(board: &SimBoard) -> u32 {
    board.admission.max_budget
}

/// One background slice. `None` when nothing runs in the background.
pub unsafe fn poll(env: ErlNifEnv, board: &mut SimBoard, budget: u32) -> ERL_NIF_TERM {
    let result = board.device.poll_background(budget);
    let (events, dropped) = board.device.hal_mut().drain();
    let report = match result {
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
    make_atom_map(
        env,
        &[
            ("report", report),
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
pub type SimResource = Mutex<SimBoard>;

pub fn exchange_limit() -> usize {
    MAX_WIRE_BYTES
}
