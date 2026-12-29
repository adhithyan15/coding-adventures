use board_vm_ir::{
    parse_module, CapabilitySet, CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ, CAP_GPIO_WRITE,
    CAP_TIME_SLEEP_MS, FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
};
use board_vm_protocol::{
    decode_frame, decode_hello, decode_program_begin, decode_program_chunk, decode_program_end,
    decode_run_request, encode_caps_report, encode_error_payload, encode_frame, encode_hello_ack,
    encode_program_begin, encode_program_chunk, encode_program_end, encode_run_report_header,
    CapabilityDescriptor, CapsReportHeader, ErrorPayload, Frame, HelloAck, MessageType,
    ProgramBegin, ProgramChunk, ProgramEnd, ProtocolError, RunReportHeader,
    RunStatus as ProtocolRunStatus, CAP_FLAG_BYTECODE_CALLABLE, CAP_FLAG_PROTOCOL_FEATURE,
    CAP_PROGRAM_RAM_EXEC, FLAG_IS_ERROR_RESPONSE, FLAG_IS_RESPONSE, NO_BYTECODE_OFFSET,
    NO_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, RUN_FLAG_KEEP_HANDLES_AFTER_RUN,
    RUN_FLAG_RESET_VM_BEFORE_RUN,
};
use board_vm_runtime::{
    BoardHal, GpioMode, HalError, Level, RunCursor, RunEnd, RunStatus as RuntimeRunStatus, Runtime,
    RuntimeError, RuntimeErrorKind,
};

pub const LOOPBACK_BOARD_ID: &str = "loopback-uno-r4";
pub const LOOPBACK_RUNTIME_ID: &str = "board-vm-loopback";
pub const LOOPBACK_BOARD_NONCE: u32 = 0xB04D_1001;
pub const DEFAULT_MAX_FRAME_PAYLOAD: u16 = 256;

const ERROR_INVALID_FRAME: u16 = 0x0001;
const ERROR_UNSUPPORTED_MESSAGE: u16 = 0x0003;
const ERROR_PAYLOAD_TOO_LARGE: u16 = 0x0004;
const ERROR_BAD_CRC: u16 = 0x0005;
const ERROR_INVALID_PROGRAM: u16 = 0x0200;
const ERROR_INVALID_BYTECODE: u16 = 0x0201;
const ERROR_BOARD_FAULT: u16 = 0x0400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopbackError {
    Protocol(ProtocolError),
    OutputTooSmall,
    InvalidRequestEnvelope,
}

