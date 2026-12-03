//! Native PF-047b adapter over the real Board VM client and loopback board.
//!
//! This crate is the native contract slice only. It deliberately contains no
//! browser bindings or WASM imports, so the protocol path can be qualified on
//! a host before the later worker and static-page stages are built.

#![forbid(unsafe_code)]

use board_vm_client::{BoardVmClient, RawFrameTransport, TransportError};
use board_vm_host::DEFAULT_PROGRAM_ID;
use board_vm_loopback::{FakeEvent, LoopbackBoard, LOOPBACK_BOARD_ID, LOOPBACK_RUNTIME_ID};
use board_vm_protocol::{decode_frame, Frame, RunStatus};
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

const MAX_INTERNAL_EVENTS: usize = MAX_INSTRUCTION_BUDGET as usize + MAX_HANDLES;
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
        *slot = Some(TokenPin { token, pin });
        Ok(())
    }

    fn remove(&mut self, token: u32) -> Result<u16, DemoError> {
        let slot = self
            .entries
            .iter_mut()
            .find(|entry| entry.is_some_and(|entry| entry.token == token))
            .ok_or(DemoError::UnknownHandleToken)?;
        let entry = slot.take().ok_or(DemoError::UnknownHandleToken)?;
        Ok(entry.pin)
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
                    pin: token_pins.remove(token)?,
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
}

