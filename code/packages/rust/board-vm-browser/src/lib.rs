//! Native PF-047b adapter over the real Board VM client and loopback board.
//!
//! This crate is the native contract slice only. It deliberately contains no
//! browser bindings or WASM imports, so the protocol path can be qualified on
//! a host before the later worker and static-page stages are built.

#![forbid(unsafe_code)]

use board_vm_client::{BoardDescriptorInfo, BoardVmClient, RawFrameTransport, TransportError};
use board_vm_host::DEFAULT_PROGRAM_ID;
use board_vm_ir::{CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_WRITE, CAP_TIME_SLEEP_MS};
use board_vm_loopback::{
    FakeEvent, LoopbackBoard, FAKE_HAL_EVENT_CAPACITY, LOOPBACK_BOARD_ID, LOOPBACK_BOARD_NONCE,
    LOOPBACK_RUNTIME_ID,
};
use board_vm_protocol::{
    decode_frame, Frame, RunStatus, CAP_FLAG_BYTECODE_CALLABLE, CAP_FLAG_PROTOCOL_FEATURE,
    CAP_PROGRAM_RAM_EXEC,
};
use board_vm_runtime::{GpioMode, Level};

/// Stable identifier for the only program this adapter runs.
pub const DEMO_ID: &str = "onboard-led-blink";

/// Limits reported by the loopback board and enforced by this adapter.
pub const MAX_PROGRAM_BYTES: usize = 512;
pub const MAX_STACK_VALUES: usize = 8;
pub const MAX_HANDLES: usize = 8;
pub const MAX_FRAME_PAYLOAD_BYTES: usize = 256;
pub const MAX_ENCODED_FRAME_BYTES: usize = 768;
pub const MAX_INSTRUCTION_BUDGET: u16 = 1_000;
pub const MAX_TRACE_RECORDS: usize = 24;

/// Where a run of the fixed blink module stops for a requested budget.
///
/// The budget means "run at least this many instructions" (BVM03,
/// "Instruction Budget"): the runtime compares it only at check points, so a
/// run goes on to the first one at or past it, and reports the exact count.
/// The module is 3 setup instructions and an 11-instruction lap. Its check
/// points are the returns of the two sleeps, 5 and 10 instructions into a
/// lap, and the backward jump that ends it:
///
/// ```text
///   lap k:   3 + 11k + 5     first sleep returned, LED high
///            3 + 11k + 10    second sleep returned, LED low
///            3 + 11k + 11    jumped back
///
///   8, 13, 14,   19, 24, 25,   30, 35, 36,  ...
/// ```
///
/// | budget  | runs  |
/// |---------|-------|
/// | 1 to 8  | 8     |
/// | 15      | 19    |
/// | 100     | 101   |
/// | 1,000   | 1,003 |
const fn stop_count(budget: u16) -> u32 {
    const SETUP: u32 = 3;
    const LAP: u32 = 11;
    let budget = budget as u32;
    // The lap in which instruction number `budget` falls, and how far in (1
    // to 11). Budgets within the setup stop where budget 4 does.
    let into_loop = if budget > SETUP { budget - SETUP } else { 1 };
    let lap = (into_loop - 1) / LAP;
    let phase = into_loop - lap * LAP;
    let stop = match phase {
        1..=5 => 5,
        6..=10 => 10,
        _ => LAP,
    };
    SETUP + lap * LAP + stop
}

/// One HAL event an instruction executed at most, and the closes STOP adds.
const MAX_INTERNAL_EVENTS: usize = stop_count(MAX_INSTRUCTION_BUDGET) as usize + MAX_HANDLES;
const HOST_NONCE: u32 = 0xB04D_047B;

type BrowserClient = BoardVmClient<BrowserTransport, 256, 768, 768>;

/// Fixed error vocabulary exposed by the native adapter.
///
/// Errors intentionally contain no copied path, module, HAL, or remote text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoError {
    InvalidInstructionBudget,
    ClientFailure,
    DescriptorMismatch,
    RunFailed,
    CleanupFailed,
    CleanupPending,
    UnknownHandleToken,
    HandleTableFull,
    TraceLimit,
    VirtualTimeOverflow,
}

/// GPIO/time events normalized from the real `FakeHal` event log.
///
/// Tokens remain private implementation details; writes and closes are
/// associated with the pin observed in the corresponding GPIO-open event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoEvent {
    GpioOpen { pin: u16, mode: GpioMode },
    GpioWrite { pin: u16, level: Level },
    GpioRead { pin: u16 },
    GpioClose { pin: u16 },
    SleepMs(u16),
}

/// One completed fixed blink run and its verified STOP cleanup result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoReport {
    pub demo_id: &'static str,
    pub run_status: RunStatus,
    pub instructions_executed: u32,
    pub virtual_elapsed_delta_ms: u32,
    pub stop_status: RunStatus,
    pub stop_open_handles: u8,
    pub gpio_close_events: u8,
    pub events: Vec<DemoEvent>,
    pub omitted_event_count: usize,
}

#[derive(Debug, Clone, Copy)]
struct TokenPin {
    token: u32,
    pin: u16,
    close_observed: bool,
}

/// A fixed-size mapping: the demo accepts no arbitrary program or HAL handle.
#[derive(Debug, Clone, Copy)]
struct TokenPins {
    entries: [Option<TokenPin>; MAX_HANDLES],
}

impl TokenPins {
    const fn new() -> Self {
        Self {
            entries: [None; MAX_HANDLES],
        }
    }

    fn find_pin(&self, token: u32) -> Option<u16> {
        self.entries
            .iter()
            .flatten()
            .find(|entry| entry.token == token)
            .map(|entry| entry.pin)
    }

    fn insert(&mut self, token: u32, pin: u16) -> Result<(), DemoError> {
        if self.find_pin(token).is_some() {
            return Err(DemoError::UnknownHandleToken);
        }
        let slot = self
            .entries
            .iter_mut()
            .find(|entry| entry.is_none())
            .ok_or(DemoError::HandleTableFull)?;
        *slot = Some(TokenPin {
            token,
            pin,
            close_observed: false,
        });
        Ok(())
    }

    fn mark_close_attempt(&mut self, token: u32) -> Result<u16, DemoError> {
        let entry = self
            .entries
            .iter_mut()
            .find_map(|entry| entry.as_mut().filter(|entry| entry.token == token))
            .ok_or(DemoError::UnknownHandleToken)?;
        entry.close_observed = true;
        Ok(entry.pin)
    }

    fn confirm_close_attempts(&mut self) -> usize {
        let mut confirmed = 0;
        for slot in &mut self.entries {
            if slot.is_some_and(|entry| entry.close_observed) {
                *slot = None;
                confirmed += 1;
            }
        }
        confirmed
    }

    fn live_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.is_some()).count()
    }

    fn is_empty(&self) -> bool {
        self.live_count() == 0
    }
}

/// Bounded output accumulator; it never clones the HAL's `Vec<FakeEvent>`.
#[derive(Debug)]
struct TraceAccumulator {
    events: Vec<DemoEvent>,
    total_events: usize,
    gpio_close_events: u8,
    overflowed: bool,
}

impl TraceAccumulator {
    fn new() -> Self {
        Self {
            events: Vec::with_capacity(MAX_TRACE_RECORDS),
            total_events: 0,
            gpio_close_events: 0,
            overflowed: false,
        }
    }