impl From<ProtocolError> for LoopbackError {
    fn from(value: ProtocolError) -> Self {
        Self::Protocol(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FakeEvent {
    GpioOpen {
        pin: u16,
        mode: GpioMode,
        token: u32,
    },
    GpioWrite {
        token: u32,
        level: Level,
    },
    GpioRead {
        token: u32,
    },
    GpioClose {
        token: u32,
    },
    SleepMs(u16),
}

pub const FAKE_HAL_EVENT_CAPACITY: usize = 128;

#[derive(Debug, PartialEq, Eq)]
struct EventObserver<const CAPACITY: usize> {
    events: Vec<FakeEvent>,
    overflowed: bool,
    dropped_events: u64,
}

impl<const CAPACITY: usize> EventObserver<CAPACITY> {
    fn new() -> Self {
        Self {
            events: Vec::with_capacity(CAPACITY),
            overflowed: false,
            dropped_events: 0,
        }
    }

    fn record(&mut self, event: FakeEvent) {
        if self.events.len() < CAPACITY {
            self.events.push(event);
        } else {
            self.overflowed = true;
            self.dropped_events = self.dropped_events.saturating_add(1);
        }
    }

    fn clear_events(&mut self) {
        self.events.clear();
    }

    fn reset(&mut self) {
        self.events.clear();
        self.overflowed = false;
        self.dropped_events = 0;
    }
}

impl<const CAPACITY: usize> Clone for EventObserver<CAPACITY> {
    fn clone(&self) -> Self {
        debug_assert!(self.events.len() <= CAPACITY);
        let mut events = Vec::with_capacity(CAPACITY);
        events.extend_from_slice(&self.events);
        Self {
            events,
            overflowed: self.overflowed,
            dropped_events: self.dropped_events,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeHal {
    now_ms: u32,
    next_token: u32,
    observer: EventObserver<FAKE_HAL_EVENT_CAPACITY>,
    /// How many times the fault-stop hook ran (BVM22, "When release
    /// fails"): the loopback calls it on every failed release, as the
    /// device does.
    fault_stops: u32,
    #[cfg(test)]
    close_failures_remaining: usize,
}

impl FakeHal {
    pub fn new() -> Self {
        Self {
            now_ms: 0,
            next_token: 1,
            observer: EventObserver::new(),
            fault_stops: 0,
            #[cfg(test)]
            close_failures_remaining: 0,
        }
    }

    pub fn now_ms(&self) -> u32 {
        self.now_ms
    }

    /// How many times the fault-stop hook ran.
    pub fn fault_stops(&self) -> u32 {
        self.fault_stops
    }

    pub fn events(&self) -> &[FakeEvent] {
        &self.observer.events
    }

    /// Clear buffered events while preserving sticky overflow evidence.
    pub fn clear_events(&mut self) {
        self.observer.clear_events();
    }

    /// Whether this observer has dropped any events since its last reset.
    pub fn observer_overflowed(&self) -> bool {
        self.observer.overflowed
    }

    /// Cumulative number of dropped events since the last observer reset.
    pub fn dropped_event_count(&self) -> u64 {
        self.observer.dropped_events
    }

    /// Clear buffered events and reset overflow evidence and the drop counter.
    pub fn reset_event_observer(&mut self) {
        self.observer.reset();
    }

    fn push_event(&mut self, event: FakeEvent) {
        self.observer.record(event);
    }
}

impl Default for FakeHal {
    fn default() -> Self {
        Self::new()
    }
}

impl BoardHal for FakeHal {
    // BVM22 release operations. This fake drives no real pins, so there is
    // nothing to return to a safe state.
    const PIN_COUNT: u16 = 256;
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
    fn fault_stop(&mut self) -> bool {
        self.fault_stops = self.fault_stops.saturating_add(1);
        true
    }

    /// No buses: nothing for a bus to hold.
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet::blink_mvp()
    }

    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        if !matches!(mode, GpioMode::Output | GpioMode::Input) {
            return Err(HalError::UnsupportedMode);
        }
        let token = self.next_token;
        self.next_token = self.next_token.wrapping_add(1).max(1);
        self.push_event(FakeEvent::GpioOpen { pin, mode, token });
        Ok(token)
    }

    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        self.push_event(FakeEvent::GpioWrite { token, level });
        Ok(())
    }

    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        self.push_event(FakeEvent::GpioRead { token });
        Ok(Level::Low)
    }

    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.push_event(FakeEvent::GpioClose { token });
        #[cfg(test)]
        if self.close_failures_remaining > 0 {
            self.close_failures_remaining -= 1;
            return Err(HalError::BoardFault);
        }
        Ok(())
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.now_ms = self.now_ms.wrapping_add(duration_ms as u32);
        self.push_event(FakeEvent::SleepMs(duration_ms));
        Ok(())
    }

    fn now_ms(&self) -> u32 {
        self.now_ms
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct UploadState {
    program_id: u16,
    expected_len: usize,
    expected_crc32: u32,
    received_len: usize,
    active: bool,
}

pub struct LoopbackBoard<
    const MAX_PROGRAM_BYTES: usize,
    const MAX_STACK: usize,
    const MAX_HANDLES: usize,
> {
    runtime: Runtime<FakeHal, MAX_STACK, MAX_HANDLES>,
    program: [u8; MAX_PROGRAM_BYTES],
    program_len: usize,
    program_id: u16,
    upload: UploadState,
    /// A background RUN stopped by its budget: the loopback never resumes
    /// it, but it still owns what it opened until STOP, RESET_VM, a new
    /// upload or the next RUN discards it (BVM22's release table).
    background_paused: bool,
}

impl<const MAX_PROGRAM_BYTES: usize, const MAX_STACK: usize, const MAX_HANDLES: usize>
    LoopbackBoard<MAX_PROGRAM_BYTES, MAX_STACK, MAX_HANDLES>
{
    pub fn new() -> Self {
        Self {
            runtime: Runtime::new(FakeHal::new()),
            program: [0; MAX_PROGRAM_BYTES],
            program_len: 0,
            program_id: 0,
            upload: UploadState::default(),
            background_paused: false,
        }
    }

    /// Release everything the runtime holds and forget a paused run. A
    /// failed release calls the fault-stop hook, as the device does (BVM22,
    /// "When release fails"); the runtime keeps its records so the host can
    /// retry.
    fn release(&mut self) -> Result<(), BoardError> {
        self.background_paused = false;
        let released = self.runtime.release_all();
        if released.is_err() {
            self.runtime.hal_mut().fault_stop();
        }
        released.map_err(BoardError::Runtime)
    }

    pub fn fake_hal(&self) -> &FakeHal {
        self.runtime.hal()
    }

    pub fn fake_hal_mut(&mut self) -> &mut FakeHal {
        self.runtime.hal_mut()
    }

    pub fn handle_raw_frame(
        &mut self,
        raw_frame: &[u8],
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, LoopbackError> {
        let request = decode_frame(raw_frame)?;
        if !is_board_request(request) {
            return Err(LoopbackError::InvalidRequestEnvelope);
        }
        let result = self.dispatch(request, payload_out, frame_out);
        match result {
            Ok(len) => Ok(len),
            Err(error) => self.write_error_response(request.request_id, error, frame_out),
        }
    }

    fn dispatch(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardError> {
        match request.message_type {
            MessageType::HELLO => self.handle_hello(request, payload_out, frame_out),
            MessageType::CAPS_QUERY => self.handle_caps_query(request, payload_out, frame_out),
            MessageType::PROGRAM_BEGIN => {
                self.handle_program_begin(request, payload_out, frame_out)
            }
            MessageType::PROGRAM_CHUNK => {
                self.handle_program_chunk(request, payload_out, frame_out)
            }
            MessageType::PROGRAM_END => self.handle_program_end(request, payload_out, frame_out),
            MessageType::RUN => self.handle_run(request, payload_out, frame_out),
            MessageType::STOP => self.handle_stop(request, payload_out, frame_out),
            MessageType::RESET_VM => self.handle_reset_vm(request, frame_out),
            MessageType::PING => self.handle_ping(request, frame_out),
            _ => Err(BoardError::UnsupportedMessage),
        }
    }

    fn handle_hello(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardError> {
        let hello = decode_hello(request.payload)?;
        if hello.min_version > 1 || hello.max_version < 1 {
            return Err(BoardError::InvalidFrame);
        }
        let payload_len = encode_hello_ack(
            &HelloAck {
                selected_version: 1,
                board_name: LOOPBACK_BOARD_ID,
                runtime_name: LOOPBACK_RUNTIME_ID,
                host_nonce: hello.host_nonce,
                board_nonce: LOOPBACK_BOARD_NONCE,
                max_frame_payload: DEFAULT_MAX_FRAME_PAYLOAD,
            },
            payload_out,
        )?;
        write_response(
            MessageType::HELLO_ACK,
            request.request_id,
            &payload_out[..payload_len],
            frame_out,
        )
    }

    fn handle_caps_query(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardError> {
        if !request.payload.is_empty() {
            return Err(BoardError::InvalidFrame);
        }
        let caps = capability_descriptors();
        let payload_len = encode_caps_report(
            &CapsReportHeader {
                board_id: LOOPBACK_BOARD_ID,
                runtime_id: LOOPBACK_RUNTIME_ID,
                max_program_bytes: MAX_PROGRAM_BYTES as u32,
                max_stack_values: MAX_STACK as u8,
                max_handles: MAX_HANDLES.min(u8::MAX as usize) as u8,
                supports_store_program: false,
                capability_count: caps.len() as u32,
            },
            &caps,
            payload_out,
        )?;
        write_response(
            MessageType::CAPS_REPORT,
            request.request_id,
            &payload_out[..payload_len],
            frame_out,
        )
    }

    fn handle_program_begin(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardError> {
        let begin = decode_program_begin(request.payload)?;
        if begin.total_len as usize > MAX_PROGRAM_BYTES {
            return Err(BoardError::PayloadTooLarge);
        }
        // A new upload replaces the program, so whatever the old one holds
        // is released first, paused or kept (the device does the same).
        self.release()?;
        self.upload = UploadState {
            program_id: begin.program_id,
            expected_len: begin.total_len as usize,
            expected_crc32: begin.program_crc32,
            received_len: 0,
            active: true,
        };
        self.program_len = 0;
        write_program_begin_response(begin, request.request_id, payload_out, frame_out)
    }

    fn handle_program_chunk(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardError> {
        let chunk = decode_program_chunk(request.payload)?;
        if !self.upload.active || chunk.program_id != self.upload.program_id {
            return Err(BoardError::InvalidProgram);
        }
        let offset = chunk.offset as usize;
        let end = offset
            .checked_add(chunk.bytes.len())
            .ok_or(BoardError::PayloadTooLarge)?;
        if end > self.upload.expected_len || end > MAX_PROGRAM_BYTES {
            return Err(BoardError::PayloadTooLarge);
        }
        self.program[offset..end].copy_from_slice(chunk.bytes);
        self.upload.received_len = self.upload.received_len.max(end);
        write_program_chunk_response(chunk, request.request_id, payload_out, frame_out)
    }

    fn handle_program_end(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardError> {
        let end = decode_program_end(request.payload)?;
        if !self.upload.active || end.program_id != self.upload.program_id {
            return Err(BoardError::InvalidProgram);
        }
        if self.upload.received_len != self.upload.expected_len {
            return Err(BoardError::InvalidProgram);
        }
        let program = &self.program[..self.upload.expected_len];
        if crc32_ieee(program) != self.upload.expected_crc32 {
            return Err(BoardError::InvalidProgram);
        }
        let module = parse_module(program).map_err(|_| BoardError::InvalidBytecode)?;
        board_vm_ir::validate(&module, CapabilitySet::blink_mvp(), MAX_STACK as u8)
            .map_err(|_| BoardError::InvalidBytecode)?;
        self.program_len = self.upload.expected_len;
        self.program_id = end.program_id;
        self.upload.active = false;
        write_program_end_response(end, request.request_id, payload_out, frame_out)
    }

    fn handle_run(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardError> {
        let run = decode_run_request(request.payload)?;
        if run.program_id != self.program_id || self.program_len == 0 {
            return Err(BoardError::InvalidProgram);
        }
        if run.flags & RUN_FLAG_RESET_VM_BEFORE_RUN != 0 || self.background_paused {
            self.release()?;
        }
        // What the runtime still holds now an earlier run kept; a
        // `ResourceBusy` in this run is then answered with the cause and the
        // way out, as the device does (`BoardError::KeptBusy`).
        let kept_before = self.runtime.holds_resources();

        let module = parse_module(&self.program[..self.program_len])
            .map_err(|_| BoardError::InvalidBytecode)?;
        // BVM22's release table: a foreground run that stops is over and
        // releases (the keep flag spares only what a halt leaves); a
        // background run stopped by its budget is paused and keeps
        // everything until it is discarded.
        let background = run.flags & RUN_FLAG_BACKGROUND_RUN != 0;
        let end = RunEnd {
            background,
            keep: run.flags & RUN_FLAG_KEEP_HANDLES_AFTER_RUN != 0,
        };
        let result = self.runtime.run_module_slice(
            &module,
            &mut RunCursor::new(),
            run.instruction_budget,
            end,
        );
        if let Err(RuntimeError {
            kind: RuntimeErrorKind::CleanupFailed,
            ..
        }) = result
        {
            // The run's own release failed: stop the pins, as the device does.
            self.runtime.hal_mut().fault_stop();
        }
        let found = self.runtime.stack_depth();
        let expected = usize::from(module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0);
        let report = result.map_err(|error| match error.kind {
            RuntimeErrorKind::EntryDepthMismatch => BoardError::EntryDepth { found, expected },
            RuntimeErrorKind::ResourceBusy if kept_before => BoardError::KeptBusy,
            _ => BoardError::Runtime(error),
        })?;
        self.background_paused = background && report.status == RuntimeRunStatus::BudgetExceeded;
        let status = match report.status {
            RuntimeRunStatus::Halted => ProtocolRunStatus::Halted,
            RuntimeRunStatus::BudgetExceeded if run.flags & RUN_FLAG_BACKGROUND_RUN != 0 => {
                ProtocolRunStatus::Running
            }
            RuntimeRunStatus::BudgetExceeded => ProtocolRunStatus::BudgetExceeded,
            RuntimeRunStatus::Faulted => ProtocolRunStatus::Faulted,
        };
        let payload_len = encode_run_report_header(
            &RunReportHeader {
                program_id: run.program_id,
                status,
                instructions_executed: report.instructions_executed,
                elapsed_ms: self.runtime.hal().now_ms(),
                stack_depth: report.stack_depth,
                open_handles: report.open_handles,
                return_count: 0,
            },
            payload_out,
        )?;
        write_response(
            MessageType::RUN_REPORT,
            request.request_id,
            &payload_out[..payload_len],
            frame_out,
        )
    }

    fn handle_stop(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardError> {
        if !request.payload.is_empty() {
            return Err(BoardError::InvalidFrame);
        }
        self.release()?;
        let payload_len = encode_run_report_header(
            &RunReportHeader {
                program_id: self.program_id,
                status: ProtocolRunStatus::Stopped,
                instructions_executed: 0,
                elapsed_ms: self.runtime.hal().now_ms(),
                stack_depth: 0,
                open_handles: 0,
                return_count: 0,
            },
            payload_out,
        )?;
        write_response(
            MessageType::RUN_REPORT,
            request.request_id,
            &payload_out[..payload_len],
            frame_out,
        )
    }

    fn handle_reset_vm(
        &mut self,
        request: Frame<'_>,
        frame_out: &mut [u8],
    ) -> Result<usize, BoardError> {
        if !request.payload.is_empty()
            || request.request_id == 0
            || request.flags & (FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE) != 0
        {
            return Err(BoardError::InvalidFrame);
        }
        // As on the device: if the release fails, the fault-stop hook runs
        // and the runtime forgets what it held, so RESET_VM always resets.
        // The loopback opens no sockets, so nothing is ever abandoned and
        // the answer is always the empty ACK.
        if self.release().is_err() {
            let abandoned = self.runtime.fault_stop_and_abandon();
            debug_assert!(abandoned.is_empty(), "the loopback opens no sockets");
        }
        write_response(MessageType::RESET_VM, request.request_id, &[], frame_out)
    }

    fn handle_ping(
        &mut self,
        request: Frame<'_>,
        frame_out: &mut [u8],
    ) -> Result<usize, BoardError> {
        if !matches!(request.payload.len(), 0 | 4) {
            return Err(BoardError::InvalidFrame);
        }
        write_response(
            MessageType::PONG,
            request.request_id,
            request.payload,
            frame_out,
        )
    }

    fn write_error_response(
        &self,
        request_id: u16,
        error: BoardError,
        frame_out: &mut [u8],
    ) -> Result<usize, LoopbackError> {
        let mut payload = [0u8; 96];
        let mut words = [0; board_vm_runtime::ENTRY_DEPTH_REFUSAL_BYTES];
        let message = match error {
            BoardError::EntryDepth { found, expected } => {
                board_vm_runtime::entry_depth_refusal(found, expected, &mut words)
            }
            other => other.message(),
        };
        let payload_len = encode_error_payload(
            &ErrorPayload {
                code: error.code(),
                request_id,
                program_id: NO_PROGRAM_ID,
                bytecode_offset: NO_BYTECODE_OFFSET,
                message,
            },
            &mut payload,
        )?;
        Ok(encode_frame(
            &Frame {
                flags: FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE,
                message_type: MessageType::ERROR,
                request_id,
                payload: &payload[..payload_len],
            },
            frame_out,
        )?)
    }
}

impl<const MAX_PROGRAM_BYTES: usize, const MAX_STACK: usize, const MAX_HANDLES: usize> Default
    for LoopbackBoard<MAX_PROGRAM_BYTES, MAX_STACK, MAX_HANDLES>
{
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoardError {
    Protocol(ProtocolError),
    InvalidFrame,
    UnsupportedMessage,
    PayloadTooLarge,
    InvalidProgram,
    InvalidBytecode,
    Runtime(board_vm_runtime::RuntimeError),
    /// A `ResourceBusy` in a run that started while an earlier run's kept
    /// handles or outputs were held: the device's `KeptBusy`, same code,
    /// same words.
    /// The device's `BoardFault::EntryDepth`.
    EntryDepth {
        found: usize,
        expected: usize,
    },
    KeptBusy,
}

/// The device's words for [`BoardError::KeptBusy`]
/// (`board_vm_device::KEPT_BUSY_MESSAGE`; this crate does not depend on the
/// device, so the text is repeated and a test of each crate pins it).
pub const KEPT_BUSY_MESSAGE: &str =
    "resource busy while kept handles or outputs are held: STOP, RESET_VM or close them";

impl From<ProtocolError> for BoardError {
    fn from(value: ProtocolError) -> Self {
        Self::Protocol(value)
    }
}

impl BoardError {
    fn code(self) -> u16 {
        match self {
            Self::Protocol(ProtocolError::BadCrc) => ERROR_BAD_CRC,
            Self::Protocol(_) | Self::InvalidFrame => ERROR_INVALID_FRAME,
            Self::UnsupportedMessage => ERROR_UNSUPPORTED_MESSAGE,
            Self::PayloadTooLarge => ERROR_PAYLOAD_TOO_LARGE,
            Self::InvalidProgram | Self::EntryDepth { .. } => ERROR_INVALID_PROGRAM,
            Self::InvalidBytecode => ERROR_INVALID_BYTECODE,
            Self::KeptBusy => ERROR_INVALID_PROGRAM,
            Self::Runtime(error) => match error.kind {
                RuntimeErrorKind::InvalidBytecode | RuntimeErrorKind::ValidationFailed => {
                    ERROR_INVALID_BYTECODE
                }
                RuntimeErrorKind::StackOverflow
                | RuntimeErrorKind::StackUnderflow
                | RuntimeErrorKind::TypeMismatch
                | RuntimeErrorKind::UnsupportedCapability
                | RuntimeErrorKind::HandleNotFound
                | RuntimeErrorKind::ResourceBusy
                | RuntimeErrorKind::InvalidPin
                | RuntimeErrorKind::ByteBufferTooLarge
                | RuntimeErrorKind::UnsupportedMode => ERROR_INVALID_PROGRAM,
                // A run refused before it started because the stack is not at
                // the module's entry depth (BVM22, "Run entry state").
                RuntimeErrorKind::EntryDepthMismatch => ERROR_INVALID_PROGRAM,
                // The run's release failed, or an earlier one did and no run
                // may start until it succeeds (BVM22, "When release fails"):
                // the board still holds something, as on the device.
                RuntimeErrorKind::BoardFault
                | RuntimeErrorKind::CleanupFailed
                | RuntimeErrorKind::CleanupPending => ERROR_BOARD_FAULT,
            },
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::Protocol(_) | Self::InvalidFrame => "invalid frame",
            Self::UnsupportedMessage => "unsupported message",
            Self::PayloadTooLarge => "payload too large",
            Self::InvalidProgram => "invalid program",
            Self::EntryDepth { .. } => "entry stack depth differs from the module's; reset first",
            Self::InvalidBytecode => "invalid bytecode",
            Self::KeptBusy => KEPT_BUSY_MESSAGE,
            Self::Runtime(error) => match error.kind {
                // A pin, bus or handle slot this run already holds.
                RuntimeErrorKind::ResourceBusy => "resource busy",
                RuntimeErrorKind::StackOverflow
                | RuntimeErrorKind::StackUnderflow
                | RuntimeErrorKind::TypeMismatch
                | RuntimeErrorKind::UnsupportedCapability
                | RuntimeErrorKind::HandleNotFound
                | RuntimeErrorKind::InvalidPin
                | RuntimeErrorKind::ByteBufferTooLarge
                | RuntimeErrorKind::UnsupportedMode => "runtime rejected program",
                RuntimeErrorKind::EntryDepthMismatch => "invalid program",
                RuntimeErrorKind::InvalidBytecode | RuntimeErrorKind::ValidationFailed => {
                    "invalid bytecode"
                }
                RuntimeErrorKind::BoardFault => "board fault",
                RuntimeErrorKind::CleanupFailed | RuntimeErrorKind::CleanupPending => {
                    "resource cleanup failed"
                }
            },
        }
    }
}

fn is_board_request(frame: Frame<'_>) -> bool {
    if frame.request_id == 0 || frame.flags & (FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE) != 0 {
        return false;
    }
    !matches!(
        frame.message_type,
        MessageType::HELLO_ACK
            | MessageType::CAPS_REPORT
            | MessageType::RUN_REPORT
            | MessageType::STATE_REPORT
            | MessageType::EVENT
            | MessageType::LOG
            | MessageType::ERROR
    )
}

fn write_response(
    message_type: MessageType,
    request_id: u16,
    payload: &[u8],
    frame_out: &mut [u8],
) -> Result<usize, BoardError> {
    Ok(encode_frame(
        &Frame {
            flags: FLAG_IS_RESPONSE,
            message_type,
            request_id,
            payload,
        },
        frame_out,
    )?)
}

fn write_program_begin_response(
    begin: ProgramBegin,
    request_id: u16,
    payload_out: &mut [u8],
    frame_out: &mut [u8],
) -> Result<usize, BoardError> {
    let payload_len = encode_program_begin(&begin, payload_out)?;
    write_response(
        MessageType::PROGRAM_BEGIN,
        request_id,
        &payload_out[..payload_len],
        frame_out,
    )
}

fn write_program_chunk_response(
    chunk: ProgramChunk<'_>,
    request_id: u16,
    payload_out: &mut [u8],
    frame_out: &mut [u8],
) -> Result<usize, BoardError> {
    let payload_len = encode_program_chunk(&chunk, payload_out)?;
    write_response(
        MessageType::PROGRAM_CHUNK,
        request_id,
        &payload_out[..payload_len],
        frame_out,
    )
}

fn write_program_end_response(
    end: ProgramEnd,
    request_id: u16,
    payload_out: &mut [u8],
    frame_out: &mut [u8],
) -> Result<usize, BoardError> {
    let payload_len = encode_program_end(&end, payload_out)?;
    write_response(
        MessageType::PROGRAM_END,
        request_id,
        &payload_out[..payload_len],
        frame_out,
    )
}

fn capability_descriptors() -> [CapabilityDescriptor<'static>; 6] {
    [
        CapabilityDescriptor {
            id: CAP_GPIO_OPEN,
            version: 1,
            flags: CAP_FLAG_BYTECODE_CALLABLE,
            name: "gpio.open",
        },
        CapabilityDescriptor {
            id: CAP_GPIO_WRITE,
            version: 1,
            flags: CAP_FLAG_BYTECODE_CALLABLE,
            name: "gpio.write",
        },
        CapabilityDescriptor {
            id: CAP_GPIO_READ,
            version: 1,
            flags: CAP_FLAG_BYTECODE_CALLABLE,
            name: "gpio.read",
        },
        CapabilityDescriptor {
            id: CAP_GPIO_CLOSE,
            version: 1,
            flags: CAP_FLAG_BYTECODE_CALLABLE,
            name: "gpio.close",
        },
        CapabilityDescriptor {
            id: CAP_TIME_SLEEP_MS,
            version: 1,
            flags: CAP_FLAG_BYTECODE_CALLABLE,
            name: "time.sleep_ms",
        },
        CapabilityDescriptor {
            id: CAP_PROGRAM_RAM_EXEC,
            version: 1,
            flags: CAP_FLAG_PROTOCOL_FEATURE,
            name: "program.ram_exec",
        },
    ]
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use board_vm_host::{write_blink_module, BlinkProgram, HostSession, DEFAULT_PROGRAM_ID};
    use board_vm_protocol::{
        decode_caps_report_header, decode_error_payload, decode_frame, decode_hello_ack,
        decode_run_report_header, decode_wire_frame, encode_hello, encode_program_begin,
        encode_program_chunk, encode_program_end, encode_run_request, encode_wire_frame, Hello,
        ProgramBegin, ProgramChunk, ProgramEnd, ProgramFormat, RunRequest,
    };

    type Board = LoopbackBoard<256, 8, 8>;
    const HALT: &[u8] = b"BVM1\x01\0\x01\0\x01\0\0";

    #[test]
    fn observer_capacity_preserves_first_events_and_drops_newest() {
        let mut observer = EventObserver::<FAKE_HAL_EVENT_CAPACITY>::new();
        for value in 0..=FAKE_HAL_EVENT_CAPACITY {
            observer.record(FakeEvent::SleepMs(value as u16));
        }

        let expected: Vec<FakeEvent> = (0..FAKE_HAL_EVENT_CAPACITY)
            .map(|value| FakeEvent::SleepMs(value as u16))
            .collect();
        assert_eq!(observer.events, expected);
        assert!(observer.overflowed);
        assert_eq!(observer.dropped_events, 1);

        observer.record(FakeEvent::SleepMs(999));
        assert_eq!(observer.events, expected);
        assert!(observer.overflowed);
        assert_eq!(observer.dropped_events, 2);
    }

    #[test]
    fn observer_zero_capacity_and_drop_count_saturation_are_defined() {
        let mut empty = EventObserver::<0>::new();
        empty.record(FakeEvent::SleepMs(1));
        assert!(empty.events.is_empty());
        assert!(empty.overflowed);
        assert_eq!(empty.dropped_events, 1);

        let mut saturated = EventObserver::<1>::new();
        saturated.record(FakeEvent::SleepMs(1));
        saturated.dropped_events = u64::MAX - 1;
        saturated.record(FakeEvent::SleepMs(2));
        assert_eq!(saturated.dropped_events, u64::MAX);
        saturated.record(FakeEvent::SleepMs(3));
        assert_eq!(saturated.dropped_events, u64::MAX);
        assert_eq!(saturated.events, vec![FakeEvent::SleepMs(1)]);
        assert!(saturated.overflowed);
    }

    #[test]
    fn observer_clear_preserves_overflow_until_full_reset() {
        let mut observer = EventObserver::<1>::new();
        observer.record(FakeEvent::SleepMs(1));
        observer.record(FakeEvent::SleepMs(2));
        observer.clear_events();
        assert!(observer.events.is_empty());
        assert!(observer.overflowed);
        assert_eq!(observer.dropped_events, 1);

        observer.record(FakeEvent::SleepMs(3));
        assert_eq!(observer.events, vec![FakeEvent::SleepMs(3)]);
        assert!(observer.overflowed);
        assert_eq!(observer.dropped_events, 1);

        observer.reset();
        assert!(observer.events.is_empty());
        assert!(!observer.overflowed);
        assert_eq!(observer.dropped_events, 0);
        observer.record(FakeEvent::SleepMs(4));
        assert_eq!(observer.events, vec![FakeEvent::SleepMs(4)]);
    }

    #[test]
    fn public_fake_hal_clear_preserves_overflow_until_explicit_reset() {
        let mut hal = FakeHal::new();
        for _ in 0..=FAKE_HAL_EVENT_CAPACITY {
            hal.sleep_ms(1).unwrap();
        }
        assert!(hal.observer_overflowed());
        assert_eq!(hal.dropped_event_count(), 1);

        hal.clear_events();
        assert!(hal.events().is_empty());
        assert!(hal.observer_overflowed());
        assert_eq!(hal.dropped_event_count(), 1);

        hal.sleep_ms(2).unwrap();
        assert_eq!(hal.events(), &[FakeEvent::SleepMs(2)]);
        assert!(hal.observer_overflowed());
        assert_eq!(hal.dropped_event_count(), 1);

        hal.reset_event_observer();
        assert!(hal.events().is_empty());
        assert!(!hal.observer_overflowed());
        assert_eq!(hal.dropped_event_count(), 0);
        hal.sleep_ms(3).unwrap();
        assert_eq!(hal.events(), &[FakeEvent::SleepMs(3)]);
    }

    #[test]
    fn observer_clone_keeps_full_reservation_and_evidence() {
        let mut original = EventObserver::<FAKE_HAL_EVENT_CAPACITY>::new();
        for value in 0..FAKE_HAL_EVENT_CAPACITY {
            original.record(FakeEvent::SleepMs(value as u16));
        }
        original.record(FakeEvent::SleepMs(999));
        original.clear_events();
        assert!(original.events.is_empty());
        assert_eq!(original.events.capacity(), FAKE_HAL_EVENT_CAPACITY);
        assert!(original.overflowed);
        assert_eq!(original.dropped_events, 1);
        original.record(FakeEvent::SleepMs(777));

        let mut cloned = original.clone();
        let reserved_capacity = cloned.events.capacity();
        assert_eq!(reserved_capacity, FAKE_HAL_EVENT_CAPACITY);
        assert_eq!(cloned.events, vec![FakeEvent::SleepMs(777)]);
        assert!(cloned.overflowed);
        assert_eq!(cloned.dropped_events, 1);
        for value in 0..FAKE_HAL_EVENT_CAPACITY - 1 {
            cloned.record(FakeEvent::SleepMs(value as u16));
            assert_eq!(cloned.events.capacity(), reserved_capacity);
        }
        assert_eq!(cloned.events.len(), FAKE_HAL_EVENT_CAPACITY);
        assert!(cloned.overflowed);
        assert_eq!(cloned.dropped_events, 1);
    }

    #[test]
    fn public_mutable_fake_hal_records_each_existing_event_operation() {
        let mut board = Board::new();
        let hal = board.fake_hal_mut();
        let token = hal.gpio_open(13, GpioMode::Output).unwrap();
        assert_eq!(token, 1);
        hal.gpio_write(token, Level::High).unwrap();
        assert_eq!(hal.gpio_read(token), Ok(Level::Low));
        hal.gpio_close(token).unwrap();
        hal.sleep_ms(7).unwrap();

        assert_eq!(
            hal.events(),
            &[
                FakeEvent::GpioOpen {
                    pin: 13,
                    mode: GpioMode::Output,
                    token: 1,
                },
                FakeEvent::GpioWrite {
                    token: 1,
                    level: Level::High,
                },
                FakeEvent::GpioRead { token: 1 },
                FakeEvent::GpioClose { token: 1 },
                FakeEvent::SleepMs(7),
            ]
        );
        assert_eq!(hal.now_ms(), 7);
        assert!(!hal.observer_overflowed());
        assert_eq!(hal.dropped_event_count(), 0);
        let event_count = hal.events().len();
        assert_eq!(hal.capabilities(), CapabilitySet::blink_mvp());
        assert_eq!(hal.now_ms(), 7);
        assert_eq!(hal.pwm_write(13, 128), Err(HalError::UnsupportedMode));
        assert_eq!(hal.events().len(), event_count);
    }

    #[test]
    fn observer_overflow_does_not_change_hal_results_or_cleanup() {
        let mut hal = FakeHal::new();
        for _ in 0..FAKE_HAL_EVENT_CAPACITY {
            hal.sleep_ms(1).unwrap();
        }
        let token = hal.gpio_open(13, GpioMode::Output).unwrap();
        assert_eq!(token, 1);
        assert_eq!(hal.now_ms(), FAKE_HAL_EVENT_CAPACITY as u32);
        assert!(hal.observer_overflowed());
        assert_eq!(hal.dropped_event_count(), 1);
        assert_eq!(hal.events().len(), FAKE_HAL_EVENT_CAPACITY);
        assert_eq!(hal.events()[0], FakeEvent::SleepMs(1));
        assert_eq!(
            hal.events()[FAKE_HAL_EVENT_CAPACITY - 1],
            FakeEvent::SleepMs(1)
        );

        hal.close_failures_remaining = 1;
        assert_eq!(hal.gpio_close(token), Err(HalError::BoardFault));
        assert_eq!(hal.gpio_close(token), Ok(()));
        assert_eq!(hal.dropped_event_count(), 3);
        let next = hal.gpio_open(12, GpioMode::Output).unwrap();
        assert_eq!(next, 2);
        assert_eq!(hal.dropped_event_count(), 4);
        assert_eq!(hal.events().len(), FAKE_HAL_EVENT_CAPACITY);
    }

    #[test]
    fn board_request_admission_matches_bounded_exhaustive_oracle() {
        let mut checked = 0usize;
        for tag in u8::MIN..=u8::MAX {
            for flags in u8::MIN..=u8::MAX {
                for request_id in [0, 1, u16::MAX] {
                    let board_only = matches!(tag, 0x02 | 0x04 | 0x09 | 0x0F | 0x11 | 0x12 | 0x13);
                    let expected = request_id != 0
                        && flags & (FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE) == 0
                        && !board_only;
                    let frame = Frame {
                        flags,
                        message_type: MessageType(tag),
                        request_id,
                        payload: &[],
                    };
                    assert_eq!(
                        is_board_request(frame),
                        expected,
                        "tag={tag:#04x} flags={flags:#04x} id={request_id}"
                    );
                    checked += 1;
                }
            }
        }
        assert_eq!(checked, 256 * 256 * 3);
    }

    #[test]
    fn rejected_program_begin_envelopes_do_not_mutate_loopback_or_outputs() {
        let mut board = Board::new();
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        let mut host_payload = [0u8; 128];
        let mut host_request = [0u8; 192];
        let mut session = HostSession::new();
        let begin = session
            .program_begin_frame(
                DEFAULT_PROGRAM_ID,
                &module[..module_len],
                &mut host_payload,
                &mut host_request,
            )
            .unwrap();
        let decoded = decode_frame(&host_request[..begin.len]).unwrap();

        board.program[..3].copy_from_slice(&[7, 8, 9]);
        board.program_len = 3;
        board.program_id = 0x1234;
        board.upload = UploadState {
            program_id: 0x1234,
            expected_len: 3,
            expected_crc32: 0xCAFE_BABE,
            received_len: 2,
            active: true,
        };
        board.fake_hal_mut().sleep_ms(55).unwrap();

        let before_program = board.program;
        let before_program_len = board.program_len;
        let before_program_id = board.program_id;
        let before_upload = board.upload;
        let before_hal = board.fake_hal().clone();
        let mut raw = [0u8; 192];
        let mut payload_out = [0xA5u8; 128];
        let mut frame_out = [0x5Au8; 192];

        for (flags, request_id) in [(FLAG_IS_RESPONSE, 7), (FLAG_IS_ERROR_RESPONSE, 7), (0, 0)] {
            let request = Frame {
                flags,
                message_type: MessageType::PROGRAM_BEGIN,
                request_id,
                payload: decoded.payload,
            };
            let raw_len = encode_frame(&request, &mut raw).unwrap();
            payload_out.fill(0xA5);
            frame_out.fill(0x5A);
            assert_eq!(
                board.handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out),
                Err(LoopbackError::InvalidRequestEnvelope)
            );
            assert!(payload_out.iter().all(|byte| *byte == 0xA5));
            assert!(frame_out.iter().all(|byte| *byte == 0x5A));
            assert_eq!(board.program, before_program);
            assert_eq!(board.program_len, before_program_len);
            assert_eq!(board.program_id, before_program_id);
            assert_eq!(board.upload, before_upload);
            assert_eq!(board.fake_hal(), &before_hal);
        }
    }

    #[test]
    fn rejected_run_envelope_does_not_run_vm_or_touch_hal() {
        let mut board = Board::new();
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        board.program[..module_len].copy_from_slice(&module[..module_len]);
        board.program_len = module_len;
        board.program_id = 0x1234;
        let mut run_payload = [0u8; 32];
        let run_len = encode_run_request(
            &RunRequest {
                program_id: 0x1234,
                flags: RUN_FLAG_RESET_VM_BEFORE_RUN,
                instruction_budget: 1000,
                time_budget_ms: 0,
            },
            &mut run_payload,
        )
        .unwrap();
        let request = Frame {
            flags: FLAG_IS_RESPONSE,
            message_type: MessageType::RUN,
            request_id: 1,
            payload: &run_payload[..run_len],
        };
        let mut raw = [0u8; 64];
        let raw_len = encode_frame(&request, &mut raw).unwrap();
        let before_hal = board.fake_hal().clone();
        let mut payload_out = [0xA5u8; 128];
        let mut frame_out = [0x5Au8; 192];
        assert_eq!(
            board.handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out),
            Err(LoopbackError::InvalidRequestEnvelope)
        );
        assert_eq!(board.fake_hal(), &before_hal);
        assert!(payload_out.iter().all(|byte| *byte == 0xA5));
        assert!(frame_out.iter().all(|byte| *byte == 0x5A));
    }

    #[test]
    fn board_only_tags_are_rejected_and_vendor_tags_reach_dispatch() {
        let mut board = Board::new();
        let mut raw = [0u8; 32];
        let mut payload_out = [0u8; 128];
        let mut frame_out = [0u8; 192];
        for tag in u8::MIN..=u8::MAX {
            let frame = Frame {
                flags: FLAG_IS_RESPONSE,
                message_type: MessageType(tag),
                request_id: 1,
                payload: &[],
            };
            let raw_len = encode_frame(&frame, &mut raw).unwrap();
            let decoded = decode_frame(&raw[..raw_len]).unwrap();
            assert_eq!(decoded.message_type.0, tag);
            assert_eq!(decoded.flags, FLAG_IS_RESPONSE);
            payload_out.fill(0xA5);
            frame_out.fill(0x5A);
            assert_eq!(
                board.handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out),
                Err(LoopbackError::InvalidRequestEnvelope)
            );
            assert!(payload_out.iter().all(|byte| *byte == 0xA5));
            assert!(frame_out.iter().all(|byte| *byte == 0x5A));
        }
        for tag in [0x02, 0x04, 0x09, 0x0F, 0x11, 0x12, 0x13] {
            let frame = Frame {
                flags: 0,
                message_type: MessageType(tag),
                request_id: 1,
                payload: &[],
            };
            let raw_len = encode_frame(&frame, &mut raw).unwrap();
            assert_eq!(
                board.handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out),
                Err(LoopbackError::InvalidRequestEnvelope)
            );
        }

        let vendor = Frame {
            flags: 0,
            message_type: MessageType(0x80),
            request_id: u16::MAX,
            payload: &[],
        };
        let raw_len = encode_frame(&vendor, &mut raw).unwrap();
        let response_len = board
            .handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out)
            .unwrap();
        let response = decode_frame(&frame_out[..response_len]).unwrap();
        let error = decode_error_payload(response.payload).unwrap();
        assert_eq!(error.code, ERROR_UNSUPPORTED_MESSAGE);
    }

    #[test]
    fn malformed_crc_precedes_request_admission() {
        let mut board = Board::new();
        let mut raw = [0u8; 32];
        let request = Frame {
            flags: FLAG_IS_RESPONSE,
            message_type: MessageType::PROGRAM_BEGIN,
            request_id: 0,
            payload: &[],
        };
        let raw_len = encode_frame(&request, &mut raw).unwrap();
        raw[raw_len - 1] ^= 0x80;
        let mut payload_out = [0u8; 128];
        let mut frame_out = [0u8; 192];
        assert_eq!(
            board.handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out),
            Err(LoopbackError::Protocol(ProtocolError::BadCrc))
        );
    }

    #[test]
    fn defaults_and_unsupported_gpio_mode_preserve_public_hal_contract() {
        let mut hal = FakeHal::default();
        assert_eq!(hal, FakeHal::new());
        assert_eq!(hal.now_ms(), 0);
        assert!(hal.events().is_empty());
        assert!(!hal.observer_overflowed());
        assert_eq!(hal.dropped_event_count(), 0);

        assert_eq!(
            BoardHal::gpio_open(&mut hal, 9, GpioMode::InputPullup),
            Err(HalError::UnsupportedMode)
        );
        assert!(hal.events().is_empty());
        assert_eq!(BoardHal::gpio_open(&mut hal, 9, GpioMode::Output), Ok(1));
        assert_eq!(
            hal.events(),
            &[FakeEvent::GpioOpen {
                pin: 9,
                mode: GpioMode::Output,
                token: 1,
            }]
        );

        let mut clock = FakeHal::new();
        BoardHal::sleep_ms(&mut clock, 13).unwrap();
        // Read through the trait: `BoardHal` has an associated constant
        // (`PIN_COUNT`), so it is used as a bound, never as `dyn BoardHal`.
        fn now<H: BoardHal>(hal: &H) -> u32 {
            hal.now_ms()
        }
        assert_eq!(now(&clock), 13);
        assert_eq!(clock.events(), &[FakeEvent::SleepMs(13)]);

        let mut board = Board::default();
        assert_eq!(board.fake_hal(), &FakeHal::new());
        let mut raw = [0u8; 16];
        let raw_len = encode_frame(
            &Frame {
                flags: 0,
                message_type: MessageType::PING,
                request_id: 7,
                payload: &[],
            },
            &mut raw,
        )
        .unwrap();
        let mut payload_out = [0u8; 16];
        let mut response = [0u8; 32];
        let response_len = board
            .handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut response)
            .unwrap();
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::PONG);
        assert_eq!(frame.request_id, 7);
        assert!(frame.payload.is_empty());
    }

    #[test]
    fn rejected_protocol_operations_return_stable_errors_without_state_changes() {
        let mut board = Board::new();
        board.fake_hal_mut().sleep_ms(13).unwrap();
        let before_hal = board.fake_hal().clone();
        let before_program = board.program;
        let before_program_len = board.program_len;
        let before_program_id = board.program_id;
        let before_upload = board.upload;

        let mut begin_payload = [0u8; 16];
        let begin_len = encode_program_begin(
            &ProgramBegin {
                program_id: 0x1234,
                format: ProgramFormat::BvmModule,
                total_len: 257,
                program_crc32: 0,
            },
            &mut begin_payload,
        )
        .unwrap();
        let mut chunk_payload = [0u8; 16];
        let chunk_len = encode_program_chunk(
            &ProgramChunk {
                program_id: 0x1234,
                offset: 0,
                bytes: &[],
            },
            &mut chunk_payload,
        )
        .unwrap();
        let mut end_payload = [0u8; 8];
        let end_len =
            encode_program_end(&ProgramEnd { program_id: 0x1234 }, &mut end_payload).unwrap();

        let mut hello_payload = [0u8; 32];
        let hello_len = encode_hello(
            &Hello {
                min_version: 2,
                max_version: 3,
                host_name: "test-host",
                host_nonce: 0xA1B2_C3D4,
            },
            &mut hello_payload,
        )
        .unwrap();
        let mut run_payload = [0u8; 32];
        let run_len = encode_run_request(
            &RunRequest {
                program_id: 0x9999,
                flags: 0,
                instruction_budget: 10,
                time_budget_ms: 0,
            },
            &mut run_payload,
        )
        .unwrap();

        let cases = [
            (MessageType::HELLO, &[][..], ERROR_INVALID_FRAME),
            (
                MessageType::HELLO,
                &hello_payload[..hello_len],
                ERROR_INVALID_FRAME,
            ),
            (
                MessageType::PROGRAM_BEGIN,
                &begin_payload[..begin_len],
                ERROR_PAYLOAD_TOO_LARGE,
            ),
            (
                MessageType::PROGRAM_CHUNK,
                &chunk_payload[..chunk_len],
                ERROR_INVALID_PROGRAM,
            ),
            (
                MessageType::PROGRAM_END,
                &end_payload[..end_len],
                ERROR_INVALID_PROGRAM,
            ),
            (
                MessageType::RUN,
                &run_payload[..run_len],
                ERROR_INVALID_PROGRAM,
            ),
            (MessageType::CAPS_QUERY, &[1u8][..], ERROR_INVALID_FRAME),
            (MessageType::STOP, &[1u8][..], ERROR_INVALID_FRAME),
            (MessageType::RESET_VM, &[1u8][..], ERROR_INVALID_FRAME),
            (MessageType::PING, &[1u8][..], ERROR_INVALID_FRAME),
        ];
        let mut raw = [0u8; 64];
        let mut payload_out = [0u8; 96];
        let mut response = [0u8; 128];
        for (offset, (message_type, payload, expected_code)) in cases.into_iter().enumerate() {
            let request_id = 40 + offset as u16;
            let raw_len = encode_frame(
                &Frame {
                    flags: 0,
                    message_type,
                    request_id,
                    payload,
                },
                &mut raw,
            )
            .unwrap();
            let response_len = board
                .handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut response)
                .unwrap();
            let frame = decode_frame(&response[..response_len]).unwrap();
            assert_eq!(frame.flags, FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE);
            assert_eq!(frame.message_type, MessageType::ERROR);
            let error = decode_error_payload(frame.payload).unwrap();
            assert_eq!(error.code, expected_code);
            assert_eq!(error.request_id, request_id);
            assert_eq!(board.fake_hal(), &before_hal);
            assert_eq!(board.program, before_program);
            assert_eq!(board.program_len, before_program_len);
            assert_eq!(board.program_id, before_program_id);
            assert_eq!(board.upload, before_upload);
        }

        let mut valid_hello = [0u8; 32];
        let valid_hello_len = encode_hello(
            &Hello {
                min_version: 1,
                max_version: 1,
                host_name: "test-host",
                host_nonce: 0xA1B2_C3D4,
            },
            &mut valid_hello,
        )
        .unwrap();
        for (offset, (message_type, payload)) in [
            (MessageType::HELLO, &valid_hello[..valid_hello_len]),
            (MessageType::CAPS_QUERY, &[][..]),
        ]
        .into_iter()
        .enumerate()
        {
            let request_id = 80 + offset as u16;
            let raw_len = encode_frame(
                &Frame {
                    flags: 0,
                    message_type,
                    request_id,
                    payload,
                },
                &mut raw,
            )
            .unwrap();
            let mut too_small_payload = [0u8; 1];
            let response_len = board
                .handle_raw_frame(&raw[..raw_len], &mut too_small_payload, &mut response)
                .unwrap();
            let frame = decode_frame(&response[..response_len]).unwrap();
            let error = decode_error_payload(frame.payload).unwrap();
            assert_eq!(frame.message_type, MessageType::ERROR);
            assert_eq!(error.code, ERROR_INVALID_FRAME);
            assert_eq!(error.message, "invalid frame");
            assert_eq!(error.request_id, request_id);
            assert_eq!(board.fake_hal(), &before_hal);
            assert_eq!(board.program, before_program);
            assert_eq!(board.program_len, before_program_len);
            assert_eq!(board.program_id, before_program_id);
            assert_eq!(board.upload, before_upload);
        }
    }

    fn handle(board: &mut Board, request: &[u8], payload: &mut [u8], response: &mut [u8]) -> usize {
        board
            .handle_raw_frame(request, payload, response)
            .expect("loopback response")
    }

    fn upload_blink(
        board: &mut Board,
        session: &mut HostSession,
        module: &[u8],
        host_payload: &mut [u8],
        request: &mut [u8],
        board_payload: &mut [u8],
        response: &mut [u8],
    ) {
        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, module, host_payload, request)
            .unwrap();
        let response_len = handle(board, &request[..begin.len], board_payload, response);
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::PROGRAM_BEGIN
        );

        let chunk = session
            .program_chunk_frame(DEFAULT_PROGRAM_ID, 0, module, host_payload, request)
            .unwrap();
        let response_len = handle(board, &request[..chunk.len], board_payload, response);
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::PROGRAM_CHUNK
        );

        let end = session
            .program_end_frame(DEFAULT_PROGRAM_ID, host_payload, request)
            .unwrap();
        let response_len = handle(board, &request[..end.len], board_payload, response);
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::PROGRAM_END
        );
    }

