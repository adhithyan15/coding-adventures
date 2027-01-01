use board_vm_host::{
    crc32_ieee, write_blink_module, BlinkProgram, HostError, HostSession, DEFAULT_HOST_NAME,
};
use board_vm_protocol::{
    decode_caps_report_header, decode_error_payload, decode_frame, decode_hello_ack,
    decode_program_begin, decode_program_chunk, decode_program_end, decode_run_report_header,
    ErrorPayload, HelloAck, MessageType, ProgramBegin, ProgramChunk, ProgramEnd, ProgramFormat,
    ProtocolError, RunReportHeader, RunStatus, Value, CAP_FLAG_BYTECODE_CALLABLE,
    FLAG_IS_ERROR_RESPONSE, FLAG_IS_RESPONSE, FLAG_RESPONSE_REQUIRED, PROTOCOL_VERSION,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportError {
    Io,
    ResponseTooLarge,
}

pub trait RawFrameTransport {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    Host(HostError),
    Protocol(ProtocolError),
    Transport(TransportError),
    Board(BoardError),
    UnexpectedMessage {
        expected: MessageType,
        actual: MessageType,
    },
    RequestIdMismatch {
        expected: u16,
        actual: u16,
    },
    /// A response carried the correct response marker plus an unsupported
    /// request-side flag. `ClientError` is exhaustive today, so adding this
    /// variant is a source-compatibility change for exhaustive downstream
    /// matches; callers should generally match the relevant variants with a
    /// wildcard when they need forward compatibility.
    ResponseFlagsMismatch {
        expected: u8,
        actual: u8,
    },
    ResponseNotMarked,
    ResponseLengthOutOfBounds {
        reported: usize,
        capacity: usize,
    },
    ErrorResponseNotMarked,
    ErrorResponseWrongType {
        actual: MessageType,
    },
    ErrorPayloadRequestIdMismatch {
        expected: u16,
        actual: u16,
    },
    /// The HELLO_ACK echoed a host nonce different from the outstanding HELLO.
    HelloNonceMismatch {
        expected: u32,
        actual: u32,
    },
    RunReturnCountNotRepresentable {
        declared: u32,
    },
    RunReturnCountExceedsPayload {
        declared: u32,
        remaining_bytes: usize,
    },
    RunReturnAllocationFailed,
}

impl From<HostError> for ClientError {
    fn from(value: HostError) -> Self {
        Self::Host(value)
    }
}

impl From<ProtocolError> for ClientError {
    fn from(value: ProtocolError) -> Self {
        Self::Protocol(value)
    }
}

impl From<TransportError> for ClientError {
    fn from(value: TransportError) -> Self {
        Self::Transport(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardError {
    pub code: u16,
    pub request_id: u16,
    pub program_id: u16,
    pub bytecode_offset: u32,
    pub message: String,
}

impl From<ErrorPayload<'_>> for BoardError {
    fn from(value: ErrorPayload<'_>) -> Self {
        Self {
            code: value.code,
            request_id: value.request_id,
            program_id: value.program_id,
            bytecode_offset: value.bytecode_offset,
            message: value.message.to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelloAckInfo {
    pub selected_version: u8,
    pub board_name: String,
    pub runtime_name: String,
    pub host_nonce: u32,
    pub board_nonce: u32,
    pub max_frame_payload: u16,
}

impl From<HelloAck<'_>> for HelloAckInfo {
    fn from(value: HelloAck<'_>) -> Self {
        Self {
            selected_version: value.selected_version,
            board_name: value.board_name.to_owned(),
            runtime_name: value.runtime_name.to_owned(),
            host_nonce: value.host_nonce,
            board_nonce: value.board_nonce,
            max_frame_payload: value.max_frame_payload,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityInfo {
    pub id: u16,
    pub version: u8,
    pub flags: u16,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardDescriptorInfo {
    pub board_id: String,
    pub runtime_id: String,
    pub max_program_bytes: u32,
    pub max_stack_values: u8,
    pub max_handles: u8,
    pub supports_store_program: bool,
    pub capabilities: Vec<CapabilityInfo>,
}

/// Why the advertised descriptor cannot satisfy a bytecode call requirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityRequirementError {
    Missing { id: u16 },
    Ambiguous { id: u16 },
    NotCallable { id: u16, flags: u16 },
    VersionMismatch { id: u16, expected: u8, actual: u8 },
}

impl BoardDescriptorInfo {
    /// Find the unique advertised bytecode capability at the requested version.
    ///
    /// Count every row with this ID before checking the flags and version, so
    /// a matching row cannot hide a conflicting advertisement. The raw report
    /// remains available unchanged. This lookup checks only the advertisement.
    pub fn require_callable(
        &self,
        id: u16,
        version: u8,
    ) -> Result<&CapabilityInfo, CapabilityRequirementError> {
        let mut matching = self
            .capabilities
            .iter()
            .filter(|capability| capability.id == id);
        let capability = matching
            .next()
            .ok_or(CapabilityRequirementError::Missing { id })?;
        if matching.next().is_some() {
            return Err(CapabilityRequirementError::Ambiguous { id });
        }
        if capability.flags & CAP_FLAG_BYTECODE_CALLABLE == 0 {
            return Err(CapabilityRequirementError::NotCallable {
                id,
                flags: capability.flags,
            });
        }
        if capability.version != version {
            return Err(CapabilityRequirementError::VersionMismatch {
                id,
                expected: version,
                actual: capability.version,
            });
        }
        Ok(capability)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadReport {
    pub program_id: u16,
    pub total_len: u32,
    pub program_crc32: u32,
}

impl From<ProgramBegin> for UploadReport {
    fn from(value: ProgramBegin) -> Self {
        Self {
            program_id: value.program_id,
            total_len: value.total_len,
            program_crc32: value.program_crc32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkReport {
    pub program_id: u16,
    pub offset: u32,
    pub len: usize,
}

impl From<ProgramChunk<'_>> for ChunkReport {
    fn from(value: ProgramChunk<'_>) -> Self {
        Self {
            program_id: value.program_id,
            offset: value.offset,
            len: value.bytes.len(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramEndReport {
    pub program_id: u16,
}

impl From<ProgramEnd> for ProgramEndReport {
    fn from(value: ProgramEnd) -> Self {
        Self {
            program_id: value.program_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunValue {
    Unit,
    Bool(bool),
    U8(u8),
    U16(u16),
    U32(u32),
    I16(i16),
    Handle(u16),
    Bytes(Vec<u8>),
    String(String),
}

impl From<Value<'_>> for RunValue {
    fn from(value: Value<'_>) -> Self {
        match value {
            Value::Unit => Self::Unit,
            Value::Bool(value) => Self::Bool(value),
            Value::U8(value) => Self::U8(value),
            Value::U16(value) => Self::U16(value),
            Value::U32(value) => Self::U32(value),
            Value::I16(value) => Self::I16(value),
            Value::Handle(value) => Self::Handle(value),
            Value::Bytes(value) => Self::Bytes(value.to_vec()),
            Value::String(value) => Self::String(value.to_owned()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReportInfo {
    pub program_id: u16,
    pub status: RunStatus,
    pub instructions_executed: u32,
    pub elapsed_ms: u32,
    pub stack_depth: u8,
    pub open_handles: u8,
    pub returns: Vec<RunValue>,
}

impl From<RunReportHeader> for RunReportInfo {
    fn from(value: RunReportHeader) -> Self {
        Self {
            program_id: value.program_id,
            status: value.status,
            instructions_executed: value.instructions_executed,
            elapsed_ms: value.elapsed_ms,
            stack_depth: value.stack_depth,
            open_handles: value.open_handles,
            returns: Vec::new(),
        }
    }
}

pub struct BoardVmClient<
    T,
    const PAYLOAD_BYTES: usize = 512,
    const REQUEST_BYTES: usize = 768,
    const RESPONSE_BYTES: usize = 768,
> {
    transport: T,
    session: HostSession,
    peer_payload_limit: Option<u16>,
    payload: [u8; PAYLOAD_BYTES],
    request: [u8; REQUEST_BYTES],
    response: [u8; RESPONSE_BYTES],
}

impl<T, const PAYLOAD_BYTES: usize, const REQUEST_BYTES: usize, const RESPONSE_BYTES: usize>
    BoardVmClient<T, PAYLOAD_BYTES, REQUEST_BYTES, RESPONSE_BYTES>
where
    T: RawFrameTransport,
{
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            session: HostSession::new(),
            peer_payload_limit: None,
            payload: [0; PAYLOAD_BYTES],
            request: [0; REQUEST_BYTES],
            response: [0; RESPONSE_BYTES],
        }
    }

    pub fn into_transport(self) -> T {
        self.transport
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn hello(&mut self, host_nonce: u32) -> Result<HelloAckInfo, ClientError> {
        self.hello_with_name(DEFAULT_HOST_NAME, host_nonce)
    }

    pub fn hello_with_name(
        &mut self,
        host_name: &str,
        host_nonce: u32,
    ) -> Result<HelloAckInfo, ClientError> {
        let written = self.session.hello_frame(
            host_name,
            host_nonce,
            &mut self.payload,
            &mut self.request,
        )?;
        let payload =
            self.exchange_checked(written.request_id, written.len, MessageType::HELLO_ACK)?;
        let hello_ack = decode_hello_ack(payload)?;
        if hello_ack.selected_version != PROTOCOL_VERSION {
            return Err(ClientError::Protocol(ProtocolError::UnsupportedVersion(
                hello_ack.selected_version,
            )));
        }
        if hello_ack.host_nonce != host_nonce {
            return Err(ClientError::HelloNonceMismatch {
                expected: host_nonce,
                actual: hello_ack.host_nonce,
            });
        }
        let info: HelloAckInfo = hello_ack.into();
        self.peer_payload_limit = Some(info.max_frame_payload);
        Ok(info)
    }

    pub fn query_caps(&mut self) -> Result<BoardDescriptorInfo, ClientError> {
        let written = self.session.caps_query_frame(&mut self.request)?;
        let payload =
            self.exchange_checked(written.request_id, written.len, MessageType::CAPS_REPORT)?;
        let (header, mut decoder) = decode_caps_report_header(payload)?;
        let mut capabilities = Vec::new();
        for _ in 0..header.capability_count {
            let capability = decoder.read_capability_descriptor()?;
            capabilities.push(CapabilityInfo {
                id: capability.id,
                version: capability.version,
                flags: capability.flags,
                name: capability.name.to_owned(),
            });
        }
        decoder.finish()?;
        Ok(BoardDescriptorInfo {
            board_id: header.board_id.to_owned(),
            runtime_id: header.runtime_id.to_owned(),
            max_program_bytes: header.max_program_bytes,
            max_stack_values: header.max_stack_values,
            max_handles: header.max_handles,
            supports_store_program: header.supports_store_program,
            capabilities,
        })
    }

    pub fn upload_program(
        &mut self,
        program_id: u16,
        module: &[u8],
    ) -> Result<UploadReport, ClientError> {
        // PROGRAM_CHUNK echoes its bytes, so each frame must fit both raw
        // buffers, the local payload buffer and the HELLO payload budget.
        let wire_limit = REQUEST_BYTES.min(RESPONSE_BYTES);
        let payload_limit = PAYLOAD_BYTES.min(
            self.peer_payload_limit
                .map(usize::from)
                .unwrap_or(usize::MAX),
        );
        let leb_len = |n: usize| ((usize::BITS - n.leading_zeros()).max(1).div_ceil(7)) as usize;
        let mut chunk_bytes = module
            .len()
            .min(payload_limit)
            .min(wire_limit)
            .min(u32::MAX as usize);
        while chunk_bytes > 0 {
            // program ID, offset, byte-vector length, and the bytes
            let payload_bytes = 6 + leb_len(chunk_bytes) + chunk_bytes;
            // fixed raw header, payload length, payload, and CRC
            let raw_bytes = 7 + leb_len(payload_bytes) + payload_bytes;
            if payload_bytes <= payload_limit && raw_bytes <= wire_limit {
                break;
            }
            chunk_bytes -= 1;
        }
        if chunk_bytes == 0 && !module.is_empty() {
            return Err(ClientError::Protocol(ProtocolError::OutputTooSmall));
        }
        let written = self.session.program_begin_frame(
            program_id,
            module,
            &mut self.payload,
            &mut self.request,
        )?;
        let payload =
            self.exchange_checked(written.request_id, written.len, MessageType::PROGRAM_BEGIN)?;
        let begin = decode_program_begin(payload)?;
        // program_begin_frame already rejects lengths above u32::MAX.
        let expected_begin = ProgramBegin {
            program_id,
            format: ProgramFormat::BvmModule,
            total_len: module.len() as u32,
            program_crc32: crc32_ieee(module),
        };
        if begin != expected_begin {
            return Err(ClientError::UnexpectedMessage {
                expected: MessageType::PROGRAM_BEGIN,
                actual: MessageType::PROGRAM_BEGIN,
            });
        }

        let mut offset = 0u32;
        for bytes in module.chunks(chunk_bytes.max(1)) {
            let written = self.session.program_chunk_frame(
                program_id,
                offset,
                bytes,
                &mut self.payload,
                &mut self.request,
            )?;
            let payload =
                self.exchange_checked(written.request_id, written.len, MessageType::PROGRAM_CHUNK)?;
            let chunk = decode_program_chunk(payload)?;
            if chunk.program_id != program_id || chunk.offset != offset || chunk.bytes != bytes {
                return Err(ClientError::UnexpectedMessage {
                    expected: MessageType::PROGRAM_CHUNK,
                    actual: MessageType::PROGRAM_CHUNK,
                });
            }
            offset += bytes.len() as u32;
        }

        let written =
            self.session
                .program_end_frame(program_id, &mut self.payload, &mut self.request)?;
        let payload =
            self.exchange_checked(written.request_id, written.len, MessageType::PROGRAM_END)?;
        let end = decode_program_end(payload)?;
        if end.program_id != program_id {
            return Err(ClientError::UnexpectedMessage {
                expected: MessageType::PROGRAM_END,
                actual: MessageType::PROGRAM_END,
            });
        }

        Ok(begin.into())
    }

    pub fn run_background(
        &mut self,
        program_id: u16,
        instruction_budget: u32,
    ) -> Result<RunReportInfo, ClientError> {
        let written = self.session.run_background_frame(
            program_id,
            instruction_budget,
            &mut self.payload,
            &mut self.request,
        )?;
        self.expect_run_report(written.request_id, written.len)
    }

    pub fn run(
        &mut self,
        program_id: u16,
        flags: u8,
        instruction_budget: u32,
        time_budget_ms: u32,
    ) -> Result<RunReportInfo, ClientError> {
        let written = self.session.run_frame(
            program_id,
            flags,
            instruction_budget,
            time_budget_ms,
            &mut self.payload,
            &mut self.request,
        )?;
        self.expect_run_report(written.request_id, written.len)
    }

    pub fn stop(&mut self) -> Result<RunReportInfo, ClientError> {
        let written = self.session.stop_frame(&mut self.request)?;
        self.expect_run_report(written.request_id, written.len)
    }

    pub fn reset_vm(&mut self) -> Result<(), ClientError> {
        let written = self.session.reset_vm_frame(&mut self.request)?;
        let payload =
            self.exchange_checked(written.request_id, written.len, MessageType::RESET_VM)?;
        if !payload.is_empty() {
            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));
        }
        Ok(())
    }

    pub fn ping(&mut self) -> Result<(), ClientError> {
        let written = self.session.ping_frame(&mut self.request)?;
        let payload = self.exchange_checked(written.request_id, written.len, MessageType::PONG)?;
        if !payload.is_empty() {
            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));
        }
        Ok(())
    }

    pub fn reboot_to_bootloader(&mut self) -> Result<(), ClientError> {
        let written = self.session.bootloader_reboot_frame(&mut self.request)?;
        self.exchange_checked(
            written.request_id,
            written.len,
            MessageType::BOOTLOADER_REBOOT,
        )?;
        Ok(())
    }

    pub fn blink_onboard_led(
        &mut self,
        program_id: u16,
        instruction_budget: u32,
    ) -> Result<RunReportInfo, ClientError> {
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module)?;
        self.upload_program(program_id, &module[..module_len])?;
        self.run_background(program_id, instruction_budget)
    }

    fn expect_run_report(
        &mut self,
        request_id: u16,
        request_len: usize,
    ) -> Result<RunReportInfo, ClientError> {
        let payload = self.exchange_checked(request_id, request_len, MessageType::RUN_REPORT)?;
        let (report, mut decoder) = decode_run_report_header(payload)?;
        let return_count = usize::try_from(report.return_count).map_err(|_| {
            ClientError::RunReturnCountNotRepresentable {
                declared: report.return_count,
            }
        })?;
        let remaining_bytes = decoder.remaining_len();
        if return_count > remaining_bytes {
            return Err(ClientError::RunReturnCountExceedsPayload {
                declared: report.return_count,
                remaining_bytes,
            });
        }
        let mut returns = Vec::new();
        returns
            .try_reserve_exact(return_count)
            .map_err(|_| ClientError::RunReturnAllocationFailed)?;
        for _ in 0..report.return_count {
            returns.push(decoder.read_value()?.into());
        }
        decoder.finish()?;
        Ok(RunReportInfo {
            program_id: report.program_id,
            status: report.status,
            instructions_executed: report.instructions_executed,
            elapsed_ms: report.elapsed_ms,
            stack_depth: report.stack_depth,
            open_handles: report.open_handles,
            returns,
        })
    }

    fn exchange_checked(
        &mut self,
        request_id: u16,
        request_len: usize,
        expected_message: MessageType,
    ) -> Result<&[u8], ClientError> {
        let response_len = self
            .transport
            .exchange_raw_frame(&self.request[..request_len], &mut self.response)?;
        let response_bytes =
            self.response
                .get(..response_len)
                .ok_or(ClientError::ResponseLengthOutOfBounds {
                    reported: response_len,
                    capacity: self.response.len(),
                })?;
        let frame = decode_frame(response_bytes)?;
        if frame.request_id != request_id {
            return Err(ClientError::RequestIdMismatch {
                expected: request_id,
                actual: frame.request_id,
            });
        }
        if frame.flags & FLAG_IS_RESPONSE != 0 && frame.flags & FLAG_RESPONSE_REQUIRED != 0 {
            return Err(ClientError::ResponseFlagsMismatch {
                expected: if frame.flags & FLAG_IS_ERROR_RESPONSE != 0 {
                    FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE
                } else {
                    FLAG_IS_RESPONSE
                },
                actual: frame.flags,
            });
        }
        if frame.flags & FLAG_IS_RESPONSE == 0 {
            return Err(ClientError::ResponseNotMarked);
        }
        if frame.flags & FLAG_IS_ERROR_RESPONSE != 0 {
            if frame.message_type != MessageType::ERROR {
                return Err(ClientError::ErrorResponseWrongType {
                    actual: frame.message_type,
                });
            }
            let error = decode_error_payload(frame.payload)?;
            if error.request_id != request_id {
                return Err(ClientError::ErrorPayloadRequestIdMismatch {
                    expected: request_id,
                    actual: error.request_id,
                });
            }
            return Err(ClientError::Board(error.into()));
        }
        if frame.message_type == MessageType::ERROR {
            return Err(ClientError::ErrorResponseNotMarked);
        }
        if frame.message_type != expected_message {
            return Err(ClientError::UnexpectedMessage {
                expected: expected_message,
                actual: frame.message_type,
            });
        }
        Ok(frame.payload)
    }
}

impl<T, const PAYLOAD_BYTES: usize, const REQUEST_BYTES: usize, const RESPONSE_BYTES: usize> Default
    for BoardVmClient<T, PAYLOAD_BYTES, REQUEST_BYTES, RESPONSE_BYTES>
where
    T: RawFrameTransport + Default,
{
    fn default() -> Self {
        Self::new(T::default())
    }
}

/// The one fake HAL, shared with every crate's tests.
#[cfg(test)]
#[path = "../../board-vm-runtime/tests/support/fake_hal.rs"]
mod fake_hal;
#[cfg(test)]
use board_vm_runtime as hal_runtime;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake_hal::{FakeHal, HalModel};
    use board_vm_device::{BoardVmDevice, DeviceDescriptor, ERROR_BOARD_FAULT};
    use board_vm_host::{write_module, ModuleSpec};
    use board_vm_ir::{Feature, FeatureSet, CAP_NETWORK_TCP_OPEN};

    use board_vm_loopback::{FakeEvent, LoopbackBoard, LOOPBACK_BOARD_ID, LOOPBACK_RUNTIME_ID};
    use board_vm_protocol::{
        RunStatus, CAP_PROGRAM_RAM_EXEC, NO_BYTECODE_OFFSET, RUN_FLAG_KEEP_HANDLES_AFTER_RUN,
    };
    use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};
    use std::collections::VecDeque;

    const RESET_REQUEST_ID_1: [u8; 8] = [1, 1, 0x0B, 1, 0, 0, 0xCE, 0xC8];
    const RESET_RESPONSE_ID_1: [u8; 8] = [1, 2, 0x0B, 1, 0, 0, 0x1C, 0x26];

    /// Independent BVM01 frame writer for test responses and request oracles.
    /// It writes the v1 header, canonical ULEB payload length, and CCITT-FALSE
    /// CRC directly instead of calling the production protocol encoder.
    fn reference_raw_frame(
        flags: u8,
        message_type: u8,
        request_id: u16,
        payload: &[u8],
    ) -> Vec<u8> {
        let mut bytes = vec![1, flags, message_type];
        bytes.extend_from_slice(&request_id.to_le_bytes());
        let mut remaining = payload.len() as u32;
        while remaining >= 0x80 {
            bytes.push(((remaining & 0x7F) as u8) | 0x80);
            remaining >>= 7;
        }
        bytes.push(remaining as u8);
        bytes.extend_from_slice(payload);

        let mut crc = 0xFFFFu16;
        for byte in &bytes {
            crc ^= u16::from(*byte) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 != 0 {
                    (crc << 1) ^ 0x1021
                } else {
                    crc << 1
                };
            }
        }
        bytes.extend_from_slice(&crc.to_le_bytes());
        bytes
    }

    fn reset_error_payload(request_id: u16) -> Vec<u8> {
        let mut payload = vec![7, 0];
        payload.extend_from_slice(&request_id.to_le_bytes());
        payload.extend_from_slice(&42u16.to_le_bytes());
        payload.extend_from_slice(&NO_BYTECODE_OFFSET.to_le_bytes());
        payload.push(12);
        payload.extend_from_slice(b"close failed");
        payload
    }

    struct ScriptedResetTransport {
        responses: VecDeque<Vec<u8>>,
        requests: Vec<Vec<u8>>,
    }

    impl ScriptedResetTransport {
        fn new(responses: Vec<Vec<u8>>) -> Self {
            Self {
                responses: responses.into(),
                requests: Vec::new(),
            }
        }
    }

    impl RawFrameTransport for ScriptedResetTransport {
        fn exchange_raw_frame(
            &mut self,
            request: &[u8],
            response_out: &mut [u8],
        ) -> Result<usize, TransportError> {
            self.requests.push(request.to_vec());
            let response = self.responses.pop_front().ok_or(TransportError::Io)?;
            if response.len() > response_out.len() {
                return Err(TransportError::ResponseTooLarge);
            }
            response_out[..response.len()].copy_from_slice(&response);
            Ok(response.len())
        }
    }

    type ResetHal = FakeHal<ResetHalModel>;

    #[derive(Default)]
    struct ResetHalModel {
        close_attempts: usize,
        fail_first_close: bool,
    }

    impl ResetHal {
        fn new(fail_first_close: bool) -> Self {
            FakeHal::from_model(ResetHalModel {
                close_attempts: 0,
                fail_first_close,
            })
        }
    }

    impl HalModel for ResetHalModel {
        fn gpio_close(&mut self, _token: u32) -> Result<(), HalError> {
            self.close_attempts += 1;
            if self.fail_first_close {
                self.fail_first_close = false;
                Err(HalError::BoardFault)
            } else {
                Ok(())
            }
        }
    }

    /// A board with sockets, whose TCP close never succeeds. A pin can be
    /// undriven by the fault-stop hook whatever its close said; a socket
    /// cannot, so the device has to tell the host it gave one up.
    type StuckSocketHal = FakeHal<StuckSocketModel>;

    #[derive(Default)]
    struct StuckSocketModel {
        close_attempts: usize,
    }

    impl HalModel for StuckSocketModel {
        const FEATURES: FeatureSet = FeatureSet::blink_mvp().with(Feature::Tcp);
        fn network_tcp_open(
            &mut self,
            _interface: u16,
            _remote_ipv4: u32,
            _remote_port: u16,
        ) -> Result<u32, HalError> {
            Ok(1)
        }
        fn network_tcp_close(&mut self, _token: u32) -> Result<(), HalError> {
            self.close_attempts += 1;
            Err(HalError::BoardFault)
        }
    }

    struct DeviceTransport<H: BoardHal = ResetHal> {
        device: BoardVmDevice<'static, H, 256, 8, 8>,
        payload: [u8; 256],
        requests: Vec<Vec<u8>>,
    }

    impl DeviceTransport {
        fn new(fail_first_close: bool) -> Self {
            Self::with_hal(ResetHal::new(fail_first_close))
        }
    }

    impl<H: BoardHal> DeviceTransport<H> {
        fn with_hal(hal: H) -> Self {
            Self {
                device: BoardVmDevice::new(
                    DeviceDescriptor::blink_mvp("reset-client-test", 0x1234),
                    hal,
                ),
                payload: [0; 256],
                requests: Vec::new(),
            }
        }
    }

    impl<H: BoardHal> RawFrameTransport for DeviceTransport<H> {
        fn exchange_raw_frame(
            &mut self,
            request: &[u8],
            response_out: &mut [u8],
        ) -> Result<usize, TransportError> {
            self.requests.push(request.to_vec());
            self.device
                .handle_raw_frame(request, &mut self.payload, response_out)
                .map_err(|_| TransportError::Io)
        }
    }

    struct LoopbackTransport {
        board: LoopbackBoard<256, 8, 8>,
        board_payload: [u8; 256],
    }

    #[test]
    fn upload_uses_negotiated_chunks_for_large_module() {
        struct Large {
            board: LoopbackBoard<4096, 8, 8>,
            chunks: Vec<(usize, usize)>,
        }

        impl RawFrameTransport for Large {
            fn exchange_raw_frame(
                &mut self,
                request: &[u8],
                response_out: &mut [u8],
            ) -> Result<usize, TransportError> {
                let frame = decode_frame(request).unwrap();
                if frame.message_type == MessageType::PROGRAM_CHUNK {
                    let chunk = decode_program_chunk(frame.payload).unwrap();
                    assert!(frame.payload.len() <= 256);
                    self.chunks.push((chunk.offset as usize, chunk.bytes.len()));
                }
                self.board
                    .handle_raw_frame(request, &mut [0; 256], response_out)
                    .map_err(|_| TransportError::Io)
            }
        }

        let code = [0x00];
        let pool = [0x42; 1249];
        let mut module = [0; 1280];
        let len =
            write_module(ModuleSpec::new(0, 1, &code).const_pool(&pool), &mut module).unwrap();
        let mut client: BoardVmClient<_, 512, 768, 768> = BoardVmClient::new(Large {
            board: LoopbackBoard::new(),
            chunks: Vec::new(),
        });
        assert_eq!(client.hello(41).unwrap().max_frame_payload, 256);
        client.upload_program(1, &module[..len]).unwrap();
        let mut next = 0;
        assert!(client.transport().chunks.len() > 1);
        for &(offset, n) in &client.transport().chunks {
            assert_eq!(offset, next);
            next += n;
        }
        assert_eq!(next, len);
        assert_eq!(client.run(1, 0, 10, 0).unwrap().status, RunStatus::Halted);
    }

    impl LoopbackTransport {
        fn new() -> Self {
            Self {
                board: LoopbackBoard::new(),
                board_payload: [0; 256],
            }
        }
    }

    impl RawFrameTransport for LoopbackTransport {
        fn exchange_raw_frame(
            &mut self,
            request: &[u8],
            response_out: &mut [u8],
        ) -> Result<usize, TransportError> {
            self.board
                .handle_raw_frame(request, &mut self.board_payload, response_out)
                .map_err(|_| TransportError::Io)
        }
    }

    struct HelloAckTransport {
        selected_version: u8,
        ack_nonce: u32,
        requests: Vec<MessageType>,
        request_offers: Vec<(u8, u8)>,
        request_nonces: Vec<u32>,
    }

    impl HelloAckTransport {
        fn new(selected_version: u8, ack_nonce: u32) -> Self {
            Self {
                selected_version,
                ack_nonce,
                requests: Vec::new(),
                request_offers: Vec::new(),
                request_nonces: Vec::new(),
            }
        }
    }

    struct MalformedHelloAckTransport {
        requests: Vec<MessageType>,
    }

    // BVM09 HELLO_ACK_TRUNCATED: independently specified payload bytes whose
    // expected decoder result is input_too_short.
    const TRUNCATED_HELLO_ACK_FIXTURE: &[u8] = &[
        0x01, 0x0a, 0x6c, 0x75, 0x6e, 0x61, 0x2d, 0x62, 0x6f, 0x61, 0x72, 0x64, 0x0b, 0x62, 0x76,
        0x6d, 0x2d, 0x72, 0x75, 0x6e, 0x74, 0x69, 0x6d, 0x65, 0xcd, 0xab, 0x34, 0x12, 0x04, 0x03,
        0x02, 0x01, 0x00,
    ];

    impl RawFrameTransport for MalformedHelloAckTransport {
        fn exchange_raw_frame(
            &mut self,
            request: &[u8],
            response_out: &mut [u8],
        ) -> Result<usize, TransportError> {
            let request = decode_frame(request).map_err(|_| TransportError::Io)?;
            self.requests.push(request.message_type);
            board_vm_protocol::encode_frame(
                &board_vm_protocol::Frame {
                    flags: FLAG_IS_RESPONSE,
                    message_type: MessageType::HELLO_ACK,
                    request_id: request.request_id,
                    payload: TRUNCATED_HELLO_ACK_FIXTURE,
                },
                response_out,
            )
            .map_err(|_| TransportError::Io)
        }
    }

    impl RawFrameTransport for HelloAckTransport {
        fn exchange_raw_frame(
            &mut self,
            request: &[u8],
            response_out: &mut [u8],
        ) -> Result<usize, TransportError> {
            let request = decode_frame(request).map_err(|_| TransportError::Io)?;
            self.requests.push(request.message_type);
            if request.message_type == MessageType::HELLO {
                let hello = board_vm_protocol::decode_hello(request.payload)
                    .map_err(|_| TransportError::Io)?;
                self.request_offers
                    .push((hello.min_version, hello.max_version));
                self.request_nonces.push(hello.host_nonce);
            }

            let mut payload = [0; 128];
            let payload_len = board_vm_protocol::encode_hello_ack(
                &HelloAck {
                    selected_version: self.selected_version,
                    board_name: "test-board",
                    runtime_name: "test-runtime",
                    host_nonce: self.ack_nonce,
                    board_nonce: 0xAABB_CCDD,
                    max_frame_payload: 256,
                },
                &mut payload,
            )
            .map_err(|_| TransportError::Io)?;
            board_vm_protocol::encode_frame(
                &board_vm_protocol::Frame {
                    flags: FLAG_IS_RESPONSE,
                    message_type: MessageType::HELLO_ACK,
                    request_id: request.request_id,
                    payload: &payload[..payload_len],
                },
                response_out,
            )
            .map_err(|_| TransportError::Io)
        }
    }

    #[test]
    fn handshakes_and_reads_descriptor_over_loopback() {
        let transport = LoopbackTransport::new();
        let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(transport);

        let hello = client.hello_with_name("client-test", 0xCAFE_BABE).unwrap();
        assert_eq!(hello.selected_version, 1);
        assert_eq!(hello.board_name, LOOPBACK_BOARD_ID);
        assert_eq!(hello.runtime_name, LOOPBACK_RUNTIME_ID);
        assert_eq!(hello.host_nonce, 0xCAFE_BABE);

        let descriptor = client.query_caps().unwrap();
        assert_eq!(descriptor.board_id, LOOPBACK_BOARD_ID);
        assert_eq!(descriptor.runtime_id, LOOPBACK_RUNTIME_ID);
        assert_eq!(descriptor.max_program_bytes, 256);
        assert_eq!(descriptor.max_stack_values, 8);
        assert_eq!(descriptor.max_handles, 8);
        assert!(!descriptor.supports_store_program);
        assert!(descriptor
            .capabilities
            .iter()
            .any(|capability| capability.id == CAP_PROGRAM_RAM_EXEC));
    }

    #[test]
    fn structural_hello_ack_decoder_accepts_every_selected_version_byte() {
        let mut payload = [0; 128];
        for selected_version in u8::MIN..=u8::MAX {
            let len = board_vm_protocol::encode_hello_ack(
                &HelloAck {
                    selected_version,
                    board_name: "board",
                    runtime_name: "runtime",
                    host_nonce: 0x1234_5678,
                    board_nonce: 0xAABB_CCDD,
                    max_frame_payload: 512,
                },
                &mut payload,
            )
            .unwrap();
            assert_eq!(
                decode_hello_ack(&payload[..len]).unwrap().selected_version,
                selected_version
            );
        }
    }

    #[test]
    fn public_hello_accepts_only_the_implemented_version_for_all_bytes() {
        // Independent expected set from BVM01/BVM04: this v1 client offers
        // exactly version 1, regardless of the production comparison constant.
        const ACCEPTED_VERSION: u8 = 1;
        const HOST_NONCE: u32 = 0x1234_5678;
        let mut cases = 0;
        for selected_version in u8::MIN..=u8::MAX {
            let transport = HelloAckTransport::new(selected_version, HOST_NONCE);
            let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(transport);
            let actual = client.hello(HOST_NONCE);
            if selected_version == ACCEPTED_VERSION {
                assert_eq!(actual.unwrap().selected_version, ACCEPTED_VERSION);
            } else {
                assert_eq!(
                    actual,
                    Err(ClientError::Protocol(ProtocolError::UnsupportedVersion(
                        selected_version,
                    ))),
                    "selected_version={selected_version}"
                );
            }
            assert_eq!(client.transport().requests, [MessageType::HELLO]);
            assert_eq!(client.transport().request_offers, [(1, 1)]);
            assert_eq!(client.transport().request_nonces, [HOST_NONCE]);
            cases += 1;
        }
        assert_eq!(cases, 256);
    }

    #[test]
    fn public_hello_checks_nonce_boundary_values() {
        const ACCEPTED_VERSION: u8 = 1;
        for nonce in [0, 1, u32::MAX] {
            let transport = HelloAckTransport::new(ACCEPTED_VERSION, nonce);
            let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(transport);
            assert_eq!(client.hello(nonce).unwrap().host_nonce, nonce);
            assert_eq!(client.transport().request_offers, [(1, 1)]);
            assert_eq!(client.transport().request_nonces, [nonce]);
        }

        for (expected, actual) in [(0, 1), (1, 0), (u32::MAX, u32::MAX ^ 1)] {
            let transport = HelloAckTransport::new(ACCEPTED_VERSION, actual);
            let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(transport);
            assert_eq!(
                client.hello(expected),
                Err(ClientError::HelloNonceMismatch { expected, actual }),
                "expected={expected:#010x}, actual={actual:#010x}"
            );
            assert_eq!(client.transport().requests, [MessageType::HELLO]);
            assert_eq!(client.transport().request_offers, [(1, 1)]);
            assert_eq!(client.transport().request_nonces, [expected]);
        }
    }

    #[test]
    fn public_hello_rejects_every_single_bit_nonce_mismatch() {
        const ACCEPTED_VERSION: u8 = 1;
        const HOST_NONCE: u32 = 0x5AA5_1020;
        let mut mismatch_cases = 0;
        for bit in 0..u32::BITS {
            let actual = HOST_NONCE ^ (1 << bit);
            let transport = HelloAckTransport::new(ACCEPTED_VERSION, actual);
            let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(transport);
            assert_eq!(
                client.hello(HOST_NONCE),
                Err(ClientError::HelloNonceMismatch {
                    expected: HOST_NONCE,
                    actual,
                }),
                "single-bit mismatch at bit {bit}"
            );
            assert_eq!(client.transport().requests, [MessageType::HELLO]);
            assert_eq!(client.transport().request_offers, [(1, 1)]);
            assert_eq!(client.transport().request_nonces, [HOST_NONCE]);
            mismatch_cases += 1;
        }
        assert_eq!(mismatch_cases, u32::BITS);
    }

    #[test]
    fn public_hello_propagates_a_malformed_ack_without_follow_up_requests() {
        let transport = MalformedHelloAckTransport {
            requests: Vec::new(),
        };
        let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(transport);

        assert_eq!(
            client.hello(0x1234_5678),
            Err(ClientError::Protocol(ProtocolError::InputTooShort))
        );
        assert_eq!(client.transport().requests, [MessageType::HELLO]);
    }

    #[test]
    fn uploads_runs_and_stops_blink_over_loopback_transport() {
        let transport = LoopbackTransport::new();
        let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(transport);

        client.hello(0x1234_5678).unwrap();
        client.query_caps().unwrap();
        let run = client.blink_onboard_led(1, 100).unwrap();
        assert_eq!(run.program_id, 1);
        assert_eq!(run.status, RunStatus::Running);
        assert!(run.instructions_executed > 0);
        assert_eq!(run.open_handles, 1);
        assert!(run.returns.is_empty());

        let board = &client.transport().board;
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

        client.ping().unwrap();

        let stop = client.stop().unwrap();
        assert_eq!(stop.status, RunStatus::Stopped);
        assert_eq!(stop.open_handles, 0);
    }

    #[test]
    fn legacy_ping_accepts_only_literal_empty_pong_payload() {
        const REQUEST: &[u8] = &[0x01, 0x01, 0x14, 0x01, 0x00, 0x00, 0x87, 0x07];
        const RESPONSES: &[(&[u8], bool)] = &[
            (&[0x01, 0x02, 0x15, 0x01, 0x00, 0x00, 0xe1, 0x9f], true),
            (
                &[0x01, 0x02, 0x15, 0x01, 0x00, 0x01, 0x01, 0x46, 0xb0],
                false,
            ),
            (
                &[
                    0x01, 0x02, 0x15, 0x01, 0x00, 0x03, 0x01, 0x02, 0x03, 0x66, 0x8d,
                ],
                false,
            ),
            (
                &[
                    0x01, 0x02, 0x15, 0x01, 0x00, 0x04, 0x01, 0x02, 0x03, 0x04, 0x75, 0x01,
                ],
                false,
            ),
            (
                &[
                    0x01, 0x02, 0x15, 0x01, 0x00, 0x05, 0x01, 0x02, 0x03, 0x04, 0x05, 0x24, 0x70,
                ],
                false,
            ),
        ];
        for (response, accepted) in RESPONSES {
            let transport = ScriptedResetTransport::new(vec![response.to_vec()]);
            let mut client: BoardVmClient<_, 512, 768, 768> = BoardVmClient::new(transport);
            let actual = client.ping();
            if *accepted {
                assert_eq!(actual, Ok(()));
            } else {
                assert_eq!(
                    actual,
                    Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch))
                );
            }
            let transport = client.into_transport();
            assert_eq!(transport.requests, vec![REQUEST.to_vec()]);
        }
    }

    #[test]
    fn reset_vm_emits_the_literal_empty_request_and_accepts_only_empty_ack() {
        assert_eq!(
            reference_raw_frame(
                board_vm_protocol::FLAG_RESPONSE_REQUIRED,
                MessageType::RESET_VM.0,
                1,
                &[],
            ),
            RESET_REQUEST_ID_1
        );
        assert_eq!(
            reference_raw_frame(
                board_vm_protocol::FLAG_IS_RESPONSE,
                MessageType::RESET_VM.0,
                1,
                &[],
            ),
            RESET_RESPONSE_ID_1
        );

        let mut client: BoardVmClient<_, 256, 512, 512> =
            BoardVmClient::new(ScriptedResetTransport::new(vec![
                RESET_RESPONSE_ID_1.to_vec()
            ]));
        assert_eq!(client.reset_vm(), Ok(()));
        assert_eq!(
            client.transport().requests,
            vec![RESET_REQUEST_ID_1.to_vec()],
            "one RESET call must write one empty correlated request"
        );
    }

    #[test]
    fn reset_vm_rejects_nonempty_ack_and_uses_next_request_id_after_refusal() {
        let nonempty = reference_raw_frame(
            board_vm_protocol::FLAG_IS_RESPONSE,
            MessageType::RESET_VM.0,
            1,
            &[0xA5],
        );
        let next_ack = reference_raw_frame(
            board_vm_protocol::FLAG_IS_RESPONSE,
            MessageType::RESET_VM.0,
            2,
            &[],
        );
        let mut client: BoardVmClient<_, 256, 512, 512> =
            BoardVmClient::new(ScriptedResetTransport::new(vec![nonempty, next_ack]));

        assert_eq!(
            client.reset_vm(),
            Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch)),
            "a nonempty RESET_VM ACK must be refused"
        );
        assert_eq!(client.reset_vm(), Ok(()));
        assert_eq!(
            client.transport().requests,
            vec![
                RESET_REQUEST_ID_1.to_vec(),
                reference_raw_frame(
                    board_vm_protocol::FLAG_RESPONSE_REQUIRED,
                    MessageType::RESET_VM.0,
                    2,
                    &[],
                ),
            ],
            "a refusal leaves the client ready to issue the next session id"
        );
    }

    #[test]
    fn reset_vm_keeps_wrong_envelopes_as_typed_refusals() {
        let mut bad_crc = reference_raw_frame(
            board_vm_protocol::FLAG_IS_RESPONSE,
            MessageType::RESET_VM.0,
            1,
            &[],
        );
        let last_byte = bad_crc.len() - 1;
        bad_crc[last_byte] ^= 0x01;
        let cases = [
            (bad_crc, ClientError::Protocol(ProtocolError::BadCrc)),
            (
                reference_raw_frame(
                    board_vm_protocol::FLAG_IS_RESPONSE,
                    MessageType::CAPS_REPORT.0,
                    1,
                    &[],
                ),
                ClientError::UnexpectedMessage {
                    expected: MessageType::RESET_VM,
                    actual: MessageType::CAPS_REPORT,
                },
            ),
            (
                reference_raw_frame(
                    board_vm_protocol::FLAG_IS_RESPONSE,
                    MessageType::RESET_VM.0,
                    2,
                    &[],
                ),
                ClientError::RequestIdMismatch {
                    expected: 1,
                    actual: 2,
                },
            ),
            (
                reference_raw_frame(0, MessageType::RESET_VM.0, 1, &[]),
                ClientError::ResponseNotMarked,
            ),
        ];
        for (response, expected) in cases {
            let mut client: BoardVmClient<_, 256, 512, 512> =
                BoardVmClient::new(ScriptedResetTransport::new(vec![response]));
            assert_eq!(client.reset_vm(), Err(expected));
            assert_eq!(client.transport().requests.len(), 1);
        }
    }

    #[test]
    fn reset_vm_returns_correlated_cleanup_error_and_can_retry() {
        let board_error = reference_raw_frame(
            board_vm_protocol::FLAG_IS_RESPONSE | board_vm_protocol::FLAG_IS_ERROR_RESPONSE,
            MessageType::ERROR.0,
            1,
            &reset_error_payload(1),
        );
        let valid_retry = reference_raw_frame(
            board_vm_protocol::FLAG_IS_RESPONSE,
            MessageType::RESET_VM.0,
            2,
            &[],
        );
        let mut client: BoardVmClient<_, 256, 512, 512> =
            BoardVmClient::new(ScriptedResetTransport::new(vec![board_error, valid_retry]));
        assert_eq!(
            client.reset_vm(),
            Err(ClientError::Board(BoardError {
                code: 7,
                request_id: 1,
                program_id: 42,
                bytecode_offset: NO_BYTECODE_OFFSET,
                message: "close failed".to_string(),
            })),
            "a correlated cleanup ERROR must remain a board error"
        );
        assert_eq!(client.reset_vm(), Ok(()));
        assert_eq!(
            client.transport().requests,
            vec![
                RESET_REQUEST_ID_1.to_vec(),
                reference_raw_frame(
                    board_vm_protocol::FLAG_RESPONSE_REQUIRED,
                    MessageType::RESET_VM.0,
                    2,
                    &[],
                ),
            ]
        );
    }

    #[test]
    fn reset_vm_cleans_up_device_runtime_even_when_a_close_fails() {
        let mut client: BoardVmClient<_, 256, 512, 512> =
            BoardVmClient::new(DeviceTransport::new(true));
        let run = client.blink_onboard_led(7, 100).unwrap();
        assert_eq!(run.open_handles, 1);
        assert_eq!(client.transport().device.loaded_program_id(), Some(7));

        // The pin's close fails, so the device runs its fault-stop hook and
        // forgets the pin (BVM22, "When release fails"): RESET_VM resets.
        // A typed cleanup error from RESET_VM is
        // `reset_vm_returns_correlated_cleanup_error_and_can_retry`.
        assert_eq!(client.reset_vm(), Ok(()));
        assert_eq!(client.transport().device.hal().close_attempts, 1);
        assert!(!client.transport().device.runtime().holds_resources());
        assert_eq!(client.reset_vm(), Ok(()));
        assert_eq!(client.transport().device.hal().close_attempts, 1);
        let requests = &client.transport().requests;
        assert_eq!(
            requests.len(),
            6,
            "upload/run/reset/retry must be serialized"
        );
        assert_eq!(
            requests[4],
            reference_raw_frame(
                board_vm_protocol::FLAG_RESPONSE_REQUIRED,
                MessageType::RESET_VM.0,
                5,
                &[],
            )
        );
        assert_eq!(
            requests[5],
            reference_raw_frame(
                board_vm_protocol::FLAG_RESPONSE_REQUIRED,
                MessageType::RESET_VM.0,
                6,
                &[],
            )
        );
    }

    /// The one way `RESET_VM` can still answer with a cleanup error, end to
    /// end: a socket the device cannot close is abandoned, and reported once.
    /// The host's RESET rule is that any error answer is surfaced to the
    /// caller, who may send `RESET_VM` again; it goes out under the next
    /// request id, and nothing is retried behind the caller's back.
    #[test]
    fn reset_vm_surfaces_an_abandoned_socket_and_a_retry_succeeds() {
        let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(
            DeviceTransport::with_hal(StuckSocketHal::from_model(StuckSocketModel::default())),
        );
        // network.tcp.open(interface 0, 127.0.0.1, port 80), then halt.
        let code = [
            0x13,
            0x00,
            0x00,
            0x14,
            0x01,
            0x00,
            0x00,
            0x7f,
            0x13,
            0x50,
            0x00,
            0x40,
            CAP_NETWORK_TCP_OPEN as u8,
            0x00,
        ];
        let mut module = [0; 64];
        let length = write_module(ModuleSpec::new(0, 3, &code), &mut module).unwrap();
        client.upload_program(7, &module[..length]).unwrap();
        let run = client
            .run(7, RUN_FLAG_KEEP_HANDLES_AFTER_RUN, 32, 0)
            .unwrap();
        assert_eq!(run.open_handles, 1);

        let error = client.reset_vm().unwrap_err();
        let ClientError::Board(error) = error else {
            panic!("the cleanup error must stay a typed board error: {error:?}");
        };
        assert_eq!(error.code, ERROR_BOARD_FAULT);
        assert_eq!(error.request_id, 5);
        assert_eq!(error.bytecode_offset, NO_BYTECODE_OFFSET);
        assert_eq!(error.message, "reset; abandoned tcp sockets");
        // The error is not a refusal: the VM was reset all the same.
        assert!(!client.transport().device.runtime().holds_resources());
        assert_eq!(client.transport().requests.len(), 5, "no automatic retry");

        assert_eq!(client.reset_vm(), Ok(()));
        assert!(!client.transport().device.runtime().holds_resources());
        // The abandoned socket was forgotten, so its close is not tried again.
        assert_eq!(
            client.transport().device.hal().close_attempts,
            1,
            "one failed close, none after it was abandoned"
        );
        assert_eq!(
            client.transport().requests[4..],
            [5, 6].map(|request_id| reference_raw_frame(
                board_vm_protocol::FLAG_RESPONSE_REQUIRED,
                MessageType::RESET_VM.0,
                request_id,
                &[],
            ))
        );
    }

    #[test]
    fn decodes_run_report_return_values() {
        use board_vm_protocol::{
            decode_frame, encode_frame, encode_run_report_header, encode_value, Frame,
            RunReportHeader, Value, FLAG_IS_RESPONSE,
        };

        struct ReturnValueTransport {
            payload: [u8; 64],
        }

        impl RawFrameTransport for ReturnValueTransport {
            fn exchange_raw_frame(
                &mut self,
                request: &[u8],
                response_out: &mut [u8],
            ) -> Result<usize, TransportError> {
                let request = decode_frame(request).map_err(|_| TransportError::Io)?;
                let mut payload_len = encode_run_report_header(
                    &RunReportHeader {
                        program_id: 2,
                        status: RunStatus::Halted,
                        instructions_executed: 3,
                        elapsed_ms: 4,
                        stack_depth: 1,
                        open_handles: 0,
                        return_count: 2,
                    },
                    &mut self.payload,
                )
                .map_err(|_| TransportError::Io)?;
                payload_len += encode_value(&Value::Bool(false), &mut self.payload[payload_len..])
                    .map_err(|_| TransportError::Io)?;
                payload_len += encode_value(&Value::U32(42), &mut self.payload[payload_len..])
                    .map_err(|_| TransportError::Io)?;
                encode_frame(
                    &Frame {
                        flags: FLAG_IS_RESPONSE,
                        message_type: MessageType::RUN_REPORT,
                        request_id: request.request_id,
                        payload: &self.payload[..payload_len],
                    },
                    response_out,
                )
                .map_err(|_| TransportError::Io)
            }
        }

        let transport = ReturnValueTransport { payload: [0; 64] };
        let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(transport);

        let run = client.run_background(2, 32).unwrap();
        assert_eq!(run.returns, vec![RunValue::Bool(false), RunValue::U32(42)]);
    }

    #[test]
    fn decodes_each_run_value_variant_with_bounded_payload_count() {
        use board_vm_protocol::{
            decode_frame, encode_frame, encode_run_report_header, encode_value, Frame,
            RunReportHeader, Value, FLAG_IS_RESPONSE,
        };

        struct AllValuesTransport {
            payload: [u8; 128],
        }

        impl RawFrameTransport for AllValuesTransport {
            fn exchange_raw_frame(
                &mut self,
                request: &[u8],
                response_out: &mut [u8],
            ) -> Result<usize, TransportError> {
                let request = decode_frame(request).map_err(|_| TransportError::Io)?;
                let values = [
                    Value::Unit,
                    Value::Bool(true),
                    Value::U8(7),
                    Value::U16(8),
                    Value::U32(9),
                    Value::I16(-10),
                    Value::Handle(11),
                    Value::Bytes(b"xy"),
                    Value::String("z"),
                ];
                let mut payload_len = encode_run_report_header(
                    &RunReportHeader {
                        program_id: 3,
                        status: RunStatus::Halted,
                        instructions_executed: 12,
                        elapsed_ms: 13,
                        stack_depth: 9,
                        open_handles: 0,
                        return_count: values.len() as u32,
                    },
                    &mut self.payload,
                )
                .map_err(|_| TransportError::Io)?;
                for value in values {
                    payload_len += encode_value(&value, &mut self.payload[payload_len..])
                        .map_err(|_| TransportError::Io)?;
                }
                encode_frame(
                    &Frame {
                        flags: FLAG_IS_RESPONSE,
                        message_type: MessageType::RUN_REPORT,
                        request_id: request.request_id,
                        payload: &self.payload[..payload_len],
                    },
                    response_out,
                )
                .map_err(|_| TransportError::Io)
            }
        }

        let mut client: BoardVmClient<_, 256, 512, 512> =
            BoardVmClient::new(AllValuesTransport { payload: [0; 128] });
        let report = client.run_background(3, 1).unwrap();
        assert_eq!(report.program_id, 3);
        assert_eq!(report.instructions_executed, 12);
        assert_eq!(report.elapsed_ms, 13);
        assert_eq!(report.stack_depth, 9);
        assert_eq!(
            report.returns,
            vec![
                RunValue::Unit,
                RunValue::Bool(true),
                RunValue::U8(7),
                RunValue::U16(8),
                RunValue::U32(9),
                RunValue::I16(-10),
                RunValue::Handle(11),
                RunValue::Bytes(b"xy".to_vec()),
                RunValue::String("z".to_owned()),
            ]
        );
    }

    #[test]
    fn public_report_conversions_and_transport_accessors_preserve_values() {
        use board_vm_host::HostError;
        use board_vm_protocol::{
            ProgramBegin, ProgramChunk, ProgramEnd, ProgramFormat, ProtocolError, RunReportHeader,
        };

        assert_eq!(
            ClientError::from(HostError::OutputTooSmall),
            ClientError::Host(HostError::OutputTooSmall)
        );
        assert_eq!(
            ClientError::from(ProtocolError::BadCrc),
            ClientError::Protocol(ProtocolError::BadCrc)
        );
        assert_eq!(
            ClientError::from(TransportError::Io),
            ClientError::Transport(TransportError::Io)
        );

        assert_eq!(
            UploadReport::from(ProgramBegin {
                program_id: 5,
                format: ProgramFormat::BvmModule,
                total_len: 7,
                program_crc32: 9,
            }),
            UploadReport {
                program_id: 5,
                total_len: 7,
                program_crc32: 9,
            }
        );
        assert_eq!(
            ChunkReport::from(ProgramChunk {
                program_id: 5,
                offset: 3,
                bytes: b"abc",
            }),
            ChunkReport {
                program_id: 5,
                offset: 3,
                len: 3,
            }
        );
        assert_eq!(
            ProgramEndReport::from(ProgramEnd { program_id: 5 }),
            ProgramEndReport { program_id: 5 }
        );
        assert_eq!(
            RunReportInfo::from(RunReportHeader {
                program_id: 5,
                status: RunStatus::BudgetExceeded,
                instructions_executed: 11,
                elapsed_ms: 12,
                stack_depth: 4,
                open_handles: 2,
                return_count: 0,
            }),
            RunReportInfo {
                program_id: 5,
                status: RunStatus::BudgetExceeded,
                instructions_executed: 11,
                elapsed_ms: 12,
                stack_depth: 4,
                open_handles: 2,
                returns: Vec::new(),
            }
        );

        let mut client: BoardVmClient<LoopbackTransport, 256, 512, 512> =
            BoardVmClient::new(LoopbackTransport::new());
        assert!(client.transport_mut().board.fake_hal().events().is_empty());
        assert!(client.into_transport().board.fake_hal().events().is_empty());
    }

    #[test]
    fn rejects_run_return_count_that_exceeds_remaining_payload_before_reserving() {
        use board_vm_protocol::{
            decode_frame, encode_frame, encode_run_report_header, Frame, RunReportHeader,
            FLAG_IS_RESPONSE,
        };

        struct DeclaredReturnsTransport {
            payload: [u8; 32],
        }

        impl RawFrameTransport for DeclaredReturnsTransport {
            fn exchange_raw_frame(
                &mut self,
                request: &[u8],
                response_out: &mut [u8],
            ) -> Result<usize, TransportError> {
                let request = decode_frame(request).map_err(|_| TransportError::Io)?;
                let payload_len = encode_run_report_header(
                    &RunReportHeader {
                        program_id: 1,
                        status: RunStatus::Halted,
                        instructions_executed: 0,
                        elapsed_ms: 0,
                        stack_depth: 0,
                        open_handles: 0,
                        return_count: 8,
                    },
                    &mut self.payload,
                )
                .map_err(|_| TransportError::Io)?;
                encode_frame(
                    &Frame {
                        flags: FLAG_IS_RESPONSE,
                        message_type: MessageType::RUN_REPORT,
                        request_id: request.request_id,
                        payload: &self.payload[..payload_len],
                    },
                    response_out,
                )
                .map_err(|_| TransportError::Io)
            }
        }

        let transport = DeclaredReturnsTransport { payload: [0; 32] };
        let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(transport);
        assert_eq!(
            client.run_background(1, 1),
            Err(ClientError::RunReturnCountExceedsPayload {
                declared: 8,
                remaining_bytes: 0,
            }),
            "tiny response must reject impossible count before allocation"
        );
    }

    #[test]
    fn checks_run_return_count_against_payload_boundary_matrix() {
        use board_vm_protocol::{
            decode_frame, encode_frame, encode_run_report_header, encode_value, Frame,
            RunReportHeader, Value, FLAG_IS_RESPONSE,
        };

        struct CountBoundaryTransport {
            declared: u32,
            present_values: usize,
            payload: [u8; 32],
        }

        impl RawFrameTransport for CountBoundaryTransport {
            fn exchange_raw_frame(
                &mut self,
                request: &[u8],
                response_out: &mut [u8],
            ) -> Result<usize, TransportError> {
                let request = decode_frame(request).map_err(|_| TransportError::Io)?;
                let mut payload_len = encode_run_report_header(
                    &RunReportHeader {
                        program_id: 1,
                        status: RunStatus::Halted,
                        instructions_executed: 0,
                        elapsed_ms: 0,
                        stack_depth: 0,
                        open_handles: 0,
                        return_count: self.declared,
                    },
                    &mut self.payload,
                )
                .map_err(|_| TransportError::Io)?;
                for _ in 0..self.present_values {
                    payload_len += encode_value(&Value::Unit, &mut self.payload[payload_len..])
                        .map_err(|_| TransportError::Io)?;
                }
                encode_frame(
                    &Frame {
                        flags: FLAG_IS_RESPONSE,
                        message_type: MessageType::RUN_REPORT,
                        request_id: request.request_id,
                        payload: &self.payload[..payload_len],
                    },
                    response_out,
                )
                .map_err(|_| TransportError::Io)
            }
        }

        let mut cases = 0;
        for declared in 0..=3 {
            for present_values in 0..=3 {
                let transport = CountBoundaryTransport {
                    declared,
                    present_values,
                    payload: [0; 32],
                };
                let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(transport);
                let actual = client.run_background(1, 1).map(|report| report.returns);
                let expected = if declared as usize > present_values {
                    Err(ClientError::RunReturnCountExceedsPayload {
                        declared,
                        remaining_bytes: present_values,
                    })
                } else if (declared as usize) < present_values {
                    Err(ClientError::Protocol(ProtocolError::TrailingBytes))
                } else {
                    Ok(vec![RunValue::Unit; present_values])
                };
                assert_eq!(
                    actual, expected,
                    "declared={declared}, bytes={present_values}"
                );
                cases += 1;
            }
        }
        assert_eq!(cases, 16);
    }

    struct EncodedReplyTransport {
        frame: Vec<u8>,
        reported_len: Option<usize>,
    }

    impl RawFrameTransport for EncodedReplyTransport {
        fn exchange_raw_frame(
            &mut self,
            _request: &[u8],
            response_out: &mut [u8],
        ) -> Result<usize, TransportError> {
            response_out[..self.frame.len()].copy_from_slice(&self.frame);
            Ok(self.reported_len.unwrap_or(self.frame.len()))
        }
    }

    fn encoded_reply(
        flags: u8,
        message_type: MessageType,
        request_id: u16,
        payload: &[u8],
    ) -> Vec<u8> {
        let mut frame = vec![0; 64];
        let len = board_vm_protocol::encode_frame(
            &board_vm_protocol::Frame {
                flags,
                message_type,
                request_id,
                payload,
            },
            &mut frame,
        )
        .unwrap();
        frame.truncate(len);
        frame
    }

    fn encoded_board_error(request_id: u16) -> Vec<u8> {
        let mut payload = [0; 64];
        let len = board_vm_protocol::encode_error_payload(
            &ErrorPayload {
                code: 9,
                request_id,
                program_id: 1,
                bytecode_offset: u32::MAX,
                message: "test error",
            },
            &mut payload,
        )
        .unwrap();
        payload[..len].to_vec()
    }

    #[test]
    fn validates_response_and_error_envelope_markers_and_correlation() {
        use board_vm_protocol::{FLAG_IS_ERROR_RESPONSE, FLAG_IS_RESPONSE};

        let unmarked = EncodedReplyTransport {
            frame: encoded_reply(0, MessageType::PONG, 7, &[]),
            reported_len: None,
        };
        let mut client: BoardVmClient<_, 64, 64, 64> = BoardVmClient::new(unmarked);
        assert_eq!(
            client.exchange_checked(7, 0, MessageType::PONG),
            Err(ClientError::ResponseNotMarked),
            "unmarked frame must not satisfy a host request"
        );

        let error_payload = encoded_board_error(7);
        let wrong_type = EncodedReplyTransport {
            frame: encoded_reply(
                FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE,
                MessageType::PONG,
                7,
                &error_payload,
            ),
            reported_len: None,
        };
        let mut client: BoardVmClient<_, 64, 64, 64> = BoardVmClient::new(wrong_type);
        assert_eq!(
            client.exchange_checked(7, 0, MessageType::PONG),
            Err(ClientError::ErrorResponseWrongType {
                actual: MessageType::PONG,
            }),
            "error flag with non-ERROR type must be rejected"
        );

        let mismatched_id_payload = encoded_board_error(8);
        let mismatched_id = EncodedReplyTransport {
            frame: encoded_reply(
                FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE,
                MessageType::ERROR,
                7,
                &mismatched_id_payload,
            ),
            reported_len: None,
        };
        let mut client: BoardVmClient<_, 64, 64, 64> = BoardVmClient::new(mismatched_id);
        assert_eq!(
            client.exchange_checked(7, 0, MessageType::PONG),
            Err(ClientError::ErrorPayloadRequestIdMismatch {
                expected: 7,
                actual: 8,
            }),
            "inner error correlation must match the outstanding request"
        );

        let unmarked_error = EncodedReplyTransport {
            frame: encoded_reply(FLAG_IS_RESPONSE, MessageType::ERROR, 7, &error_payload),
            reported_len: None,
        };
        let mut client: BoardVmClient<_, 64, 64, 64> = BoardVmClient::new(unmarked_error);
        assert_eq!(
            client.exchange_checked(7, 0, MessageType::PONG),
            Err(ClientError::ErrorResponseNotMarked),
            "ERROR type without error-response flag must not be surfaced as board error"
        );
    }

    #[test]
    fn exhaustively_checks_all_response_flag_bytes_and_correlation_relations() {
        use board_vm_protocol::{
            crc16_ccitt_false, ALLOWED_V1_FLAGS, FLAG_IS_ERROR_RESPONSE, FLAG_IS_RESPONSE,
            FLAG_RESPONSE_REQUIRED,
        };

        // This exhaustive matrix calls the shared production envelope
        // validator directly (it is not 4,096 end-to-end client calls). Its
        // dispositions come from the protocol contract, not the implementation
        // sequence: reserved bits reject in frame decode; admitted replies
        // require correlation and exact response forms.
        let message_types = [
            MessageType::PONG,
            MessageType::ERROR,
            MessageType::PING,
            MessageType(0x80),
        ];
        let mut cases = 0;
        for flags in 0..=u8::MAX {
            for message_type in message_types {
                for outer_id_matches in [false, true] {
                    for inner_id_matches in [false, true] {
                        let outer_id = if outer_id_matches { 7 } else { 8 };
                        let inner_id = if inner_id_matches { 7 } else { 8 };
                        let payload = if message_type == MessageType::ERROR {
                            encoded_board_error(inner_id)
                        } else {
                            Vec::new()
                        };
                        let mut frame = encoded_reply(0, message_type, outer_id, &payload);
                        frame[1] = flags;
                        let crc_offset = frame.len() - 2;
                        let crc = crc16_ccitt_false(&frame[..crc_offset]);
                        frame[crc_offset..].copy_from_slice(&crc.to_le_bytes());
                        let transport = EncodedReplyTransport {
                            frame,
                            reported_len: None,
                        };
                        let mut client: BoardVmClient<_, 64, 64, 64> =
                            BoardVmClient::new(transport);

                        let expected = if flags & !ALLOWED_V1_FLAGS != 0 {
                            Err(ClientError::Protocol(ProtocolError::ReservedFlags(
                                flags & !ALLOWED_V1_FLAGS,
                            )))
                        } else if !outer_id_matches {
                            Err(ClientError::RequestIdMismatch {
                                expected: 7,
                                actual: 8,
                            })
                        } else if flags & FLAG_IS_RESPONSE != 0
                            && flags & FLAG_RESPONSE_REQUIRED != 0
                        {
                            Err(ClientError::ResponseFlagsMismatch {
                                expected: if flags & FLAG_IS_ERROR_RESPONSE != 0 {
                                    FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE
                                } else {
                                    FLAG_IS_RESPONSE
                                },
                                actual: flags,
                            })
                        } else if flags & FLAG_IS_RESPONSE == 0 {
                            Err(ClientError::ResponseNotMarked)
                        } else if flags & FLAG_IS_ERROR_RESPONSE != 0 {
                            if message_type != MessageType::ERROR {
                                Err(ClientError::ErrorResponseWrongType {
                                    actual: message_type,
                                })
                            } else if !inner_id_matches {
                                Err(ClientError::ErrorPayloadRequestIdMismatch {
                                    expected: 7,
                                    actual: 8,
                                })
                            } else {
                                Err(ClientError::Board(BoardError {
                                    code: 9,
                                    request_id: 7,
                                    program_id: 1,
                                    bytecode_offset: u32::MAX,
                                    message: "test error".to_owned(),
                                }))
                            }
                        } else if message_type == MessageType::ERROR {
                            Err(ClientError::ErrorResponseNotMarked)
                        } else if message_type != MessageType::PONG {
                            Err(ClientError::UnexpectedMessage {
                                expected: MessageType::PONG,
                                actual: message_type,
                            })
                        } else {
                            Ok(())
                        };

                        assert_eq!(
                            client.exchange_checked(7, 0, MessageType::PONG).map(|_| ()),
                            expected,
                            "flags={flags:#04x}, type={:#04x}, outer_id_matches={outer_id_matches}, inner_id_matches={inner_id_matches}",
                            message_type.0
                        );
                        cases += 1;
                    }
                }
            }
        }
        assert_eq!(cases, 256 * 4 * 2 * 2);
    }

    #[test]
    fn shared_response_exchange_vectors_reach_public_ping() {
        struct VectorTransport {
            flags: u8,
            message_type: u8,
            outer_matches: bool,
            inner_matches: bool,
            error_payload: bool,
        }

        impl RawFrameTransport for VectorTransport {
            fn exchange_raw_frame(
                &mut self,
                request: &[u8],
                response_out: &mut [u8],
            ) -> Result<usize, TransportError> {
                let request = decode_frame(request).map_err(|_| TransportError::Io)?;
                let outer_id = if self.outer_matches {
                    request.request_id
                } else {
                    request.request_id.wrapping_add(1)
                };
                let payload = if self.error_payload {
                    encoded_board_error(if self.inner_matches {
                        request.request_id
                    } else {
                        request.request_id.wrapping_add(1)
                    })
                } else {
                    Vec::new()
                };
                board_vm_protocol::encode_frame(
                    &board_vm_protocol::Frame {
                        flags: self.flags,
                        message_type: MessageType(self.message_type),
                        request_id: outer_id,
                        payload: &payload,
                    },
                    response_out,
                )
                .map_err(|_| TransportError::Io)
            }
        }

        let mut cases = 0;
        let mut case_names = Vec::new();
        for line in
            include_str!("../../../../fixtures/board-vm/protocol/v1/response-exchanges.tsv").lines()
        {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<_> = line.split('\t').collect();
            assert_eq!(fields.len(), 8, "fixture row: {line}");
            case_names.push(fields[0]);
            let transport = VectorTransport {
                flags: fields[1].parse().unwrap(),
                message_type: fields[2].parse().unwrap(),
                outer_matches: fields[3] == "match",
                inner_matches: fields[4] == "match",
                error_payload: fields[5] == "error",
            };
            let mut client: BoardVmClient<_, 64, 64, 64> = BoardVmClient::new(transport);
            let actual = client.ping();
            match fields[6] {
                "ok" => assert_eq!(actual, Ok(()), "{}", fields[0]),
                "flags-mismatch" => assert_eq!(
                    actual,
                    Err(ClientError::ResponseFlagsMismatch {
                        expected: if fields[1] == "7" { 6 } else { 2 },
                        actual: fields[1].parse().unwrap(),
                    }),
                    "{}",
                    fields[0]
                ),
                "response-not-marked" => {
                    assert_eq!(actual, Err(ClientError::ResponseNotMarked), "{}", fields[0])
                }
                "board-error" => assert!(
                    matches!(actual, Err(ClientError::Board(BoardError { code: 9, .. }))),
                    "{}",
                    fields[0]
                ),
                "error-id-mismatch" => assert!(
                    matches!(
                        actual,
                        Err(ClientError::ErrorPayloadRequestIdMismatch { .. })
                    ),
                    "{}",
                    fields[0]
                ),
                "error-wrong-type" => assert!(
                    matches!(actual, Err(ClientError::ErrorResponseWrongType { .. })),
                    "{}",
                    fields[0]
                ),
                "error-not-marked" => assert_eq!(
                    actual,
                    Err(ClientError::ErrorResponseNotMarked),
                    "{}",
                    fields[0]
                ),
                "outer-id-mismatch" => assert!(
                    matches!(actual, Err(ClientError::RequestIdMismatch { .. })),
                    "{}",
                    fields[0]
                ),
                expected => panic!("unknown expected outcome {expected:?} in {}", fields[0]),
            }
            cases += 1;
        }
        let expected_case_names = [
            "normal_exact",
            "normal_response_required",
            "normal_unmarked",
            "error_exact",
            "error_response_required",
            "error_wrong_inner_id",
            "error_wrong_type",
            "error_unmarked",
            "outer_id_mismatch",
            "error_marker_without_response",
        ];
        assert_eq!(cases, expected_case_names.len());
        assert_eq!(
            case_names
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            case_names.len(),
            "shared response vector IDs must be unique"
        );
        assert_eq!(case_names, expected_case_names);
    }

    #[test]
    fn rejects_transport_length_beyond_response_buffer_without_slicing() {
        let transport = EncodedReplyTransport {
            frame: Vec::new(),
            reported_len: Some(65),
        };
        let mut client: BoardVmClient<_, 64, 64, 64> = BoardVmClient::new(transport);
        assert_eq!(
            client.exchange_checked(7, 0, MessageType::PONG),
            Err(ClientError::ResponseLengthOutOfBounds {
                reported: 65,
                capacity: 64,
            }),
            "transport length must be checked before frame slice creation"
        );
    }

    #[test]
    fn requests_bootloader_reboot() {
        use board_vm_protocol::{decode_frame, encode_frame, Frame, FLAG_IS_RESPONSE};

        #[derive(Default)]
        struct BootloaderRebootTransport {
            reboot_seen: bool,
        }

        impl RawFrameTransport for BootloaderRebootTransport {
            fn exchange_raw_frame(
                &mut self,
                request: &[u8],
                response_out: &mut [u8],
            ) -> Result<usize, TransportError> {
                let request = decode_frame(request).map_err(|_| TransportError::Io)?;
                assert_eq!(request.message_type, MessageType::BOOTLOADER_REBOOT);
                assert!(request.payload.is_empty());
                self.reboot_seen = true;
                encode_frame(
                    &Frame {
                        flags: FLAG_IS_RESPONSE,
                        message_type: MessageType::BOOTLOADER_REBOOT,
                        request_id: request.request_id,
                        payload: &[],
                    },
                    response_out,
                )
                .map_err(|_| TransportError::Io)
            }
        }

        let mut client: BoardVmClient<_, 256, 512, 512> =
            BoardVmClient::new(BootloaderRebootTransport::default());

        client.reboot_to_bootloader().unwrap();

        assert!(client.transport().reboot_seen);
    }

    #[test]
    fn surfaces_board_errors() {
        let transport = LoopbackTransport::new();
        let mut client: BoardVmClient<_, 256, 512, 512> = BoardVmClient::new(transport);
        let err = client.run_background(99, 10).unwrap_err();
        match err {
            ClientError::Board(board) => {
                assert_eq!(board.code, 0x0200);
                assert_eq!(board.message, "invalid program");
            }
            other => panic!("expected board error, got {other:?}"),
        }
    }
}