    fn observe(&mut self, event: FakeEvent, token_pins: &mut TokenPins) -> Result<(), DemoError> {
        self.total_events = self
            .total_events
            .checked_add(1)
            .ok_or(DemoError::TraceLimit)?;
        if self.total_events > MAX_INTERNAL_EVENTS {
            self.overflowed = true;
        }

        let normalized = match event {
            FakeEvent::GpioOpen { pin, mode, token } => {
                token_pins.insert(token, pin)?;
                DemoEvent::GpioOpen { pin, mode }
            }
            FakeEvent::GpioWrite { token, level } => DemoEvent::GpioWrite {
                pin: token_pins
                    .find_pin(token)
                    .ok_or(DemoError::UnknownHandleToken)?,
                level,
            },
            FakeEvent::GpioRead { token } => DemoEvent::GpioRead {
                pin: token_pins
                    .find_pin(token)
                    .ok_or(DemoError::UnknownHandleToken)?,
            },
            FakeEvent::GpioClose { token } => {
                self.gpio_close_events = self
                    .gpio_close_events
                    .checked_add(1)
                    .ok_or(DemoError::TraceLimit)?;
                DemoEvent::GpioClose {
                    pin: token_pins.mark_close_attempt(token)?,
                }
            }
            FakeEvent::SleepMs(duration_ms) => DemoEvent::SleepMs(duration_ms),
        };

        if self.events.len() < MAX_TRACE_RECORDS {
            self.events.push(normalized);
        }
        Ok(())
    }

    fn omitted_event_count(&self) -> usize {
        self.total_events.saturating_sub(self.events.len())
    }

    fn add_dropped_events(&mut self, count: u64) -> Result<(), DemoError> {
        let count = usize::try_from(count).map_err(|_| DemoError::TraceLimit)?;
        self.total_events = self
            .total_events
            .checked_add(count)
            .ok_or(DemoError::TraceLimit)?;
        Ok(())
    }

    fn finish(self) -> Result<Self, DemoError> {
        if self.overflowed {
            Err(DemoError::TraceLimit)
        } else {
            Ok(self)
        }
    }
}

/// The transport is private: callers cannot inject frames or choose another
/// board. The public API only sends frames generated by `BoardVmClient`.
struct BrowserTransport {
    board: LoopbackBoard<MAX_PROGRAM_BYTES, MAX_STACK_VALUES, MAX_HANDLES>,
    payload: [u8; MAX_FRAME_PAYLOAD_BYTES],
    #[cfg(test)]
    fail_next_stop: bool,
    #[cfg(test)]
    lose_next_stop_reply: bool,
    #[cfg(test)]
    corrupt_next_response: bool,
    #[cfg(test)]
    overreport_next_response: bool,
    #[cfg(test)]
    dispatched_frames: usize,
}

impl BrowserTransport {
    fn new() -> Self {
        Self {
            board: LoopbackBoard::new(),
            payload: [0; MAX_FRAME_PAYLOAD_BYTES],
            #[cfg(test)]
            fail_next_stop: false,
            #[cfg(test)]
            lose_next_stop_reply: false,
            #[cfg(test)]
            corrupt_next_response: false,
            #[cfg(test)]
            overreport_next_response: false,
            #[cfg(test)]
            dispatched_frames: 0,
        }
    }

    fn now_ms(&self) -> u32 {
        self.board.fake_hal().now_ms()
    }

    fn events(&self) -> &[FakeEvent] {
        self.board.fake_hal().events()
    }

    fn clear_events(&mut self) {
        self.board.fake_hal_mut().clear_events();
    }

    fn observer_snapshot(&self) -> (bool, u64) {
        let hal = self.board.fake_hal();
        (hal.observer_overflowed(), hal.dropped_event_count())
    }

    fn reset_observer(&mut self) {
        self.board.fake_hal_mut().reset_event_observer();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FrameBoundsError {
    EncodedFrameTooLarge,
    PayloadTooLarge,
    Malformed,
}

fn validate_encoded_frame(raw: &[u8]) -> Result<Frame<'_>, FrameBoundsError> {
    if raw.len() > MAX_ENCODED_FRAME_BYTES {
        return Err(FrameBoundsError::EncodedFrameTooLarge);
    }
    let frame = decode_frame(raw).map_err(|_| FrameBoundsError::Malformed)?;
    if frame.payload.len() > MAX_FRAME_PAYLOAD_BYTES {
        return Err(FrameBoundsError::PayloadTooLarge);
    }
    Ok(frame)
}

impl RawFrameTransport for BrowserTransport {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let _frame = validate_encoded_frame(request).map_err(|_| TransportError::Io)?;
        #[cfg(test)]
        if _frame.message_type == board_vm_protocol::MessageType::STOP && self.fail_next_stop {
            self.fail_next_stop = false;
            return Err(TransportError::Io);
        }

        // The client is instantiated with an exact 768-byte response buffer.
        // Reject a smaller caller buffer before dispatch, so a command cannot
        // mutate the board and then fail only because its reply did not fit.
        if response_out.len() < MAX_ENCODED_FRAME_BYTES {
            return Err(TransportError::ResponseTooLarge);
        }
        let response_out = &mut response_out[..MAX_ENCODED_FRAME_BYTES];
        #[cfg(test)]
        {
            self.dispatched_frames = self.dispatched_frames.saturating_add(1);
        }
        let response_len = self
            .board
            .handle_raw_frame(request, &mut self.payload, response_out)
            .map_err(|_| TransportError::Io)?;

        #[cfg(test)]
        let response_len = {
            if _frame.message_type == board_vm_protocol::MessageType::STOP
                && self.lose_next_stop_reply
            {
                self.lose_next_stop_reply = false;
                return Err(TransportError::Io);
            }
            if self.corrupt_next_response {
                self.corrupt_next_response = false;
                response_out[..2].copy_from_slice(&[1, 0]);
                2
            } else if self.overreport_next_response {
                self.overreport_next_response = false;
                MAX_ENCODED_FRAME_BYTES + 1
            } else {
                response_len
            }
        };
        let response = response_out
            .get(..response_len)
            .ok_or(TransportError::ResponseTooLarge)?;
        match validate_encoded_frame(response) {
            Ok(_) => {}
            Err(FrameBoundsError::Malformed) => return Err(TransportError::Io),
            Err(FrameBoundsError::EncodedFrameTooLarge | FrameBoundsError::PayloadTooLarge) => {
                return Err(TransportError::ResponseTooLarge);
            }
        }
        Ok(response_len)
    }
}

/// In-process Board VM session using only the canonical onboard blink program.
pub struct BrowserBoard {
    client: BrowserClient,
    token_pins: TokenPins,
    cleanup_pending: bool,
    #[cfg(test)]
    observed_open_tokens: Vec<u32>,
}

impl BrowserBoard {
    /// Create a real loopback board and verify its HELLO/CAPS descriptor.
    pub fn new() -> Result<Self, DemoError> {
        let mut client = BrowserClient::new(BrowserTransport::new());
        let hello = client
            .hello(HOST_NONCE)
            .map_err(|_| DemoError::ClientFailure)?;
        if hello.selected_version != 1
            || hello.host_nonce != HOST_NONCE
            || hello.board_nonce != LOOPBACK_BOARD_NONCE
            || hello.board_name != LOOPBACK_BOARD_ID
            || hello.runtime_name != LOOPBACK_RUNTIME_ID
            || hello.max_frame_payload as usize != MAX_FRAME_PAYLOAD_BYTES
        {
            return Err(DemoError::DescriptorMismatch);
        }

        let descriptor = client.query_caps().map_err(|_| DemoError::ClientFailure)?;
        if !descriptor_matches(&descriptor) {
            return Err(DemoError::DescriptorMismatch);
        }

        Ok(Self {
            client,
            token_pins: TokenPins::new(),
            cleanup_pending: false,
            #[cfg(test)]
            observed_open_tokens: Vec::new(),
        })
    }