    #[test]
    fn public_loopback_run_stop_cycles_release_handles_past_capacity() {
        let mut board = Board::new();
        let mut session = HostSession::new();
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        let module = &module[..module_len];
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut board_payload = [0u8; 256];
        let mut response = [0u8; 320];
        upload_blink(
            &mut board,
            &mut session,
            module,
            &mut host_payload,
            &mut request,
            &mut board_payload,
            &mut response,
        );

        let mut owned_by_fake_hal = None;
        let mut observed_opens = 0usize;
        let mut observed_closes = 0usize;
        for cycle in 1u32..=300 {
            assert_eq!(
                owned_by_fake_hal, None,
                "cycle {cycle} starts with leaked HAL ownership"
            );
            board.fake_hal_mut().clear_events();
            let run = session
                .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
                .unwrap();
            let response_len = handle(
                &mut board,
                &request[..run.len],
                &mut board_payload,
                &mut response,
            );
            let frame = decode_frame(&response[..response_len]).unwrap();
            assert_eq!(frame.message_type, MessageType::RUN_REPORT);
            let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
            assert_eq!(decoder.finish(), Ok(()));
            assert_eq!(report.status, ProtocolRunStatus::Running);
            assert_eq!(report.open_handles, 1);
            let run_events = board.fake_hal().events().to_vec();
            let opened: Vec<u32> = run_events
                .iter()
                .filter_map(|event| match event {
                    FakeEvent::GpioOpen { token, .. } => Some(*token),
                    _ => None,
                })
                .collect();
            assert_eq!(opened, vec![cycle], "cycle {cycle} HAL open trace");
            observed_opens += opened.len();
            owned_by_fake_hal = opened.first().copied();

            board.fake_hal_mut().clear_events();
            let stop = session.stop_frame(&mut request).unwrap();
            let response_len = handle(
                &mut board,
                &request[..stop.len],
                &mut board_payload,
                &mut response,
            );
            let frame = decode_frame(&response[..response_len]).unwrap();
            assert_eq!(frame.message_type, MessageType::RUN_REPORT);
            let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
            assert_eq!(decoder.finish(), Ok(()));
            assert_eq!(report.status, ProtocolRunStatus::Stopped);
            assert_eq!(report.open_handles, 0);
            let closed: Vec<u32> = board
                .fake_hal()
                .events()
                .iter()
                .filter_map(|event| match event {
                    FakeEvent::GpioClose { token } => Some(*token),
                    _ => None,
                })
                .collect();
            assert_eq!(closed, vec![cycle], "cycle {cycle} HAL close trace");
            observed_closes += closed.len();
            assert_eq!(owned_by_fake_hal.take(), Some(cycle));
            assert!(board.fake_hal().events().len() <= FAKE_HAL_EVENT_CAPACITY);
        }

        assert_eq!(owned_by_fake_hal, None);
        assert_eq!(observed_opens, 300);
        assert_eq!(observed_closes, 300);
        assert!(!board.fake_hal().observer_overflowed());
        assert_eq!(board.fake_hal().dropped_event_count(), 0);
    }