impl BrowserTransport {
    fn new() -> Self {
        Self {
            board: LoopbackBoard::new(),
            payload: [0; MAX_FRAME_PAYLOAD_BYTES],
            #[cfg(test)]
            fail_next_stop: false,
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
        let response_len = self
            .board
            .handle_raw_frame(request, &mut self.payload, response_out)
            .map_err(|_| TransportError::Io)?;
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
            || hello.board_name != LOOPBACK_BOARD_ID
            || hello.runtime_name != LOOPBACK_RUNTIME_ID
            || hello.max_frame_payload as usize != MAX_FRAME_PAYLOAD_BYTES
        {
            return Err(DemoError::DescriptorMismatch);
        }

        let descriptor = client.query_caps().map_err(|_| DemoError::ClientFailure)?;
        let has_required_caps = ["gpio.open", "gpio.write", "time.sleep_ms"]
            .iter()
            .all(|name| descriptor.capabilities.iter().any(|cap| cap.name == *name));
        if descriptor.board_id != LOOPBACK_BOARD_ID
            || descriptor.runtime_id != LOOPBACK_RUNTIME_ID
            || descriptor.max_program_bytes as usize != MAX_PROGRAM_BYTES
            || descriptor.max_stack_values as usize != MAX_STACK_VALUES
            || descriptor.max_handles as usize != MAX_HANDLES
            || descriptor.supports_store_program
            || !has_required_caps
        {
            return Err(DemoError::DescriptorMismatch);
        }

        Ok(Self {
            client,
            token_pins: TokenPins::new(),
        })
    }

    /// Upload, run, and stop the one fixed onboard blink program.
    ///
    /// The `u16` surface is checked before conversion to the client's `u32`
    /// fuel parameter. Even when RUN fails, STOP is attempted. A successful
    /// report is returned only after real HAL closes and STOP status are
    /// observed; otherwise the session remains available for reset retry.
    pub fn run_blink(&mut self, instruction_budget: u16) -> Result<DemoReport, DemoError> {
        if !(1..=MAX_INSTRUCTION_BUDGET).contains(&instruction_budget) {
            return Err(DemoError::InvalidInstructionBudget);
        }
        if !self.token_pins.is_empty() {
            return Err(DemoError::CleanupPending);
        }

        let before_ms = self.client.transport().now_ms();
        let run_result = self
            .client
            .blink_onboard_led(DEFAULT_PROGRAM_ID, u32::from(instruction_budget));
        let after_ms = self.client.transport().now_ms();
        let virtual_elapsed_delta_ms = after_ms
            .checked_sub(before_ms)
            .ok_or(DemoError::VirtualTimeOverflow)?;

        let mut trace = TraceAccumulator::new();
        let run_trace_error = self.capture_events(&mut trace).err();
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
            || run.instructions_executed != u32::from(instruction_budget)
            || stop.status != RunStatus::Stopped
            || stop.open_handles != 0
            || !self.token_pins.is_empty()
        {
            return Err(DemoError::RunFailed);
        }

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
    /// If STOP or a real HAL close fails, `self` is retained so the caller can
    /// retry cleanup; it is never replaced by an apparently clean session.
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

    fn capture_events(&mut self, trace: &mut TraceAccumulator) -> Result<(), DemoError> {
        let BrowserBoard { client, token_pins } = self;
        let mut first_error = None;
        for event in client.transport().events().iter().copied() {
            if let Err(error) = trace.observe(event, token_pins) {
                first_error.get_or_insert(error);
            }
        }
        client.transport_mut().clear_events();
        first_error.map_or(Ok(()), Err)
    }

    fn stop_and_capture(
        &mut self,
        trace: &mut TraceAccumulator,
    ) -> Result<board_vm_client::RunReportInfo, DemoError> {
        let stop_result = self.client.stop();
        let trace_result = self.capture_events(trace);
        let stop = stop_result.map_err(|_| DemoError::CleanupFailed)?;
        if trace_result.is_err()
            || stop.status != RunStatus::Stopped
            || stop.open_handles != 0
            || !self.token_pins.is_empty()
        {
            return Err(DemoError::CleanupFailed);
        }
        Ok(stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use board_vm_protocol::{encode_frame, MessageType};

    /// A small independent model of the fixed bytecode's instruction phases.
    /// It derives output from the documented eleven-step loop, never from
    /// FakeHal events or runtime reports.
    fn expected_events(budget: u16) -> (Vec<DemoEvent>, u32) {
        let mut events = Vec::new();
        let mut sleep_total_ms = 0;
        if budget < 3 {
            return (events, sleep_total_ms);
        }

        events.push(DemoEvent::GpioOpen {
            pin: 13,
            mode: GpioMode::Output,
        });
        let loop_instructions = usize::from(budget - 3);
        for phase in 0..loop_instructions {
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
    fn runs_the_real_loopback_blink_and_reports_real_stop_close() {
        let mut board = BrowserBoard::new().unwrap();
        let report = board.run_blink(100).unwrap();
        let (expected, sleep_ms) = expected_events(100);
        assert_eq!(report.demo_id, DEMO_ID);
        assert_eq!(report.run_status, RunStatus::Running);
        assert_eq!(report.instructions_executed, 100);
        assert_eq!(report.virtual_elapsed_delta_ms, sleep_ms);
        assert_eq!(report.stop_status, RunStatus::Stopped);
        assert_eq!(report.stop_open_handles, 0);
        assert_eq!(report.gpio_close_events, 1);
        assert_eq!(
            report.events,
            expected[..expected.len().min(MAX_TRACE_RECORDS)]
        );
        assert_eq!(
            report.omitted_event_count,
            expected.len() - MAX_TRACE_RECORDS
        );
    }

    #[test]
    fn every_allowed_budget_matches_the_independent_phase_time_and_close_oracle() {
        for budget in 1..=MAX_INSTRUCTION_BUDGET {
            let mut board = BrowserBoard::new().unwrap();
            let report = board.run_blink(budget).unwrap();
            let (expected, sleep_ms) = expected_events(budget);
            let shown = expected.len().min(MAX_TRACE_RECORDS);
            assert_eq!(report.demo_id, DEMO_ID, "budget={budget}");
            assert_eq!(report.run_status, RunStatus::Running, "budget={budget}");
            assert_eq!(report.instructions_executed, u32::from(budget));
            assert_eq!(report.virtual_elapsed_delta_ms, sleep_ms, "budget={budget}");
            assert_eq!(report.stop_status, RunStatus::Stopped, "budget={budget}");
            assert_eq!(report.stop_open_handles, 0, "budget={budget}");
            assert_eq!(report.gpio_close_events, usize::from(budget >= 3) as u8);
            assert_eq!(report.events, expected[..shown], "budget={budget}");
            assert_eq!(report.omitted_event_count, expected.len() - shown);
            assert!(report.events.len() <= MAX_TRACE_RECORDS);
        }
    }

    #[test]
    fn repeated_runs_use_new_tokens_and_report_per_run_time_deltas() {
        let mut board = BrowserBoard::new().unwrap();
        let first = board.run_blink(100).unwrap();
        let second = board.run_blink(100).unwrap();
        let (expected, sleep_ms) = expected_events(100);
        assert_eq!(first.events, expected[..MAX_TRACE_RECORDS]);
        assert_eq!(second.events, expected[..MAX_TRACE_RECORDS]);
        assert_eq!(first.virtual_elapsed_delta_ms, sleep_ms);
        assert_eq!(second.virtual_elapsed_delta_ms, sleep_ms);
        assert_eq!(second.gpio_close_events, 1);
    }

    #[test]
    fn reset_recreates_the_real_board_only_after_cleanup() {
        let mut board = BrowserBoard::new().unwrap();
        board.run_blink(3).unwrap();
        board.reset().unwrap();
        let report = board.run_blink(3).unwrap();
        assert_eq!(report.virtual_elapsed_delta_ms, 0);
        assert_eq!(
            report.events[0],
            DemoEvent::GpioOpen {
                pin: 13,
                mode: GpioMode::Output
            }
        );
        assert_eq!(report.events[1], DemoEvent::GpioClose { pin: 13 });
        assert_eq!(report.gpio_close_events, 1);
    }

    #[test]
    fn failed_stop_keeps_the_live_session_for_a_real_cleanup_retry() {
        let mut board = BrowserBoard::new().unwrap();
        board.client.transport_mut().fail_next_stop = true;
        assert_eq!(board.run_blink(3), Err(DemoError::CleanupFailed));
        assert_eq!(board.token_pins.live_count(), 1);
        board.reset().unwrap();
        assert!(board.token_pins.is_empty());
    }

    #[test]
    fn invalid_budget_does_not_start_a_protocol_exchange() {
        let mut board = BrowserBoard::new().unwrap();
        assert_eq!(board.run_blink(0), Err(DemoError::InvalidInstructionBudget));
        assert_eq!(
            board.run_blink(MAX_INSTRUCTION_BUDGET + 1),
            Err(DemoError::InvalidInstructionBudget)
        );
        assert_eq!(
            board.run_blink(u16::MAX),
            Err(DemoError::InvalidInstructionBudget)
        );
        assert_eq!(board.client.transport().events(), &[]);
        assert!(board.run_blink(1).is_ok());
    }

    #[test]
    fn failed_reset_keeps_the_existing_board_until_cleanup_retry_succeeds() {
        let mut board = BrowserBoard::new().unwrap();
        board.run_blink(11).unwrap();
        let prior_virtual_time = board.client.transport().now_ms();
        assert_eq!(prior_virtual_time, 250);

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
    }

    #[test]
    fn response_validator_enforces_encoded_and_decoded_limits() {
        let mut encoded = [0; MAX_ENCODED_FRAME_BYTES + 1];
        let payload = [0u8; MAX_FRAME_PAYLOAD_BYTES + 1];
        let encoded_len = encode_test_frame(MessageType::CAPS_REPORT, 1, &payload, &mut encoded);
        assert_eq!(
            validate_encoded_frame(&encoded[..encoded_len]),
            Err(FrameBoundsError::PayloadTooLarge)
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