    /// Upload, run, and stop the one fixed onboard blink program.
    ///
    /// The `u16` surface is checked before conversion to the client's `u32`
    /// fuel parameter. Even when RUN fails, STOP is attempted. A successful
    /// report is returned only after STOP status and close-custody evidence
    /// are reconciled; otherwise the session remains available for reset.
    pub fn run_blink(&mut self, instruction_budget: u16) -> Result<DemoReport, DemoError> {
        if !(1..=MAX_INSTRUCTION_BUDGET).contains(&instruction_budget) {
            return Err(DemoError::InvalidInstructionBudget);
        }
        if self.cleanup_pending || !self.token_pins.is_empty() {
            return Err(DemoError::CleanupPending);
        }

        let before_ms = self.client.transport().now_ms();
        let run_result = self
            .client
            .blink_onboard_led(DEFAULT_PROGRAM_ID, u32::from(instruction_budget));
        let after_ms = self.client.transport().now_ms();
        let elapsed_delta_ms = after_ms.checked_sub(before_ms);

        let mut trace = TraceAccumulator::new();
        let run_trace_error = self
            .capture_events(&mut trace, Some(instruction_budget), true)
            .err();
        let stop_result = self.stop_and_capture(&mut trace);

        // Cleanup failure takes precedence because the caller must know that
        // the simulated session still owns an open HAL resource.
        let stop = stop_result?;
        let run = match run_result {
            Ok(report) => report,
            Err(_) => return Err(DemoError::RunFailed),
        };
        if let Some(error) = run_trace_error {
            return Err(error);
        }
        let trace = trace.finish()?;
        if run.status != RunStatus::Running
            || run.program_id != DEFAULT_PROGRAM_ID
            || run.instructions_executed != stop_count(instruction_budget)
            // Every run gets past GPIO open, so it always holds the pin.
            || run.open_handles != 1
            || stop.status != RunStatus::Stopped
            || stop.open_handles != 0
            || !self.token_pins.is_empty()
            || trace.gpio_close_events != 1
        {
            return Err(DemoError::RunFailed);
        }
        let virtual_elapsed_delta_ms = elapsed_delta_ms.ok_or(DemoError::VirtualTimeOverflow)?;

        Ok(DemoReport {
            demo_id: DEMO_ID,
            run_status: run.status,
            instructions_executed: run.instructions_executed,
            virtual_elapsed_delta_ms,
            stop_status: stop.status,
            stop_open_handles: stop.open_handles,
            gpio_close_events: trace.gpio_close_events,
            omitted_event_count: trace.omitted_event_count(),
            events: trace.events,
        })
    }

    /// Stop and verify this session before replacing it with a fresh board.
    ///
    /// If STOP or close-custody reconciliation fails, `self` is retained so
    /// the caller can retry cleanup; it is never replaced by an unverified
    /// session.
    pub fn reset(&mut self) -> Result<(), DemoError> {
        let expected_closes = self.token_pins.live_count();
        let mut trace = TraceAccumulator::new();
        let stop = self.stop_and_capture(&mut trace)?;
        let trace = trace.finish()?;
        if trace.gpio_close_events as usize != expected_closes
            || stop.status != RunStatus::Stopped
            || stop.open_handles != 0
            || !self.token_pins.is_empty()
        {
            return Err(DemoError::CleanupFailed);
        }

        let fresh = Self::new()?;
        *self = fresh;
        Ok(())
    }

    fn capture_events(
        &mut self,
        trace: &mut TraceAccumulator,
        run_budget: Option<u16>,
        reset_after: bool,
    ) -> Result<(), DemoError> {
        let BrowserBoard {
            client,
            token_pins,
            #[cfg(test)]
            observed_open_tokens,
            ..
        } = self;
        let (overflowed, dropped) = client.transport().observer_snapshot();
        let profile_valid = match run_budget {
            None => !overflowed && dropped == 0,
            Some(budget) => valid_run_observer_snapshot(
                budget,
                client.transport().events(),
                overflowed,
                dropped,
            ),
        };
        let mut first_error = None;
        for event in client.transport().events().iter().copied() {
            #[cfg(test)]
            if let FakeEvent::GpioOpen { token, .. } = event {
                observed_open_tokens.push(token);
            }
            if let Err(error) = trace.observe(event, token_pins) {
                first_error.get_or_insert(error);
            }
        }
        let dropped_result = trace.add_dropped_events(dropped);
        if reset_after {
            client.transport_mut().reset_observer();
        } else {
            client.transport_mut().clear_events();
        }
        dropped_result?;
        if !profile_valid {
            return Err(DemoError::TraceLimit);
        }
        first_error.map_or(Ok(()), Err)
    }

    fn stop_and_capture(
        &mut self,
        trace: &mut TraceAccumulator,
    ) -> Result<board_vm_client::RunReportInfo, DemoError> {
        self.cleanup_pending = true;
        let stop_result = self.client.stop();
        let trace_result = self.capture_events(trace, None, false);
        let stop = stop_result.map_err(|_| DemoError::CleanupFailed)?;
        if trace_result.is_err() || stop.status != RunStatus::Stopped || stop.open_handles != 0 {
            return Err(DemoError::CleanupFailed);
        }
        let confirmed_closes = self.token_pins.confirm_close_attempts();
        trace.gpio_close_events =
            u8::try_from(confirmed_closes).map_err(|_| DemoError::TraceLimit)?;
        if !self.token_pins.is_empty() {
            return Err(DemoError::CleanupFailed);
        }
        self.cleanup_pending = false;
        Ok(stop)
    }
}

fn valid_run_observer_snapshot(
    budget: u16,
    events: &[FakeEvent],
    overflowed: bool,
    dropped: u64,
) -> bool {
    let retained = events.len();
    // At most one event an executed instruction.
    let executed = stop_count(budget);
    let within_budget =
        executed as usize >= retained && dropped <= u64::from(executed) - retained as u64;
    let loss_flags_match = overflowed == (dropped != 0);
    let bounded_prefix = dropped == 0 || retained == FAKE_HAL_EVENT_CAPACITY;
    let fixed_run_shape = match events {
        [FakeEvent::GpioOpen { pin, mode, token }, tail @ ..]
            if *pin == 13 && *mode == GpioMode::Output =>
        {
            tail.iter().all(|event| match event {
                FakeEvent::GpioWrite {
                    token: event_token, ..
                } => event_token == token,
                FakeEvent::SleepMs(250) => true,
                _ => false,
            })
        }
        _ => false,
    };
    within_budget && loss_flags_match && bounded_prefix && fixed_run_shape
}