    /// "Open, keep" twice: the second run's open of the kept pin is
    /// refused with the device's kept-handle words, the fault releases the
    /// kept handle, and a third run opens the pin again. A run that takes
    /// its own pin twice, with nothing kept, is plain "resource busy".
    #[test]
    fn a_reopen_of_a_kept_pin_is_told_why_it_is_busy() {
        let module_of = |ops: &[board_vm_ir::Op]| {
            let mut code = Vec::new();
            for &op in ops {
                let mut buffer = [0u8; 8];
                let len = board_vm_ir::encode_op(op, &mut buffer).unwrap();
                code.extend_from_slice(&buffer[..len]);
            }
            let mut module = board_vm_ir::MODULE_MAGIC.to_vec();
            module.extend([board_vm_ir::MODULE_VERSION, 0, 2, 0, code.len() as u8]);
            module.extend_from_slice(&code);
            module.push(0);
            module
        };
        let open_drop = [
            board_vm_ir::Op::PushU16(13),
            board_vm_ir::Op::PushU8(1),
            board_vm_ir::Op::CallU16(board_vm_ir::CAP_GPIO_OPEN),
            board_vm_ir::Op::Drop,
        ];
        let once = module_of(&[&open_drop[..], &[board_vm_ir::Op::Halt]].concat());
        let twice = module_of(&[&open_drop[..], &open_drop[..], &[board_vm_ir::Op::Halt]].concat());

        // Upload with one session, run the stored program (no new upload:
        // PROGRAM_BEGIN would release what was kept) with another.
        fn upload(board: &mut Board, module: &[u8]) {
            let (mut host_payload, mut request) = ([0u8; 128], [0u8; 192]);
            let (mut board_payload, mut response) = ([0u8; 256], [0u8; 320]);
            upload_blink(
                board,
                &mut HostSession::new(),
                module,
                &mut host_payload,
                &mut request,
                &mut board_payload,
                &mut response,
            );
        }
        fn run(board: &mut Board, flags: u8) -> Result<ProtocolRunStatus, (u16, String)> {
            let (mut host_payload, mut request) = ([0u8; 128], [0u8; 192]);
            let (mut board_payload, mut response) = ([0u8; 256], [0u8; 320]);
            let run = HostSession::new()
                .run_frame(
                    DEFAULT_PROGRAM_ID,
                    flags,
                    100,
                    0,
                    &mut host_payload,
                    &mut request,
                )
                .unwrap();
            let len = handle(
                board,
                &request[..run.len],
                &mut board_payload,
                &mut response,
            );
            let frame = decode_frame(&response[..len]).unwrap();
            if frame.message_type == MessageType::ERROR {
                let error = decode_error_payload(frame.payload).unwrap();
                Err((error.code, error.message.to_string()))
            } else {
                Ok(decode_run_report_header(frame.payload).unwrap().0.status)
            }
        }

        // The words are the device's and the loopback's alike; each crate pins them.
        assert_eq!(
            KEPT_BUSY_MESSAGE,
            "resource busy while kept handles or outputs are held: STOP, RESET_VM or close them"
        );
        let keep = RUN_FLAG_KEEP_HANDLES_AFTER_RUN;
        let mut board = Board::new();
        upload(&mut board, &once);
        assert_eq!(run(&mut board, keep), Ok(ProtocolRunStatus::Halted));
        assert!(board.runtime.holds_resources());
        assert_eq!(
            run(&mut board, keep),
            Err((ERROR_INVALID_PROGRAM, KEPT_BUSY_MESSAGE.to_string()))
        );
        assert!(
            !board.runtime.holds_resources(),
            "the fault released the kept pin"
        );
        assert_eq!(run(&mut board, keep), Ok(ProtocolRunStatus::Halted));

        // A run that leaves a value on the stack: the next one, without a
        // reset, is told how deep the stack is, as the device tells it.
        let leaves = module_of(&[board_vm_ir::Op::PushU8(1), board_vm_ir::Op::Halt]);
        let mut left = Board::new();
        upload(&mut left, &leaves);
        assert_eq!(run(&mut left, keep), Ok(ProtocolRunStatus::Halted));
        assert_eq!(
            run(&mut left, keep),
            Err((
                ERROR_INVALID_PROGRAM,
                "entry stack depth 1, expected 0 \
                 (a kept handle is still on the stack; reset first)"
                    .to_string()
            ))
        );

        let mut fresh = Board::new();
        upload(&mut fresh, &twice);
        assert_eq!(
            run(&mut fresh, 0),
            Err((ERROR_INVALID_PROGRAM, "resource busy".to_string()))
        );
    }

    /// PROGRAM_BEGIN releases what the old program holds, even what a halt
    /// with keep left open, as the device does (BVM22's release table: a
    /// new upload discards the old program's resources).
    #[test]
    fn program_begin_releases_handles_a_halt_kept() {
        let mut code = Vec::new();
        for op in [
            board_vm_ir::Op::PushU16(13),
            board_vm_ir::Op::PushU8(1),
            board_vm_ir::Op::CallU16(board_vm_ir::CAP_GPIO_OPEN),
            board_vm_ir::Op::Halt,
        ] {
            let mut buffer = [0u8; 8];
            let len = board_vm_ir::encode_op(op, &mut buffer).unwrap();
            code.extend_from_slice(&buffer[..len]);
        }
        let mut module = board_vm_ir::MODULE_MAGIC.to_vec();
        module.extend([board_vm_ir::MODULE_VERSION, 0, 2, 0, code.len() as u8]);
        module.extend_from_slice(&code);
        module.push(0);

        let mut board = Board::new();
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut board_payload = [0u8; 256];
        let mut response = [0u8; 320];
        upload_blink(
            &mut board,
            &mut session,
            &module,
            &mut host_payload,
            &mut request,
            &mut board_payload,
            &mut response,
        );
        let run = session
            .run_frame(
                DEFAULT_PROGRAM_ID,
                RUN_FLAG_KEEP_HANDLES_AFTER_RUN,
                100,
                0,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        let response_len = handle(
            &mut board,
            &request[..run.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        let (report, _) = decode_run_report_header(frame.payload).unwrap();
        assert_eq!(report.status, ProtocolRunStatus::Halted);
        assert_eq!(report.open_handles, 1);
        let closes = |board: &Board| {
            board
                .fake_hal()
                .events()
                .iter()
                .filter(|event| matches!(event, FakeEvent::GpioClose { .. }))
                .count()
        };
        assert_eq!(closes(&board), 0, "keep left the handle open");

        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, &module, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut board,
            &request[..begin.len],
            &mut board_payload,
            &mut response,
        );
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::PROGRAM_BEGIN
        );
        assert_eq!(closes(&board), 1, "PROGRAM_BEGIN released the kept handle");
        assert!(!board.runtime.holds_resources());
    }

    #[test]
    fn public_loopback_stop_and_reset_retry_bounded_close_failures() {
        let mut board = Board::new();
        let mut session = HostSession::new();
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        let module = &module[..module_len];
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut board_payload = [0u8; 256];
        let mut response = [0u8; 320];
        upload_blink(
            &mut board,
            &mut session,
            module,
            &mut host_payload,
            &mut request,
            &mut board_payload,
            &mut response,
        );

        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut board,
            &request[..run.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
        assert_eq!(decoder.finish(), Ok(()));
        assert_eq!(report.open_handles, 1);
        let owned_by_fake_hal = board
            .fake_hal()
            .events()
            .iter()
            .find_map(|event| match event {
                FakeEvent::GpioOpen { token, .. } => Some(*token),
                _ => None,
            });
        assert_eq!(owned_by_fake_hal, Some(1));
        board.fake_hal_mut().close_failures_remaining = 3;

        let stop = session.stop_frame(&mut request).unwrap();
        let response_len = handle(
            &mut board,
            &request[..stop.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::ERROR);
        assert_eq!(
            decode_error_payload(frame.payload).unwrap().code,
            ERROR_BOARD_FAULT
        );
        assert_eq!(
            owned_by_fake_hal,
            Some(1),
            "a failed STOP close leaves the HAL owner live"
        );
        assert_eq!(
            board
                .fake_hal()
                .events()
                .iter()
                .filter(|event| matches!(event, FakeEvent::GpioClose { token: 1 }))
                .count(),
            1
        );

        let blocked_run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut board,
            &request[..blocked_run.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::ERROR);
        assert_eq!(
            decode_error_payload(frame.payload).unwrap().code,
            ERROR_BOARD_FAULT
        );
        assert_eq!(
            board
                .fake_hal()
                .events()
                .iter()
                .filter(|event| matches!(event, FakeEvent::GpioOpen { .. }))
                .count(),
            1,
            "quarantined run must not acquire another resource"
        );

        // STOP's release failed, and so did the blocked RUN's (it asks for
        // a reset before it runs): the fault-stop hook ran for each.
        assert_eq!(board.fake_hal().fault_stops(), 2);

        // RESET_VM's release fails too: the fault-stop hook runs, the
        // runtime forgets the pin, and the VM is reset all the same.
        let reset = session.reset_vm_frame(&mut request).unwrap();
        let response_len = handle(
            &mut board,
            &request[..reset.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::RESET_VM);
        assert!(frame.payload.is_empty());
        assert_eq!(board.fake_hal().fault_stops(), 4, "release, then abandon");
        let close_tokens: Vec<u32> = board
            .fake_hal()
            .events()
            .iter()
            .filter_map(|event| match event {
                FakeEvent::GpioClose { token } => Some(*token),
                _ => None,
            })
            .collect();
        assert_eq!(close_tokens, vec![1; 3]);

        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut board,
            &request[..run.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
        assert_eq!(decoder.finish(), Ok(()));
        assert_eq!(report.open_handles, 1);
        let stop = session.stop_frame(&mut request).unwrap();
        let response_len = handle(
            &mut board,
            &request[..stop.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
        assert_eq!(decoder.finish(), Ok(()));
        assert_eq!(report.status, ProtocolRunStatus::Stopped);
        assert_eq!(report.open_handles, 0);
        assert_eq!(
            board
                .fake_hal()
                .events()
                .iter()
                .filter(|event| matches!(event, FakeEvent::GpioOpen { .. }))
                .count(),
            2
        );
        assert_eq!(
            board
                .fake_hal()
                .events()
                .iter()
                .filter(|event| matches!(event, FakeEvent::GpioClose { .. }))
                .count(),
            4
        );
    }

    #[test]
    fn hello_and_caps_round_trip() {
        let mut board = Board::new();
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 96];
        let mut request = [0u8; 128];
        let mut board_payload = [0u8; 256];
        let mut response = [0u8; 320];

        let hello = session
            .hello_frame("test-host", 0xCAFE_BABE, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut board,
            &request[..hello.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.flags, FLAG_IS_RESPONSE);
        assert_eq!(frame.message_type, MessageType::HELLO_ACK);
        assert_eq!(frame.request_id, hello.request_id);
        let hello_ack = decode_hello_ack(frame.payload).unwrap();
        assert_eq!(hello_ack.selected_version, 1);
        assert_eq!(hello_ack.board_name, LOOPBACK_BOARD_ID);
        assert_eq!(hello_ack.runtime_name, LOOPBACK_RUNTIME_ID);
        assert_eq!(hello_ack.host_nonce, 0xCAFE_BABE);
        assert_eq!(hello_ack.board_nonce, LOOPBACK_BOARD_NONCE);

        let caps = session.caps_query_frame(&mut request).unwrap();
        let response_len = handle(
            &mut board,
            &request[..caps.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::CAPS_REPORT);
        assert_eq!(frame.request_id, caps.request_id);
        let (header, mut decoder) = decode_caps_report_header(frame.payload).unwrap();
        assert_eq!(header.board_id, LOOPBACK_BOARD_ID);
        assert_eq!(header.runtime_id, LOOPBACK_RUNTIME_ID);
        assert_eq!(header.max_program_bytes, 256);
        assert_eq!(header.max_stack_values, 8);
        assert_eq!(header.max_handles, 8);
        assert!(!header.supports_store_program);
        assert_eq!(header.capability_count, 6);
        let first = decoder.read_capability_descriptor().unwrap();
        assert_eq!(first.id, CAP_GPIO_OPEN);
        assert_eq!(first.name, "gpio.open");
        for _ in 1..header.capability_count {
            decoder.read_capability_descriptor().unwrap();
        }
        assert_eq!(decoder.finish(), Ok(()));
    }

    #[test]
    fn uploads_runs_and_stops_blink_program() {
        let mut board = Board::new();
        let mut session = HostSession::new();
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        let module = &module[..module_len];
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut board_payload = [0u8; 256];
        let mut response = [0u8; 320];

        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, module, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut board,
            &request[..begin.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::PROGRAM_BEGIN);
        assert_eq!(frame.request_id, begin.request_id);

        let chunk = session
            .program_chunk_frame(
                DEFAULT_PROGRAM_ID,
                0,
                module,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        let response_len = handle(
            &mut board,
            &request[..chunk.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::PROGRAM_CHUNK);
        assert_eq!(frame.request_id, chunk.request_id);

        let end = session
            .program_end_frame(DEFAULT_PROGRAM_ID, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut board,
            &request[..end.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::PROGRAM_END);
        assert_eq!(frame.request_id, end.request_id);

        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut board,
            &request[..run.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::RUN_REPORT);
        assert_eq!(frame.request_id, run.request_id);
        let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
        assert_eq!(decoder.finish(), Ok(()));
        assert_eq!(report.program_id, DEFAULT_PROGRAM_ID);
        assert_eq!(report.status, ProtocolRunStatus::Running);
        assert!(report.instructions_executed > 0);
        assert!(report.elapsed_ms >= 500);
        assert_eq!(report.open_handles, 1);
        assert_eq!(
            &board.fake_hal().events()[..5],
            &[
                FakeEvent::GpioOpen {
                    pin: 13,
                    mode: GpioMode::Output,
                    token: 1
                },
                FakeEvent::GpioWrite {
                    token: 1,
                    level: Level::High
                },
                FakeEvent::SleepMs(250),
                FakeEvent::GpioWrite {
                    token: 1,
                    level: Level::Low
                },
                FakeEvent::SleepMs(250),
            ]
        );

        let ping = session.ping_frame(&mut request).unwrap();
        let response_len = handle(
            &mut board,
            &request[..ping.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::PONG);
        assert_eq!(frame.request_id, ping.request_id);
        assert!(frame.payload.is_empty());

        let stop = session.stop_frame(&mut request).unwrap();
        let response_len = handle(
            &mut board,
            &request[..stop.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::RUN_REPORT);
        let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
        assert_eq!(decoder.finish(), Ok(()));
        assert_eq!(report.status, ProtocolRunStatus::Stopped);
        assert_eq!(report.open_handles, 0);
    }

    #[test]
    fn reports_error_for_bad_upload_crc() {
        let mut board = Board::new();
        let mut session = HostSession::new();
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        let mut corrupt_module = module;
        corrupt_module[10] ^= 0x01;
        let module = &module[..module_len];
        let corrupt_module = &corrupt_module[..module_len];
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut board_payload = [0u8; 256];
        let mut response = [0u8; 320];

        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, module, &mut host_payload, &mut request)
            .unwrap();
        handle(
            &mut board,
            &request[..begin.len],
            &mut board_payload,
            &mut response,
        );
        let chunk = session
            .program_chunk_frame(
                DEFAULT_PROGRAM_ID,
                0,
                corrupt_module,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        handle(
            &mut board,
            &request[..chunk.len],
            &mut board_payload,
            &mut response,
        );
        let end = session
            .program_end_frame(DEFAULT_PROGRAM_ID, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut board,
            &request[..end.len],
            &mut board_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.flags, FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE);
        assert_eq!(frame.message_type, MessageType::ERROR);
        let error = decode_error_payload(frame.payload).unwrap();
        assert_eq!(error.code, ERROR_INVALID_PROGRAM);
        assert_eq!(error.request_id, end.request_id);
    }

    fn ping_fixture_row(case: &str) -> Vec<&'static str> {
        const TSV: &str =
            include_str!("../../../../fixtures/board-vm/protocol/v1/ping-session.tsv");
        TSV.lines()
            .skip(1)
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .find(|columns| columns[0] == case)
            .expect("fixture case exists")
    }

    fn ping_hex(value: &str) -> Vec<u8> {
        if value == "-" || value.is_empty() {
            return Vec::new();
        }
        let (pairs, remainder) = value.as_bytes().as_chunks::<2>();
        assert!(remainder.is_empty(), "odd-length fixture hex");
        pairs
            .iter()
            .map(|pair| {
                let digit = |b: u8| match b {
                    b'0'..=b'9' => b - b'0',
                    b'a'..=b'f' => b - b'a' + 10,
                    b'A'..=b'F' => b - b'A' + 10,
                    _ => panic!("non-hex fixture byte"),
                };
                digit(pair[0]) << 4 | digit(pair[1])
            })
            .collect()
    }

    #[test]
    fn ping_session_fixture_drives_loopback_wire_endpoint_and_state_controls() {
        for case in [
            "legacy_empty",
            "nonce_nonzero",
            "nonce_zero",
            "invalid_len_1",
            "invalid_len_2",
            "invalid_len_3",
            "invalid_len_5",
            "zero_id_invalid_payload",
            "response_flag_invalid_payload",
        ] {
            let row = ping_fixture_row(case);
            assert_eq!(row.len(), 16, "{case}: fixture column count");
            assert_eq!(row[1], "device+loopback", "{case}: endpoint");
            let request_wire = ping_hex(row[3]);
            let mut board = Board::default();
            board.program[..HALT.len()].copy_from_slice(HALT);
            board.program_len = HALT.len();
            board.program_id = 0x1234;
            let program_before = board.program;
            let program_len_before = board.program_len;
            let program_id_before = board.program_id;
            let hal_before = board.fake_hal().clone();
            let mut raw_request = [0u8; 512];
            let request_len = decode_wire_frame(&request_wire, &mut raw_request).unwrap();
            let mut payload = [0u8; 512];
            let mut raw_response = [0u8; 768];
            let result = board.handle_raw_frame(
                &raw_request[..request_len],
                &mut payload,
                &mut raw_response,
            );
            if row[4].is_empty() {
                assert!(
                    result.is_err(),
                    "{case}: envelope rejection must not respond"
                );
            } else {
                let response_len = result.expect("admitted PING response");
                let mut wire_response = [0u8; 1024];
                let wire_len =
                    encode_wire_frame(&raw_response[..response_len], &mut wire_response).unwrap();
                assert_eq!(
                    &wire_response[..wire_len],
                    ping_hex(row[8]).as_slice(),
                    "{case}: literal response wire"
                );
                let frame = decode_frame(&raw_response[..response_len]).unwrap();
                assert_eq!(frame.request_id, 0x2140, "{case}: response id");
                if row[4] == "PONG" {
                    assert_eq!(frame.flags, 0x02);
                    assert_eq!(frame.message_type, MessageType::PONG);
                    assert_eq!(frame.payload, ping_hex(row[7]).as_slice());
                } else {
                    assert_eq!(frame.flags, 0x06);
                    assert_eq!(frame.message_type, MessageType::ERROR);
                    let error = decode_error_payload(frame.payload).unwrap();
                    assert_eq!(error.request_id, 0x2140);
                    assert_eq!(error.code, ERROR_INVALID_FRAME);
                    assert_eq!(error.program_id, NO_PROGRAM_ID);
                    assert_eq!(error.bytecode_offset, NO_BYTECODE_OFFSET);
                    assert_eq!(error.message, "invalid frame");
                }
            }
            assert_eq!(
                board.program, program_before,
                "{case}: complete program buffer"
            );
            assert_eq!(
                board.program_len, program_len_before,
                "{case}: program length"
            );
            assert_eq!(board.program_id, program_id_before, "{case}: program id");
            assert_eq!(board.fake_hal(), &hal_before, "{case}: full fake HAL state");
        }
    }

    #[test]
    fn loopback_ping_admitted_lengths_are_exactly_empty_or_four() {
        let mut board = Board::default();
        board.program[..HALT.len()].copy_from_slice(HALT);
        board.program_len = HALT.len();
        board.program_id = 0x1234;
        let program_before = board.program;
        let program_len_before = board.program_len;
        let hal_before = board.fake_hal().clone();
        for len in 0..=256 {
            let payload: Vec<u8> = (0..len).map(|i| 0xA0u8.wrapping_add(i as u8)).collect();
            let mut request = [0u8; 512];
            let request_len = encode_frame(
                &Frame {
                    flags: 0x01,
                    message_type: MessageType::PING,
                    request_id: 0x2140,
                    payload: &payload,
                },
                &mut request,
            )
            .unwrap();
            let mut payload_out = [0u8; 512];
            let mut response = [0u8; 768];
            let response_len = board
                .handle_raw_frame(&request[..request_len], &mut payload_out, &mut response)
                .unwrap();
            let frame = decode_frame(&response[..response_len]).unwrap();
            if len == 0 || len == 4 {
                assert_eq!(
                    frame.message_type,
                    MessageType::PONG,
                    "payload length {len}: expected PONG"
                );
                assert_eq!(frame.flags, 0x02);
                assert_eq!(frame.payload, payload.as_slice());
            } else {
                assert_eq!(
                    frame.message_type,
                    MessageType::ERROR,
                    "payload length {len}: expected ERROR"
                );
                assert_eq!(frame.flags, 0x06);
                let error = decode_error_payload(frame.payload).unwrap();
                assert_eq!(error.code, ERROR_INVALID_FRAME);
                assert_eq!(error.program_id, NO_PROGRAM_ID);
                assert_eq!(error.bytecode_offset, NO_BYTECODE_OFFSET);
                assert_eq!(error.message, "invalid frame");
            }
            assert_eq!(board.program, program_before);
            assert_eq!(board.program_len, program_len_before);
            assert_eq!(board.program_id, 0x1234);
            assert_eq!(board.fake_hal(), &hal_before);
        }
        let mut nonce = [0x12, 0x34, 0x56, 0x78];
        for position in 0..4 {
            for value in u8::MIN..=u8::MAX {
                nonce[position] = value;
                let mut request = [0u8; 128];
                let request_len = encode_frame(
                    &Frame {
                        flags: 0x01,
                        message_type: MessageType::PING,
                        request_id: 0x2140,
                        payload: &nonce,
                    },
                    &mut request,
                )
                .unwrap();
                let mut payload_out = [0u8; 512];
                let mut response = [0u8; 768];
                let response_len = board
                    .handle_raw_frame(&request[..request_len], &mut payload_out, &mut response)
                    .unwrap();
                let frame = decode_frame(&response[..response_len]).unwrap();
                assert_eq!(frame.message_type, MessageType::PONG);
                assert_eq!(frame.flags, 0x02);
                assert_eq!(frame.payload, nonce.as_slice());
                assert_eq!(board.program, program_before);
                assert_eq!(board.program_len, program_len_before);
                assert_eq!(board.program_id, 0x1234);
                assert_eq!(board.fake_hal(), &hal_before);
            }
            nonce[position] = [0x12, 0x34, 0x56, 0x78][position];
        }
    }
}