fn descriptor_matches(descriptor: &BoardDescriptorInfo) -> bool {
    let required_capabilities = [
        (CAP_GPIO_OPEN, "gpio.open", CAP_FLAG_BYTECODE_CALLABLE),
        (CAP_GPIO_WRITE, "gpio.write", CAP_FLAG_BYTECODE_CALLABLE),
        (CAP_GPIO_CLOSE, "gpio.close", CAP_FLAG_BYTECODE_CALLABLE),
        (
            CAP_TIME_SLEEP_MS,
            "time.sleep_ms",
            CAP_FLAG_BYTECODE_CALLABLE,
        ),
        (
            CAP_PROGRAM_RAM_EXEC,
            "program.ram_exec",
            CAP_FLAG_PROTOCOL_FEATURE,
        ),
    ];
    descriptor.board_id == LOOPBACK_BOARD_ID
        && descriptor.runtime_id == LOOPBACK_RUNTIME_ID
        && descriptor.max_program_bytes as usize == MAX_PROGRAM_BYTES
        && descriptor.max_stack_values as usize == MAX_STACK_VALUES
        && descriptor.max_handles as usize == MAX_HANDLES
        && !descriptor.supports_store_program
        && required_capabilities.iter().all(|(id, name, flags)| {
            descriptor.capabilities.iter().any(|capability| {
                capability.id == *id
                    && capability.name == *name
                    && capability.version == 1
                    && capability.flags == *flags
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use board_vm_protocol::{encode_frame, MessageType};
    use board_vm_runtime::BoardHal;

    const ORACLE_MAX_BUDGET: u16 = 1_000;
    const ORACLE_TRACE_PREFIX: usize = 24;

    /// A small independent model of the fixed bytecode's instruction phases.
    /// It derives output from the documented eleven-step loop, never from
    /// FakeHal events or runtime reports.
    /// The first check point at or past `budget`, found by walking the laps:
    /// independent of the adapter's arithmetic.
    fn oracle_stop_count(budget: u16) -> usize {
        (0..)
            .flat_map(|lap| [5, 10, 11].map(|at| 3 + 11 * lap + at))
            .find(|&stop| stop >= usize::from(budget))
            .expect("the laps go on")
    }

    fn expected_events(budget: u16) -> (Vec<DemoEvent>, u32) {
        let mut events = Vec::new();
        let mut sleep_total_ms = 0;

        events.push(DemoEvent::GpioOpen {
            pin: 13,
            mode: GpioMode::Output,
        });
        for phase in 0..oracle_stop_count(budget) - 3 {
            match phase % 11 {
                2 => events.push(DemoEvent::GpioWrite {
                    pin: 13,
                    level: Level::High,
                }),
                4 => {
                    events.push(DemoEvent::SleepMs(250));
                    sleep_total_ms += 250;
                }
                7 => events.push(DemoEvent::GpioWrite {
                    pin: 13,
                    level: Level::Low,
                }),
                9 => {
                    events.push(DemoEvent::SleepMs(250));
                    sleep_total_ms += 250;
                }
                _ => {}
            }
        }
        events.push(DemoEvent::GpioClose { pin: 13 });
        (events, sleep_total_ms)
    }

    fn encode_test_frame(
        message_type: MessageType,
        request_id: u16,
        payload: &[u8],
        out: &mut [u8],
    ) -> usize {
        encode_frame(
            &Frame {
                flags: 0,
                message_type,
                request_id,
                payload,
            },
            out,
        )
        .expect("test frame fits")
    }

    #[test]
    fn run_observer_profile_rejects_loss_and_shape_mismatches() {
        let open = FakeEvent::GpioOpen {
            pin: 13,
            mode: GpioMode::Output,
            token: 7,
        };
        // Every run opens the pin before its first check point.
        assert!(!valid_run_observer_snapshot(2, &[], false, 0));
        assert!(valid_run_observer_snapshot(3, &[open], false, 0));
        // Budget 1 runs 8 instructions, so at most 8 events.
        let mut at_bound = vec![open];
        at_bound.extend((0..7).map(|_| FakeEvent::SleepMs(250)));
        assert!(valid_run_observer_snapshot(1, &at_bound, false, 0));
        at_bound.push(FakeEvent::SleepMs(250));
        assert!(!valid_run_observer_snapshot(1, &at_bound, false, 0));
        assert!(!valid_run_observer_snapshot(3, &[], false, 0));
        assert!(!valid_run_observer_snapshot(3, &[open], true, 0));
        let mut full_prefix = vec![open];
        full_prefix.extend((0..127).map(|_| FakeEvent::SleepMs(250)));
        assert!(!valid_run_observer_snapshot(129, &full_prefix, false, 1));
        assert!(!valid_run_observer_snapshot(129, &full_prefix, true, 0));
        assert!(!valid_run_observer_snapshot(
            3,
            &[open, FakeEvent::GpioClose { token: 7 }],
            false,
            0
        ));
        assert!(!valid_run_observer_snapshot(
            3,
            &[
                open,
                FakeEvent::GpioWrite {
                    token: 8,
                    level: Level::High,
                },
            ],
            false,
            0
        ));
    }

    #[test]
    fn descriptor_guard_pins_capability_ids_versions_and_flags() {
        let mut client = BrowserClient::new(BrowserTransport::new());
        client.hello(HOST_NONCE).unwrap();
        let descriptor = client.query_caps().unwrap();
        assert!(descriptor_matches(&descriptor));

        let mut wrong_id = descriptor.clone();
        wrong_id
            .capabilities
            .iter_mut()
            .find(|capability| capability.name == "gpio.open")
            .unwrap()
            .id ^= 1;
        assert!(!descriptor_matches(&wrong_id));

        let mut wrong_version = descriptor.clone();
        wrong_version
            .capabilities
            .iter_mut()
            .find(|capability| capability.name == "gpio.open")
            .unwrap()
            .version += 1;
        assert!(!descriptor_matches(&wrong_version));

        let mut wrong_flags = descriptor;
        wrong_flags
            .capabilities
            .iter_mut()
            .find(|capability| capability.name == "gpio.open")
            .unwrap()
            .flags ^= CAP_FLAG_PROTOCOL_FEATURE;
        assert!(!descriptor_matches(&wrong_flags));
    }

    #[test]
    fn runs_the_real_loopback_blink_and_reports_real_stop_close() {
        let mut board = BrowserBoard::new().unwrap();
        let report = board.run_blink(100).unwrap();
        let (expected, sleep_ms) = expected_events(100);
        assert_eq!(MAX_INSTRUCTION_BUDGET, ORACLE_MAX_BUDGET);
        assert_eq!(MAX_TRACE_RECORDS, ORACLE_TRACE_PREFIX);
        assert_eq!(report.demo_id, DEMO_ID);
        assert_eq!(report.run_status, RunStatus::Running);
        assert_eq!(report.instructions_executed, 101);
        assert_eq!(report.virtual_elapsed_delta_ms, sleep_ms);
        assert_eq!(report.stop_status, RunStatus::Stopped);
        assert_eq!(report.stop_open_handles, 0);
        assert_eq!(report.gpio_close_events, 1);
        assert_eq!(
            report.events,
            expected[..expected.len().min(ORACLE_TRACE_PREFIX)]
        );
        assert_eq!(
            report.omitted_event_count,
            expected.len() - ORACLE_TRACE_PREFIX
        );
    }

    #[test]
    fn every_allowed_budget_matches_the_independent_phase_time_and_close_oracle() {
        assert_eq!(MAX_INSTRUCTION_BUDGET, ORACLE_MAX_BUDGET);
        assert_eq!(MAX_TRACE_RECORDS, ORACLE_TRACE_PREFIX);
        for budget in 1..=1_000 {
            let mut board = BrowserBoard::new().unwrap();
            let report = board.run_blink(budget).unwrap();
            let (expected, sleep_ms) = expected_events(budget);
            let shown = expected.len().min(ORACLE_TRACE_PREFIX);
            assert_eq!(report.demo_id, DEMO_ID, "budget={budget}");
            assert_eq!(report.run_status, RunStatus::Running, "budget={budget}");
            assert_eq!(
                report.instructions_executed as usize,
                oracle_stop_count(budget),
                "budget={budget}"
            );
            assert_eq!(report.virtual_elapsed_delta_ms, sleep_ms, "budget={budget}");
            assert_eq!(report.stop_status, RunStatus::Stopped, "budget={budget}");
            assert_eq!(report.stop_open_handles, 0, "budget={budget}");
            assert_eq!(report.gpio_close_events, 1, "budget={budget}");
            assert_eq!(report.events, expected[..shown], "budget={budget}");
            assert_eq!(report.omitted_event_count, expected.len() - shown);
            assert!(report.events.len() <= ORACLE_TRACE_PREFIX);
        }
    }

    #[test]
    fn bounded_observer_boundaries_preserve_counts_and_real_stop_close() {
        for budget in [352, 353, 354, 1_000] {
            let mut board = BrowserBoard::new().unwrap();
            let report = board.run_blink(budget).unwrap();
            let (expected, _) = expected_events(budget);
            assert_eq!(report.stop_status, RunStatus::Stopped);
            assert_eq!(report.stop_open_handles, 0);
            assert_eq!(report.gpio_close_events, 1);
            assert_eq!(report.events, expected[..ORACLE_TRACE_PREFIX]);
            assert_eq!(
                report.omitted_event_count,
                expected.len() - ORACLE_TRACE_PREFIX
            );
        }
    }

    #[test]
    fn repeated_runs_use_new_tokens_and_report_per_run_time_deltas() {
        let mut board = BrowserBoard::new().unwrap();
        let first = board.run_blink(100).unwrap();
        let second = board.run_blink(100).unwrap();
        let (expected, sleep_ms) = expected_events(100);
        assert_eq!(first.events, expected[..ORACLE_TRACE_PREFIX]);
        assert_eq!(second.events, expected[..ORACLE_TRACE_PREFIX]);
        assert_eq!(first.virtual_elapsed_delta_ms, sleep_ms);
        assert_eq!(second.virtual_elapsed_delta_ms, sleep_ms);
        assert_eq!(second.gpio_close_events, 1);
        assert_eq!(board.observed_open_tokens, [1, 2]);
    }

    #[test]
    fn reset_recreates_the_real_board_only_after_cleanup() {
        let mut board = BrowserBoard::new().unwrap();
        board.run_blink(3).unwrap();
        board.reset().unwrap();
        let report = board.run_blink(3).unwrap();
        assert_eq!(report.virtual_elapsed_delta_ms, 250);
        assert_eq!(
            report.events[0],
            DemoEvent::GpioOpen {
                pin: 13,
                mode: GpioMode::Output
            }
        );
        assert_eq!(report.events[3], DemoEvent::GpioClose { pin: 13 });
        assert_eq!(report.gpio_close_events, 1);
    }

    #[test]
    fn failed_stop_keeps_the_live_session_for_a_real_cleanup_retry() {
        let mut board = BrowserBoard::new().unwrap();
        board.client.transport_mut().fail_next_stop = true;
        assert_eq!(board.run_blink(3), Err(DemoError::CleanupFailed));
        assert_eq!(board.token_pins.live_count(), 1);
        assert!(!board.token_pins.entries[0].unwrap().close_observed);
        assert!(board.cleanup_pending);
        board.reset().unwrap();
        assert!(board.token_pins.is_empty());
        assert!(!board.cleanup_pending);
    }

    fn set_clock_to_wrapping_boundary(board: &mut BrowserBoard) {
        for _ in 0..65_537 {
            board
                .client
                .transport_mut()
                .board
                .fake_hal_mut()
                .sleep_ms(u16::MAX)
                .unwrap();
        }
        board.client.transport_mut().reset_observer();
        assert_eq!(board.client.transport().now_ms(), u32::MAX);
    }

    #[test]
    fn virtual_clock_wrap_reports_error_only_after_real_stop_close_and_recovery() {
        let mut board = BrowserBoard::new().unwrap();
        set_clock_to_wrapping_boundary(&mut board);
        assert_eq!(board.run_blink(11), Err(DemoError::VirtualTimeOverflow));
        assert!(board.token_pins.is_empty());
        assert!(!board.cleanup_pending);
        assert_eq!(board.observed_open_tokens, [1]);
        assert_eq!(board.run_blink(1).unwrap().virtual_elapsed_delta_ms, 250);
    }

    #[test]
    fn cleanup_error_takes_priority_when_clock_wraps_and_stop_fails() {
        let mut board = BrowserBoard::new().unwrap();
        set_clock_to_wrapping_boundary(&mut board);
        board.client.transport_mut().fail_next_stop = true;
        assert_eq!(board.run_blink(11), Err(DemoError::CleanupFailed));
        assert!(board.cleanup_pending);
        assert_eq!(board.token_pins.live_count(), 1);
        assert_eq!(board.run_blink(1), Err(DemoError::CleanupPending));
        board.reset().unwrap();
        assert!(board.token_pins.is_empty());
        assert!(!board.cleanup_pending);
    }

    // Every run holds the pin, so a session with no token to reconcile is one
    // that has not run: `reset` stops it the same way.
    #[test]
    fn lost_stop_reply_quarantines_even_when_the_session_holds_no_handles() {
        let mut board = BrowserBoard::new().unwrap();
        let before = board.client.transport().dispatched_frames;
        board.client.transport_mut().lose_next_stop_reply = true;
        assert_eq!(board.reset(), Err(DemoError::CleanupFailed));
        assert!(board.token_pins.is_empty());
        assert!(board.cleanup_pending);
        let after_failure = board.client.transport().dispatched_frames;
        assert!(after_failure > before);
        assert_eq!(board.run_blink(1), Err(DemoError::CleanupPending));
        assert_eq!(board.client.transport().dispatched_frames, after_failure);
        board.reset().unwrap();
        assert!(!board.cleanup_pending);
        assert!(board.run_blink(1).is_ok());
    }

    #[test]
    fn predispatch_stop_failure_quarantines_a_session_with_no_handles() {
        let mut board = BrowserBoard::new().unwrap();
        board.client.transport_mut().fail_next_stop = true;
        assert_eq!(board.reset(), Err(DemoError::CleanupFailed));
        assert!(board.token_pins.is_empty());
        assert!(board.cleanup_pending);
        assert_eq!(board.run_blink(1), Err(DemoError::CleanupPending));
        board.reset().unwrap();
        assert!(!board.cleanup_pending);
        assert!(board.run_blink(1).is_ok());
    }

    #[test]
    fn lost_stop_reply_retains_close_candidate_until_reset_confirms_it() {
        let mut board = BrowserBoard::new().unwrap();
        board.client.transport_mut().lose_next_stop_reply = true;
        assert_eq!(board.run_blink(3), Err(DemoError::CleanupFailed));
        assert_eq!(board.token_pins.live_count(), 1);
        assert!(board.token_pins.entries[0].unwrap().close_observed);
        assert!(board.cleanup_pending);
        board.reset().unwrap();
        assert!(board.token_pins.is_empty());
        assert!(!board.cleanup_pending);
    }

    #[test]
    fn high_budget_predispatch_stop_failure_recovers_after_hal_loss() {
        let mut board = BrowserBoard::new().unwrap();
        board.client.transport_mut().fail_next_stop = true;
        assert_eq!(board.run_blink(1_000), Err(DemoError::CleanupFailed));
        assert_eq!(board.token_pins.live_count(), 1);
        assert!(board.cleanup_pending);
        board.reset().unwrap();
        assert!(!board.cleanup_pending);
        assert!(board.run_blink(1).is_ok());
    }

    #[test]
    fn high_budget_lost_stop_reply_recovers_after_hal_loss() {
        let mut board = BrowserBoard::new().unwrap();
        board.client.transport_mut().lose_next_stop_reply = true;
        assert_eq!(board.run_blink(1_000), Err(DemoError::CleanupFailed));
        assert_eq!(board.token_pins.live_count(), 1);
        assert!(board.token_pins.entries[0].unwrap().close_observed);
        assert!(board.cleanup_pending);
        board.reset().unwrap();
        assert!(!board.cleanup_pending);
        assert!(board.run_blink(1).is_ok());
    }

    #[test]
    fn invalid_budget_does_not_start_a_protocol_exchange() {
        let mut board = BrowserBoard::new().unwrap();
        let before = board.client.transport().dispatched_frames;
        assert_eq!(board.run_blink(0), Err(DemoError::InvalidInstructionBudget));
        assert_eq!(
            board.run_blink(1_001),
            Err(DemoError::InvalidInstructionBudget)
        );
        assert_eq!(
            board.run_blink(u16::MAX),
            Err(DemoError::InvalidInstructionBudget)
        );
        assert_eq!(board.client.transport().dispatched_frames, before);
        assert_eq!(board.client.transport().events(), &[]);
        assert!(board.run_blink(1).is_ok());
        assert!(board.client.transport().dispatched_frames > before);
    }

    #[test]
    fn failed_reset_keeps_the_existing_board_until_cleanup_retry_succeeds() {
        let mut board = BrowserBoard::new().unwrap();
        board.run_blink(11).unwrap();
        let prior_virtual_time = board.client.transport().now_ms();
        // Budget 11 runs to the second sleep's return.
        assert_eq!(prior_virtual_time, 500);

        board.client.transport_mut().fail_next_stop = true;
        assert_eq!(board.reset(), Err(DemoError::CleanupFailed));
        assert_eq!(board.client.transport().now_ms(), prior_virtual_time);

        board.reset().unwrap();
        assert_eq!(board.client.transport().now_ms(), 0);
    }

    #[test]
    fn transport_rejects_oversized_wire_and_payload_before_loopback_dispatch() {
        let mut transport = BrowserTransport::new();
        let mut response = [0; MAX_ENCODED_FRAME_BYTES];
        let oversized_wire = vec![0; MAX_ENCODED_FRAME_BYTES + 1];
        assert_eq!(
            transport.exchange_raw_frame(&oversized_wire, &mut response),
            Err(TransportError::Io)
        );
        assert_eq!(
            transport.exchange_raw_frame(&[1, 0], &mut response),
            Err(TransportError::Io)
        );

        let oversized_payload = [0u8; MAX_FRAME_PAYLOAD_BYTES + 1];
        let mut encoded = [0; MAX_ENCODED_FRAME_BYTES];
        let encoded_len = encode_test_frame(
            MessageType::PROGRAM_CHUNK,
            1,
            &oversized_payload,
            &mut encoded,
        );
        assert_eq!(
            transport.exchange_raw_frame(&encoded[..encoded_len], &mut response),
            Err(TransportError::Io)
        );
        assert!(transport.board.fake_hal().events().is_empty());
        assert_eq!(transport.dispatched_frames, 0);
    }

    #[test]
    fn exact_payload_limit_reaches_dispatch_but_payload_plus_one_does_not() {
        let mut exact = BrowserTransport::new();
        let mut request = [0; MAX_ENCODED_FRAME_BYTES];
        let mut response = [0; MAX_ENCODED_FRAME_BYTES];
        let exact_payload = [0u8; MAX_FRAME_PAYLOAD_BYTES];
        let exact_len = encode_test_frame(MessageType::PING, 1, &exact_payload, &mut request);
        assert!(exact
            .exchange_raw_frame(&request[..exact_len], &mut response)
            .is_ok());
        assert_eq!(exact.dispatched_frames, 1);

        let mut oversized = BrowserTransport::new();
        let oversized_payload = [0u8; MAX_FRAME_PAYLOAD_BYTES + 1];
        let oversized_len =
            encode_test_frame(MessageType::PING, 1, &oversized_payload, &mut request);
        assert_eq!(
            oversized.exchange_raw_frame(&request[..oversized_len], &mut response),
            Err(TransportError::Io)
        );
        assert_eq!(oversized.dispatched_frames, 0);
    }

    #[test]
    fn transport_rejects_short_response_capacity_before_dispatch() {
        let mut transport = BrowserTransport::new();
        let mut request = [0; 32];
        let request_len = encode_test_frame(MessageType::PING, 1, &[], &mut request);
        let mut short_response = [0; MAX_ENCODED_FRAME_BYTES - 1];
        assert_eq!(
            transport.exchange_raw_frame(&request[..request_len], &mut short_response),
            Err(TransportError::ResponseTooLarge)
        );
        assert!(transport.board.fake_hal().events().is_empty());
        assert_eq!(transport.dispatched_frames, 0);
    }

    #[test]
    fn exact_response_buffer_capacity_accepts_dispatched_reply() {
        let mut transport = BrowserTransport::new();
        let mut request = [0; 32];
        let request_len = encode_test_frame(MessageType::PING, 1, &[], &mut request);
        let mut response = [0; MAX_ENCODED_FRAME_BYTES];
        let response_len = transport
            .exchange_raw_frame(&request[..request_len], &mut response)
            .unwrap();
        assert!(response_len <= MAX_ENCODED_FRAME_BYTES);
        assert!(validate_encoded_frame(&response[..response_len]).is_ok());
        assert_eq!(transport.dispatched_frames, 1);
    }

    #[test]
    fn corrupted_and_overreported_replies_fail_after_real_dispatch() {
        let mut request = [0; 32];
        let request_len = encode_test_frame(MessageType::PING, 1, &[], &mut request);

        let mut corrupt = BrowserTransport::new();
        corrupt.corrupt_next_response = true;
        let mut response = [0; MAX_ENCODED_FRAME_BYTES];
        assert_eq!(
            corrupt.exchange_raw_frame(&request[..request_len], &mut response),
            Err(TransportError::Io)
        );
        assert_eq!(corrupt.dispatched_frames, 1);

        let mut overreported = BrowserTransport::new();
        overreported.overreport_next_response = true;
        assert_eq!(
            overreported.exchange_raw_frame(&request[..request_len], &mut response),
            Err(TransportError::ResponseTooLarge)
        );
        assert_eq!(overreported.dispatched_frames, 1);
    }

    #[test]
    fn response_validator_enforces_encoded_and_decoded_limits() {
        let mut encoded = [0; MAX_ENCODED_FRAME_BYTES + 1];
        let exact_payload = [0u8; MAX_FRAME_PAYLOAD_BYTES];
        let exact_payload_len =
            encode_test_frame(MessageType::CAPS_REPORT, 1, &exact_payload, &mut encoded);
        assert!(validate_encoded_frame(&encoded[..exact_payload_len]).is_ok());

        let payload = [0u8; MAX_FRAME_PAYLOAD_BYTES + 1];
        let encoded_len = encode_test_frame(MessageType::CAPS_REPORT, 1, &payload, &mut encoded);
        assert_eq!(
            validate_encoded_frame(&encoded[..encoded_len]),
            Err(FrameBoundsError::PayloadTooLarge)
        );
        assert_eq!(
            validate_encoded_frame(&vec![0; MAX_ENCODED_FRAME_BYTES]),
            Err(FrameBoundsError::Malformed)
        );
        assert_eq!(
            validate_encoded_frame(&vec![0; MAX_ENCODED_FRAME_BYTES + 1]),
            Err(FrameBoundsError::EncodedFrameTooLarge)
        );
        assert_eq!(
            validate_encoded_frame(&[1, 0]),
            Err(FrameBoundsError::Malformed)
        );
    }
}
// Adversarial snapshot controls for the native browser adapter.
//
// This is an integration fragment for the private `board_vm_browser::tests`
// module.  It is deliberately separate from `src/lib.rs`: the cases below
// inject malformed FakeHal snapshots and are negative controls, never
// positive qualification evidence.  Keep the existing independent 1..=1000
// phase oracle unchanged.

#[cfg(test)]
mod adversarial_snapshot_controls {
    use super::*;
    use board_vm_loopback::FakeEvent;
    use board_vm_runtime::{BoardHal, GpioMode, Level};

    // These controls use only existing private helpers when pasted into the
    // crate's private unit-test module.  They must remain adversarial labels:
    // no injected event is evidence that the real loopback blink emitted it.
    #[test]
    fn missing_open_and_late_open_reject_unknown_write_token() {
        let mut trace = TraceAccumulator::new();
        let mut pins = TokenPins::new();
        assert_eq!(
            trace.observe(
                FakeEvent::GpioWrite {
                    token: 1,
                    level: Level::High,
                },
                &mut pins,
            ),
            Err(DemoError::UnknownHandleToken)
        );

        let mut late_trace = TraceAccumulator::new();
        let mut late_pins = TokenPins::new();
        assert_eq!(
            late_trace.observe(
                FakeEvent::GpioWrite {
                    token: 7,
                    level: Level::Low,
                },
                &mut late_pins,
            ),
            Err(DemoError::UnknownHandleToken)
        );
        assert_eq!(
            late_trace.observe(
                FakeEvent::GpioOpen {
                    pin: 13,
                    mode: GpioMode::Output,
                    token: 7,
                },
                &mut late_pins,
            ),
            Ok(())
        );
    }

    #[test]
    fn wrong_token_close_and_write_cannot_become_cleanup_custody() {
        let mut trace = TraceAccumulator::new();
        let mut pins = TokenPins::new();
        trace
            .observe(
                FakeEvent::GpioOpen {
                    pin: 13,
                    mode: GpioMode::Output,
                    token: 1,
                },
                &mut pins,
            )
            .unwrap();
        assert_eq!(
            trace.observe(
                FakeEvent::GpioWrite {
                    token: 2,
                    level: Level::High,
                },
                &mut pins,
            ),
            Err(DemoError::UnknownHandleToken)
        );
        assert_eq!(
            trace.observe(FakeEvent::GpioClose { token: 2 }, &mut pins),
            Err(DemoError::UnknownHandleToken)
        );
        assert_eq!(pins.live_count(), 1);
        assert!(!pins.entries[0].unwrap().close_observed);
    }

    #[test]
    fn stop_reply_loss_leaves_quarantine_until_reset_retry() {
        let mut board = BrowserBoard::new().unwrap();
        board.client.transport_mut().lose_next_stop_reply = true;
        assert_eq!(board.run_blink(3), Err(DemoError::CleanupFailed));
        assert!(board.cleanup_pending);
        assert_eq!(board.token_pins.live_count(), 1);
        assert!(board.token_pins.entries[0].unwrap().close_observed);
        assert_eq!(board.run_blink(1), Err(DemoError::CleanupPending));
        board.reset().unwrap();
        assert!(!board.cleanup_pending);
        assert!(board.token_pins.is_empty());
    }

    #[test]
    fn stop_observer_loss_is_cleanup_failure_until_observer_rebaseline() {
        let mut board = BrowserBoard::new().unwrap();
        for _ in 0..129 {
            board
                .client
                .transport_mut()
                .board
                .fake_hal_mut()
                .sleep_ms(1)
                .unwrap();
        }
        assert_eq!(board.reset(), Err(DemoError::CleanupFailed));
        assert!(board.cleanup_pending);
        board.client.transport_mut().reset_observer();
        board.reset().unwrap();
        assert!(!board.cleanup_pending);
        assert!(board.token_pins.is_empty());
    }

    #[test]
    fn trace_checked_add_overflow_is_a_trace_limit_not_a_wraparound() {
        let mut trace = TraceAccumulator::new();
        trace.total_events = usize::MAX;
        let mut pins = TokenPins::new();
        assert_eq!(
            trace.observe(FakeEvent::SleepMs(250), &mut pins),
            Err(DemoError::TraceLimit)
        );
        assert_eq!(trace.total_events, usize::MAX);
    }

    fn open(token: u32, pin: u16, mode: GpioMode) -> FakeEvent {
        FakeEvent::GpioOpen { pin, mode, token }
    }

    fn write(token: u32) -> FakeEvent {
        FakeEvent::GpioWrite {
            token,
            level: Level::High,
        }
    }

    // This calls the private predicate extracted from capture_events.  The
    // fixtures are deliberately adversarial and are not positive evidence.
    #[test]
    fn profile_predicate_accepts_only_fixed_boundaries_and_shape() {
        assert!(!valid_run_observer_snapshot(1, &[], false, 0));
        assert!(!valid_run_observer_snapshot(3, &[], false, 0));
        assert!(valid_run_observer_snapshot(
            3,
            &[open(1, 13, GpioMode::Output)],
            false,
            0
        ));
        let mut valid = vec![open(1, 13, GpioMode::Output)];
        valid.extend(std::iter::repeat_n(FakeEvent::SleepMs(250), 127));
        assert!(valid_run_observer_snapshot(1_000, &valid, true, 1));
    }

    #[test]
    fn profile_predicate_rejects_missing_late_or_wrong_open_and_handle_shapes() {
        assert!(!valid_run_observer_snapshot(3, &[write(1)], false, 0));
        assert!(!valid_run_observer_snapshot(
            3,
            &[write(1), open(1, 13, GpioMode::Output)],
            false,
            0
        ));
        assert!(!valid_run_observer_snapshot(
            3,
            &[open(1, 12, GpioMode::Output)],
            false,
            0
        ));
        assert!(!valid_run_observer_snapshot(
            3,
            &[open(1, 13, GpioMode::Input)],
            false,
            0
        ));
        assert!(!valid_run_observer_snapshot(
            14,
            &[
                open(1, 13, GpioMode::Output),
                FakeEvent::GpioRead { token: 1 },
            ],
            false,
            0
        ));
        assert!(!valid_run_observer_snapshot(
            14,
            &[open(1, 13, GpioMode::Output), write(99),],
            false,
            0
        ));
        assert!(!valid_run_observer_snapshot(
            14,
            &[open(1, 13, GpioMode::Output), open(1, 13, GpioMode::Output),],
            false,
            0
        ));
        assert!(!valid_run_observer_snapshot(
            14,
            &[
                open(1, 13, GpioMode::Output),
                FakeEvent::GpioClose { token: 1 },
            ],
            false,
            0
        ));
    }

    #[test]
    fn profile_predicate_rejects_non250_sleep_and_loss_metadata_mismatches() {
        assert!(!valid_run_observer_snapshot(
            14,
            &[open(1, 13, GpioMode::Output), FakeEvent::SleepMs(249)],
            false,
            0
        ));
        assert!(!valid_run_observer_snapshot(
            14,
            &[open(1, 13, GpioMode::Output), FakeEvent::SleepMs(251)],
            false,
            0
        ));
        assert!(!valid_run_observer_snapshot(
            14,
            &[open(1, 13, GpioMode::Output)],
            false,
            1
        ));
        assert!(!valid_run_observer_snapshot(
            14,
            &[open(1, 13, GpioMode::Output)],
            true,
            0
        ));
        assert!(!valid_run_observer_snapshot(
            1_000,
            &[open(1, 13, GpioMode::Output)],
            true,
            1
        ));
        let mut full_prefix = vec![open(1, 13, GpioMode::Output)];
        full_prefix.extend(std::iter::repeat_n(FakeEvent::SleepMs(250), 127));
        assert!(!valid_run_observer_snapshot(
            1_000,
            &full_prefix,
            true,
            u64::MAX
        ));
    }

    #[test]
    fn public_budget_bounds_remain_separate_from_snapshot_profile() {
        let mut board = BrowserBoard::new().unwrap();
        for budget in [0, 1_001, u16::MAX] {
            assert_eq!(
                board.run_blink(budget),
                Err(DemoError::InvalidInstructionBudget),
                "budget={budget}"
            );
        }
        assert!(board.run_blink(1).is_ok());
        assert!(board.run_blink(3).is_ok());
        assert!(board.run_blink(1_000).is_ok());
    }
}

#[cfg(test)]
mod browser_gap_controls {
    use super::*;
    use board_vm_loopback::FakeEvent;
    use board_vm_runtime::GpioMode;

    #[test]
    fn browser_trace_rejects_duplicate_token_custody() {
        let mut trace = TraceAccumulator::new();
        let mut pins = TokenPins::new();
        let open = FakeEvent::GpioOpen {
            pin: 13,
            mode: GpioMode::Output,
            token: 1,
        };
        assert_eq!(trace.observe(open, &mut pins), Ok(()));
        assert_eq!(
            trace.observe(open, &mut pins),
            Err(DemoError::UnknownHandleToken)
        );
        assert_eq!(pins.live_count(), 1);
        assert_eq!(pins.find_pin(1), Some(13));
    }

    #[test]
    fn browser_trace_finish_rejects_finite_internal_overflow() {
        const CONTRACT_INTERNAL_EVENTS: usize = 1011;
        const CONTRACT_TRACE_RECORDS: usize = 24;
        assert_eq!(MAX_INTERNAL_EVENTS, CONTRACT_INTERNAL_EVENTS);
        assert_eq!(MAX_TRACE_RECORDS, CONTRACT_TRACE_RECORDS);

        let mut trace = TraceAccumulator::new();
        let mut pins = TokenPins::new();
        for _ in 0..CONTRACT_INTERNAL_EVENTS {
            assert_eq!(trace.observe(FakeEvent::SleepMs(250), &mut pins), Ok(()));
        }
        assert_eq!(trace.total_events, CONTRACT_INTERNAL_EVENTS);
        assert_eq!(trace.events.len(), CONTRACT_TRACE_RECORDS);
        assert_eq!(
            trace.omitted_event_count(),
            CONTRACT_INTERNAL_EVENTS - CONTRACT_TRACE_RECORDS
        );
        let accepted = trace
            .finish()
            .expect("1011 events remains within the finite limit");
        assert_eq!(accepted.total_events, CONTRACT_INTERNAL_EVENTS);

        let mut rejected = TraceAccumulator::new();
        let mut pins = TokenPins::new();
        for _ in 0..=CONTRACT_INTERNAL_EVENTS {
            assert_eq!(rejected.observe(FakeEvent::SleepMs(250), &mut pins), Ok(()));
        }
        assert_eq!(rejected.total_events, CONTRACT_INTERNAL_EVENTS + 1);
        assert!(matches!(rejected.finish(), Err(DemoError::TraceLimit)));
    }

    #[test]
    fn browser_trace_handles_known_and_unknown_gpio_reads() {
        let mut trace = TraceAccumulator::new();
        let mut pins = TokenPins::new();
        trace
            .observe(
                FakeEvent::GpioOpen {
                    pin: 13,
                    mode: GpioMode::Output,
                    token: 1,
                },
                &mut pins,
            )
            .unwrap();
        assert_eq!(
            trace.observe(FakeEvent::GpioRead { token: 1 }, &mut pins),
            Ok(())
        );
        assert_eq!(trace.events[1], DemoEvent::GpioRead { pin: 13 });
        assert_eq!(
            trace.observe(FakeEvent::GpioRead { token: 2 }, &mut pins),
            Err(DemoError::UnknownHandleToken)
        );
        assert_eq!(pins.live_count(), 1);
    }
}

// Test-only native browser custody/error guards.
// Append as a private unit-test module after the existing browser tests.

#[cfg(test)]
mod browser_custody_error_guards {
    use super::*;
    use board_vm_runtime::BoardHal;

    #[test]
    fn browser_real_unknown_close_is_reported_once_and_drained() {
        let mut board = BrowserBoard::new().unwrap();
        board
            .client
            .transport_mut()
            .board
            .fake_hal_mut()
            .gpio_close(7)
            .unwrap();

        let mut trace = TraceAccumulator::new();
        assert_eq!(
            board.capture_events(&mut trace, None, false),
            Err(DemoError::UnknownHandleToken)
        );
        assert!(board.client.transport().events().is_empty());
        assert!(board.token_pins.is_empty());

        let mut retry_trace = TraceAccumulator::new();
        assert_eq!(board.capture_events(&mut retry_trace, None, false), Ok(()));
        assert!(board.client.transport().events().is_empty());
    }

    #[test]
    fn browser_adversarial_stale_custody_stays_pending_after_stop() {
        let mut board = BrowserBoard::new().unwrap();
        board.token_pins.insert(77, 13).unwrap();

        let mut trace = TraceAccumulator::new();
        assert_eq!(
            board.stop_and_capture(&mut trace),
            Err(DemoError::CleanupFailed)
        );
        assert!(board.cleanup_pending);
        assert_eq!(board.token_pins.live_count(), 1);
        assert_eq!(board.token_pins.find_pin(77), Some(13));
    }

    #[test]
    fn browser_real_preevent_run_rejects_profile_and_leaves_no_custody() {
        let mut board = BrowserBoard::new().unwrap();
        board
            .client
            .transport_mut()
            .board
            .fake_hal_mut()
            .sleep_ms(1)
            .unwrap();

        assert_eq!(board.run_blink(1), Err(DemoError::TraceLimit));
        assert!(!board.cleanup_pending);
        assert!(board.token_pins.is_empty());
        assert!(board.client.transport().events().is_empty());
    }
}
