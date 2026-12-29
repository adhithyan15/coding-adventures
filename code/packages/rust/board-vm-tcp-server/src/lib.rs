//! Bounded, loopback-only TCP service for the production Board VM device.
//!
//! The owned server owns at most one peer device and resets it before release.
//! Failed cleanup retains device custody for explicit retry.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use board_vm_device::{
    BackgroundRunError, BackgroundRunReport, BoardVmDevice, DeviceByteStream, DeviceDescriptor,
    DeviceError, DeviceRequestAdmission, DeviceStreamAdmissionError, DeviceStreamEndpoint,
    DeviceStreamError, DeviceStreamPoll,
};
use board_vm_protocol::{Frame, RunRequest, RUN_FLAG_BACKGROUND_RUN};
use board_vm_runtime::{BoardHal, RuntimeError};

pub const MAX_WIRE_BYTES: usize = 1024;
pub const MAX_RAW_BYTES: usize = 512;
pub const MAX_PAYLOAD_BYTES: usize = 256;
/// The largest instruction budget a foreground `RUN` is admitted with.
///
/// This is a fuel limit, and the runtime rounds a fuel limit up to a check
/// point (BVM03, "Instruction Budget"): a run with budget `b` executes at
/// most `b - 1 + L` instructions, `L` being its code length in bytes. So
/// the most a foreground run executes is `MAX_FOREGROUND_INSTRUCTIONS - 1 +
/// L`, with `L` at most the endpoint's program capacity. The constant is
/// the admitted budget, not a count of instructions.
pub const MAX_FOREGROUND_INSTRUCTIONS: u32 = 100_000;
/// The budget of one scheduled background slice. With a budget of 1 a slice
/// ends at the first backward jump the program takes or the first waiting
/// call that returns, so it executes at most `L` instructions and waits at
/// most once. The device clamps any larger configured value to this.
pub const DEFAULT_BACKGROUND_INSTRUCTION_SLICE: u32 = 1;
pub const DEFAULT_FRAME_TIMEOUT: Duration = Duration::from_secs(1);
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
pub const DEFAULT_WRITE_TIMEOUT: Duration = Duration::from_secs(1);
pub const DEFAULT_IDLE_POLL_DELAY: Duration = Duration::from_millis(1);

const MAX_FRAME_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_WRITE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BACKGROUND_BUDGET: u32 = MAX_FOREGROUND_INSTRUCTIONS;
const WRITE_WAIT_SLICE: Duration = Duration::from_millis(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TcpServerConfig {
    frame_timeout: Duration,
    idle_timeout: Duration,
    write_timeout: Duration,
    background_instruction_budget: u32,
}

impl TcpServerConfig {
    pub const fn new() -> Self {
        Self {
            frame_timeout: DEFAULT_FRAME_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            write_timeout: DEFAULT_WRITE_TIMEOUT,
            background_instruction_budget: DEFAULT_BACKGROUND_INSTRUCTION_SLICE,
        }
    }

    pub const fn with_timeouts(
        mut self,
        frame_timeout: Duration,
        idle_timeout: Duration,
        write_timeout: Duration,
    ) -> Self {
        self.frame_timeout = frame_timeout;
        self.idle_timeout = idle_timeout;
        self.write_timeout = write_timeout;
        self
    }

    pub const fn with_background_instruction_budget(mut self, budget: u32) -> Self {
        self.background_instruction_budget = budget;
        self
    }

    fn is_valid(self) -> bool {
        !self.frame_timeout.is_zero()
            && self.frame_timeout <= MAX_FRAME_TIMEOUT
            && !self.idle_timeout.is_zero()
            && self.idle_timeout <= MAX_IDLE_TIMEOUT
            && !self.write_timeout.is_zero()
            && self.write_timeout <= MAX_WRITE_TIMEOUT
            && self.background_instruction_budget > 0
            && self.background_instruction_budget <= MAX_BACKGROUND_BUDGET
    }
}

impl Default for TcpServerConfig {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmissionRefusal {
    PayloadTooLarge { actual: usize, maximum: usize },
    ForegroundRunBudgetTooLarge { actual: u32, maximum: u32 },
}

struct ServerAdmission;

impl DeviceRequestAdmission for ServerAdmission {
    type Refusal = AdmissionRefusal;

    fn admit_payload(&mut self, frame: Frame<'_>) -> Result<(), Self::Refusal> {
        if frame.payload.len() > MAX_PAYLOAD_BYTES {
            return Err(AdmissionRefusal::PayloadTooLarge {
                actual: frame.payload.len(),
                maximum: MAX_PAYLOAD_BYTES,
            });
        }
        Ok(())
    }

    fn admit_run(&mut self, _frame: Frame<'_>, run: RunRequest) -> Result<(), Self::Refusal> {
        if run.flags & RUN_FLAG_BACKGROUND_RUN == 0
            && run.instruction_budget > MAX_FOREGROUND_INSTRUCTIONS
        {
            return Err(AdmissionRefusal::ForegroundRunBudgetTooLarge {
                actual: run.instruction_budget,
                maximum: MAX_FOREGROUND_INSTRUCTIONS,
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerCloseReason {
    CleanEof,
    TruncatedFrame,
    FrameDeadline,
    IdleDeadline,
    WriteDeadline,
    MalformedFrame,
    OversizedFrame,
    OversizedResponse,
    RawCapacityFailure,
    InvalidEnvelope,
    AdmissionRefused {
        refusal: AdmissionRefusal,
    },
    DeviceFailure,
    ReadIo(io::ErrorKind),
    WriteIo(io::ErrorKind),
    Shutdown,
    Io(io::ErrorKind),
    Background {
        preceding: BackgroundPreceding,
        error: BackgroundRunError,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundPreceding {
    Idle,
    Served { response_wire_bytes: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionEvent {
    Idle,
    Accepted(SocketAddr),
    Served {
        response_wire_bytes: usize,
    },
    Closed {
        peer: SocketAddr,
        reason: PeerCloseReason,
    },
    AdmissionRefused {
        peer: SocketAddr,
        refusal: AdmissionRefusal,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TcpServerPoll {
    pub connection: ConnectionEvent,
    pub background: Option<BackgroundRunReport>,
}

#[derive(Debug)]
pub enum TcpServerError {
    NonLoopbackBind,
    InvalidConfiguration,
    InvalidBufferCapacity,
    Listener(io::ErrorKind),
    CleanupPending {
        peer: Option<SocketAddr>,
        reason: PeerCloseReason,
        error: Option<RuntimeError>,
    },
}

impl std::fmt::Display for TcpServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonLoopbackBind => write!(f, "TCP virtual board only binds loopback addresses"),
            Self::InvalidConfiguration => {
                write!(f, "TCP server limits are outside their finite bounds")
            }
            Self::InvalidBufferCapacity => {
                write!(f, "TCP server buffer capacities exceed fixed limits")
            }
            Self::Listener(kind) => write!(f, "TCP listener error: {kind:?}"),
            Self::CleanupPending {
                peer,
                reason,
                error,
            } => write!(
                f,
                "cleanup pending for {peer:?} after {reason:?}: {error:?}"
            ),
        }
    }
}

impl std::error::Error for TcpServerError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SocketStreamError {
    CleanEof,
    TruncatedFrame,
    FrameDeadline,
    IdleDeadline,
    WriteDeadline,
    ResponseTooLarge,
    ReadIo(io::ErrorKind),
    WriteIo(io::ErrorKind),
}

fn close_reason(error: DeviceStreamError<SocketStreamError>) -> PeerCloseReason {
    match error {
        DeviceStreamError::Stream(SocketStreamError::CleanEof) => PeerCloseReason::CleanEof,
        DeviceStreamError::Stream(SocketStreamError::TruncatedFrame) => {
            PeerCloseReason::TruncatedFrame
        }
        DeviceStreamError::Stream(SocketStreamError::FrameDeadline) => {
            PeerCloseReason::FrameDeadline
        }
        DeviceStreamError::Stream(SocketStreamError::IdleDeadline) => PeerCloseReason::IdleDeadline,
        DeviceStreamError::Stream(SocketStreamError::WriteDeadline) => {
            PeerCloseReason::WriteDeadline
        }
        DeviceStreamError::Stream(SocketStreamError::ResponseTooLarge)
        | DeviceStreamError::ResponseWireFrameTooLarge => PeerCloseReason::OversizedResponse,
        DeviceStreamError::RawFrameTooLarge => PeerCloseReason::RawCapacityFailure,
        DeviceStreamError::IncomingWireFrameTooLarge => PeerCloseReason::OversizedFrame,
        DeviceStreamError::Protocol(_) => PeerCloseReason::MalformedFrame,
        DeviceStreamError::Device(DeviceError::InvalidRequestEnvelope) => {
            PeerCloseReason::InvalidEnvelope
        }
        DeviceStreamError::Device(_) => PeerCloseReason::DeviceFailure,
        DeviceStreamError::Stream(SocketStreamError::ReadIo(kind)) => PeerCloseReason::ReadIo(kind),
        DeviceStreamError::Stream(SocketStreamError::WriteIo(kind)) => {
            PeerCloseReason::WriteIo(kind)
        }
    }
}

/// Owned per-peer server lifecycle. A fresh device is created only after a
/// socket has completed setup; a failed reset keeps the device in custody for
/// an explicit retry instead of moving it out of the state machine.
pub struct OwnedBoardVmTcpServer<
    'a,
    H,
    F,
    const WIRE_BYTES: usize = MAX_WIRE_BYTES,
    const RAW_BYTES: usize = MAX_RAW_BYTES,
    const PAYLOAD_BYTES: usize = MAX_PAYLOAD_BYTES,
> where
    H: BoardHal,
    F: FnMut() -> H,
{
    listener: Option<TcpListener>,
    peer: Option<(
        SocketAddr,
        DeviceStreamEndpoint<TcpDeviceByteStream, WIRE_BYTES, RAW_BYTES, PAYLOAD_BYTES>,
    )>,
    descriptor: DeviceDescriptor<'a>,
    factory: F,
    device: Option<BoardVmDevice<'a, H, 4096, 8, 8>>,
    config: TcpServerConfig,
    cleanup: Option<(Option<SocketAddr>, PeerCloseReason, Option<RuntimeError>)>,
}

pub type CliOwnedBoardVmTcpServer<'a, H, F> = OwnedBoardVmTcpServer<'a, H, F, 1024, 512, 256>;

impl<'a, H, F, const WIRE_BYTES: usize, const RAW_BYTES: usize, const PAYLOAD_BYTES: usize>
    OwnedBoardVmTcpServer<'a, H, F, WIRE_BYTES, RAW_BYTES, PAYLOAD_BYTES>
where
    H: BoardHal,
    F: FnMut() -> H,
{
    pub fn bind_owned(
        address: SocketAddr,
        config: TcpServerConfig,
        descriptor: DeviceDescriptor<'a>,
        factory: F,
    ) -> Result<Self, TcpServerError> {
        if !address.ip().is_loopback() {
            return Err(TcpServerError::NonLoopbackBind);
        }
        if !config.is_valid() {
            return Err(TcpServerError::InvalidConfiguration);
        }
        if WIRE_BYTES == 0
            || RAW_BYTES == 0
            || PAYLOAD_BYTES == 0
            || WIRE_BYTES > MAX_WIRE_BYTES
            || RAW_BYTES > MAX_RAW_BYTES
            || PAYLOAD_BYTES > MAX_PAYLOAD_BYTES
        {
            return Err(TcpServerError::InvalidBufferCapacity);
        }
        let listener =
            TcpListener::bind(address).map_err(|error| TcpServerError::Listener(error.kind()))?;
        listener
            .set_nonblocking(true)
            .map_err(|error| TcpServerError::Listener(error.kind()))?;
        Ok(Self {
            listener: Some(listener),
            peer: None,
            descriptor,
            factory,
            device: None,
            config,
            cleanup: None,
        })
    }

    pub fn local_addr(&self) -> Result<SocketAddr, TcpServerError> {
        self.listener
            .as_ref()
            .ok_or(TcpServerError::Listener(io::ErrorKind::NotConnected))?
            .local_addr()
            .map_err(|error| TcpServerError::Listener(error.kind()))
    }

    pub fn has_active_peer(&self) -> bool {
        self.peer.is_some()
    }

    pub fn retry_cleanup(&mut self) -> Result<(), TcpServerError> {
        let Some((peer, reason, _)) = self.cleanup else {
            return Ok(());
        };
        let result = self
            .device
            .as_mut()
            .expect("cleanup state retains its device")
            .stop_and_reset();
        match result {
            Ok(()) => {
                self.device = None;
                self.cleanup = None;
                Ok(())
            }
            Err(error) => {
                self.cleanup = Some((peer, reason, Some(error)));
                Err(TcpServerError::CleanupPending {
                    peer,
                    reason,
                    error: Some(error),
                })
            }
        }
    }

    pub fn poll(&mut self) -> Result<TcpServerPoll, TcpServerError> {
        if let Some((peer, reason, error)) = self.cleanup {
            return Err(TcpServerError::CleanupPending {
                peer,
                reason,
                error,
            });
        }
        let connection = if self.peer.is_none() {
            let accept_result = self
                .listener
                .as_ref()
                .ok_or(TcpServerError::Listener(io::ErrorKind::NotConnected))?
                .accept();
            match accept_result {
                Ok((stream, peer)) => {
                    let setup = stream
                        .set_nonblocking(true)
                        .and_then(|()| stream.set_nodelay(true));
                    match setup {
                        Ok(()) => {
                            self.peer = Some((
                                peer,
                                DeviceStreamEndpoint::new(TcpDeviceByteStream::new(
                                    stream,
                                    self.config,
                                )),
                            ));
                            self.device =
                                Some(BoardVmDevice::new(self.descriptor, (self.factory)()));
                            ConnectionEvent::Accepted(peer)
                        }
                        Err(error) => ConnectionEvent::Closed {
                            peer,
                            reason: PeerCloseReason::Io(error.kind()),
                        },
                    }
                }
                Err(error) if accept_error_is_transient(error.kind()) => ConnectionEvent::Idle,
                Err(error) => {
                    self.listener = None;
                    return Err(TcpServerError::Listener(error.kind()));
                }
            }
        } else {
            let result = {
                let (_, endpoint) = self.peer.as_mut().expect("active peer");
                let device = self.device.as_mut().expect("active peer device");
                let mut admission = ServerAdmission;
                endpoint.serve_available_with_admission(device, &mut admission)
            };
            match result {
                Ok(DeviceStreamPoll::Idle) => ConnectionEvent::Idle,
                Ok(DeviceStreamPoll::Served(response_wire_bytes)) => ConnectionEvent::Served {
                    response_wire_bytes,
                },
                Err(DeviceStreamAdmissionError::Refused(refusal)) => {
                    let peer = self.peer.as_ref().expect("active peer").0;
                    self.finish_peer(peer, PeerCloseReason::AdmissionRefused { refusal })?;
                    ConnectionEvent::AdmissionRefused { peer, refusal }
                }
                Err(DeviceStreamAdmissionError::Stream(error)) => {
                    let peer = self.peer.as_ref().expect("active peer").0;
                    let reason = close_reason(error);
                    self.finish_peer(peer, reason)?;
                    ConnectionEvent::Closed { peer, reason }
                }
            }
        };
        let background = match connection {
            ConnectionEvent::Idle | ConnectionEvent::Served { .. } => {
                let result = self.device.as_mut().map(|device| {
                    device.poll_background(self.config.background_instruction_budget)
                });
                match result {
                    None | Some(Ok(None)) => None,
                    Some(Ok(Some(report))) => Some(report),
                    Some(Err(error)) => {
                        let preceding = match connection {
                            ConnectionEvent::Idle => BackgroundPreceding::Idle,
                            ConnectionEvent::Served {
                                response_wire_bytes,
                            } => BackgroundPreceding::Served {
                                response_wire_bytes,
                            },
                            _ => unreachable!("background is gated to Idle or Served"),
                        };
                        let peer = self.peer.as_ref().expect("active peer").0;
                        let reason = PeerCloseReason::Background { preceding, error };
                        self.finish_peer(peer, reason)?;
                        return Ok(TcpServerPoll {
                            connection: ConnectionEvent::Closed { peer, reason },
                            background: None,
                        });
                    }
                }
            }
            ConnectionEvent::Accepted(_)
            | ConnectionEvent::Closed { .. }
            | ConnectionEvent::AdmissionRefused { .. } => None,
        };
        Ok(TcpServerPoll {
            connection,
            background,
        })
    }

    fn finish_peer(
        &mut self,
        peer: SocketAddr,
        reason: PeerCloseReason,
    ) -> Result<(), TcpServerError> {
        self.cleanup = Some((Some(peer), reason, None));
        self.peer = None;
        let result = self
            .device
            .as_mut()
            .expect("active peer device")
            .stop_and_reset();
        if let Err(error) = result {
            self.cleanup = Some((Some(peer), reason, Some(error)));
            return Err(TcpServerError::CleanupPending {
                peer: Some(peer),
                reason,
                error: Some(error),
            });
        }
        self.cleanup = None;
        self.device = None;
        Ok(())
    }

    pub fn shutdown(&mut self) -> Result<(), TcpServerError> {
        self.listener = None;
        if let Some((peer, reason, error)) = self.cleanup {
            self.peer = None;
            return Err(TcpServerError::CleanupPending {
                peer,
                reason,
                error,
            });
        }
        let peer = self.peer.as_ref().map(|(peer, _)| *peer);
        self.cleanup = Some((peer, PeerCloseReason::Shutdown, None));
        self.peer = None;
        if let Some(device) = self.device.as_mut() {
            if let Err(error) = device.stop_and_reset() {
                self.cleanup = Some((peer, PeerCloseReason::Shutdown, Some(error)));
                return Err(TcpServerError::CleanupPending {
                    peer,
                    reason: PeerCloseReason::Shutdown,
                    error: Some(error),
                });
            }
        }
        self.cleanup = None;
        self.device = None;
        Ok(())
    }
}

impl<'a, H, F, const WIRE_BYTES: usize, const RAW_BYTES: usize, const PAYLOAD_BYTES: usize> Drop
    for OwnedBoardVmTcpServer<'a, H, F, WIRE_BYTES, RAW_BYTES, PAYLOAD_BYTES>
where
    H: BoardHal,
    F: FnMut() -> H,
{
    fn drop(&mut self) {
        self.listener = None;
        self.peer = None;
        if self.cleanup.is_none() {
            if let Some(device) = self.device.as_mut() {
                let _ = device.stop_and_reset();
            }
        }
    }
}

/// Whether a failed `accept` says nothing about the listener. Besides the two
/// non-blocking outcomes, a peer that gives up while still queued is reported
/// as aborted or reset by some kernels; dropping the listener for that would
/// let one impatient client end the service.
fn accept_error_is_transient(kind: io::ErrorKind) -> bool {
    matches!(
        kind,
        io::ErrorKind::WouldBlock
            | io::ErrorKind::Interrupted
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionReset
    )
}

struct TcpDeviceByteStream {
    stream: TcpStream,
    config: TcpServerConfig,
    last_activity: Instant,
    frame_started: Option<Instant>,
    partial_frame: bool,
}

impl TcpDeviceByteStream {
    fn new(stream: TcpStream, config: TcpServerConfig) -> Self {
        let now = Instant::now();
        Self {
            stream,
            config,
            last_activity: now,
            frame_started: None,
            partial_frame: false,
        }
    }

    fn expired_error(&self, now: Instant) -> Option<SocketStreamError> {
        if let Some(started) = self.frame_started {
            if now.saturating_duration_since(started) >= self.config.frame_timeout {
                return Some(SocketStreamError::FrameDeadline);
            }
        } else if now.saturating_duration_since(self.last_activity) >= self.config.idle_timeout {
            return Some(SocketStreamError::IdleDeadline);
        }
        None
    }

    fn track_byte(&mut self, byte: u8) {
        let now = Instant::now();
        self.last_activity = now;
        if self.frame_started.is_none() {
            self.frame_started = Some(now);
        }
        self.partial_frame = byte != 0;
        if byte == 0 {
            self.frame_started = None;
        }
    }

    fn remaining_until_expiry(&self) -> Duration {
        let now = Instant::now();
        let deadline = self
            .frame_started
            .map(|started| started + self.config.frame_timeout)
            .unwrap_or(self.last_activity + self.config.idle_timeout);
        deadline.saturating_duration_since(now)
    }

    fn try_read_one(&mut self) -> Result<Option<u8>, SocketStreamError> {
        if let Some(error) = self.expired_error(Instant::now()) {
            return Err(error);
        }
        let byte = read_one_from(&mut self.stream, self.partial_frame)?;
        if let Some(error) = self.expired_error(Instant::now()) {
            return Err(error);
        }
        if let Some(byte) = byte {
            self.track_byte(byte);
        }
        Ok(byte)
    }

    fn write_bounded(&mut self, bytes: &[u8]) -> Result<(), SocketStreamError> {
        if bytes.len() > MAX_WIRE_BYTES {
            return Err(SocketStreamError::ResponseTooLarge);
        }
        write_with_deadline(
            &mut self.stream,
            bytes,
            self.config.write_timeout,
            MAX_WIRE_BYTES,
            Instant::now,
            thread::sleep,
        )?;
        self.last_activity = Instant::now();
        self.frame_started = None;
        self.partial_frame = false;
        Ok(())
    }
}

fn read_one_from<R: Read>(
    reader: &mut R,
    partial_frame: bool,
) -> Result<Option<u8>, SocketStreamError> {
    let mut byte = [0u8; 1];
    match reader.read(&mut byte) {
        Ok(0) if partial_frame => Err(SocketStreamError::TruncatedFrame),
        Ok(0) => Err(SocketStreamError::CleanEof),
        Ok(1) => Ok(Some(byte[0])),
        Ok(_) => unreachable!("single-byte read cannot return more than one byte"),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(None),
        Err(error) => Err(SocketStreamError::ReadIo(error.kind())),
    }
}

fn write_with_deadline<W, N, S>(
    writer: &mut W,
    bytes: &[u8],
    timeout: Duration,
    maximum_bytes: usize,
    mut now: N,
    mut wait: S,
) -> Result<(), SocketStreamError>
where
    W: Write,
    N: FnMut() -> Instant,
    S: FnMut(Duration),
{
    if bytes.len() > maximum_bytes {
        return Err(SocketStreamError::ResponseTooLarge);
    }
    let deadline = now() + timeout;
    let mut written = 0usize;
    while written < bytes.len() {
        if now() >= deadline {
            return Err(SocketStreamError::WriteDeadline);
        }
        match writer.write(&bytes[written..]) {
            Ok(0) => return Err(SocketStreamError::WriteIo(io::ErrorKind::WriteZero)),
            Ok(count) if count <= bytes.len() - written => {
                written += count;
                if now() >= deadline {
                    return Err(SocketStreamError::WriteDeadline);
                }
            }
            Ok(_) => return Err(SocketStreamError::WriteIo(io::ErrorKind::InvalidData)),
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock
                    || error.kind() == io::ErrorKind::Interrupted =>
            {
                let remaining = deadline.saturating_duration_since(now());
                if remaining.is_zero() {
                    return Err(SocketStreamError::WriteDeadline);
                }
                wait(WRITE_WAIT_SLICE.min(remaining));
            }
            Err(error) => return Err(SocketStreamError::WriteIo(error.kind())),
        }
    }
    Ok(())
}

impl DeviceByteStream for TcpDeviceByteStream {
    type Error = SocketStreamError;

    fn read_byte(&mut self) -> Result<u8, Self::Error> {
        loop {
            if let Some(byte) = self.try_read_one()? {
                return Ok(byte);
            }
            let remaining = self.remaining_until_expiry();
            if remaining.is_zero() {
                return Err(self
                    .expired_error(Instant::now())
                    .unwrap_or(SocketStreamError::IdleDeadline));
            }
            thread::sleep(WRITE_WAIT_SLICE.min(remaining));
        }
    }

    fn try_read_byte(&mut self) -> Result<Option<u8>, Self::Error> {
        self.try_read_one()
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.write_bounded(bytes)
    }
}

#[cfg(test)]
extern crate self as board_vm_tcp_server;
#[cfg(test)]
#[path = "../tests/owned_lifecycle.rs"]
mod lifecycle_unit;

#[cfg(test)]
mod owned_stream_tests {

    use super::*;
    use std::cell::Cell;
    use std::io::{self, Read, Write};

    struct OneWrite<'a>(&'a Cell<usize>);
    impl<'a> Write for OneWrite<'a> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.set(self.0.get() + 1);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn final_write_at_inclusive_deadline_is_rejected() {
        let start = Instant::now();
        let mut calls = 0;
        let writes = Cell::new(0);
        let result = write_with_deadline(
            &mut OneWrite(&writes),
            b"suffix",
            Duration::from_millis(1),
            MAX_WIRE_BYTES,
            || {
                calls += 1;
                if calls <= 2 {
                    start
                } else {
                    start + Duration::from_millis(1)
                }
            },
            |_| panic!("a complete write must not wait"),
        );
        assert_eq!(result, Err(SocketStreamError::WriteDeadline));
        assert_eq!(writes.get(), 1);
    }

    /// Control: drop `ConnectionAborted` from `accept_error_is_transient`.
    #[test]
    fn a_peer_that_aborts_while_queued_does_not_end_the_listener() {
        for kind in [
            io::ErrorKind::WouldBlock,
            io::ErrorKind::Interrupted,
            io::ErrorKind::ConnectionAborted,
            io::ErrorKind::ConnectionReset,
        ] {
            assert!(accept_error_is_transient(kind), "{kind:?}");
        }
        for kind in [io::ErrorKind::InvalidInput, io::ErrorKind::Other] {
            assert!(!accept_error_is_transient(kind), "{kind:?}");
        }
    }

    struct WouldBlockReader;
    impl Read for WouldBlockReader {
        fn read(&mut self, _out: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::WouldBlock))
        }
    }

    #[test]
    fn would_block_is_a_no_byte_result_for_the_endpoint_layer() {
        let mut reader = WouldBlockReader;
        assert_eq!(read_one_from(&mut reader, false), Ok(None));
    }

    // Source-only body fragment for the existing `owned_stream_tests` module.
    // Its `super`, `Cell`, `io`, `Read`, `Write`, `Duration`, and `Instant`
    // imports are intentionally supplied by the containing module.

    struct ScriptWriter {
        script: Vec<Result<usize, io::ErrorKind>>,
        suffixes: Vec<Vec<u8>>,
        calls: usize,
    }

    impl ScriptWriter {
        fn new(script: Vec<Result<usize, io::ErrorKind>>) -> Self {
            Self {
                script,
                suffixes: Vec::new(),
                calls: 0,
            }
        }
    }

    impl Write for ScriptWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.suffixes.push(bytes.to_vec());
            let result = *self.script.get(self.calls).expect("unexpected write call");
            self.calls += 1;
            result.map_err(io::Error::from)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn fixed_clock(base: Instant) -> impl FnMut() -> Instant {
        move || base
    }

    #[test]
    fn short_writes_preserve_exact_unsent_suffix_without_redispatch() {
        let mut writer = ScriptWriter::new(vec![Ok(2), Ok(1), Ok(3)]);
        let base = Instant::now();
        let result = write_with_deadline(
            &mut writer,
            b"abcdef",
            Duration::from_secs(1),
            MAX_WIRE_BYTES,
            fixed_clock(base),
            |_| {},
        );
        assert_eq!(result, Ok(()));
        assert_eq!(
            writer.suffixes,
            vec![b"abcdef".to_vec(), b"cdef".to_vec(), b"def".to_vec()]
        );
        assert_eq!(writer.calls, 3);
    }

    #[test]
    fn would_block_and_interrupted_preserve_suffix_until_completion() {
        let mut writer = ScriptWriter::new(vec![
            Err(io::ErrorKind::WouldBlock),
            Err(io::ErrorKind::Interrupted),
            Ok(2),
            Ok(2),
        ]);
        let base = Instant::now();
        let mut waits = Vec::new();
        let mut clock_calls = 0;
        let result = write_with_deadline(
            &mut writer,
            b"wxyz",
            Duration::from_millis(2),
            MAX_WIRE_BYTES,
            || {
                clock_calls += 1;
                if clock_calls <= 2 {
                    base
                } else if clock_calls <= 4 {
                    base + Duration::from_millis(1)
                } else {
                    base + Duration::from_micros(1700)
                }
            },
            |duration| waits.push(duration),
        );
        assert_eq!(result, Ok(()));
        assert_eq!(
            writer.suffixes,
            vec![
                b"wxyz".to_vec(),
                b"wxyz".to_vec(),
                b"wxyz".to_vec(),
                b"yz".to_vec()
            ]
        );
        assert_eq!(writer.calls, 4);
        assert_eq!(
            waits,
            vec![Duration::from_millis(1), Duration::from_micros(300)]
        );
    }

    #[test]
    fn expiry_before_first_write_makes_zero_calls() {
        let mut writer = ScriptWriter::new(Vec::new());
        let base = Instant::now();
        let mut clock_calls = 0;
        let result = write_with_deadline(
            &mut writer,
            b"x",
            Duration::from_millis(1),
            MAX_WIRE_BYTES,
            || {
                clock_calls += 1;
                if clock_calls == 1 {
                    base
                } else {
                    base + Duration::from_millis(1)
                }
            },
            |_| panic!("no wait"),
        );
        assert_eq!(result, Err(SocketStreamError::WriteDeadline));
        assert_eq!(writer.calls, 0);
        assert_eq!(clock_calls, 2);
    }

    #[test]
    fn retryable_error_then_deadline_makes_no_extra_attempt() {
        let mut writer = ScriptWriter::new(vec![Err(io::ErrorKind::WouldBlock)]);
        let base = Instant::now();
        let mut clock_calls = 0;
        let result = write_with_deadline(
            &mut writer,
            b"x",
            Duration::from_millis(1),
            MAX_WIRE_BYTES,
            || {
                clock_calls += 1;
                if clock_calls <= 2 {
                    base
                } else {
                    base + Duration::from_millis(1)
                }
            },
            |_| {},
        );
        assert_eq!(result, Err(SocketStreamError::WriteDeadline));
        assert_eq!(writer.calls, 1);
    }

    #[test]
    fn write_failures_and_bounds_are_typed_errors_without_panic() {
        let base = Instant::now();
        let mut zero = ScriptWriter::new(vec![Ok(0)]);
        assert_eq!(
            write_with_deadline(
                &mut zero,
                b"x",
                Duration::from_secs(1),
                MAX_WIRE_BYTES,
                fixed_clock(base),
                |_| panic!("zero write must not wait")
            ),
            Err(SocketStreamError::WriteIo(io::ErrorKind::WriteZero))
        );
        let mut hard = ScriptWriter::new(vec![Err(io::ErrorKind::BrokenPipe)]);
        assert_eq!(
            write_with_deadline(
                &mut hard,
                b"x",
                Duration::from_secs(1),
                MAX_WIRE_BYTES,
                fixed_clock(base),
                |_| panic!("hard error must not wait")
            ),
            Err(SocketStreamError::WriteIo(io::ErrorKind::BrokenPipe))
        );
        let mut over = ScriptWriter::new(vec![Ok(2)]);
        assert_eq!(
            write_with_deadline(
                &mut over,
                b"x",
                Duration::from_secs(1),
                MAX_WIRE_BYTES,
                fixed_clock(base),
                |_| panic!("over-report must not wait")
            ),
            Err(SocketStreamError::WriteIo(io::ErrorKind::InvalidData))
        );
        let mut oversized = ScriptWriter::new(Vec::new());
        let bytes = vec![0u8; 1025];
        assert_eq!(
            write_with_deadline(
                &mut oversized,
                &bytes,
                Duration::from_secs(1),
                1024,
                fixed_clock(base),
                |_| panic!("oversize must not wait")
            ),
            Err(SocketStreamError::ResponseTooLarge)
        );
        assert_eq!(oversized.calls, 0);
    }

    struct ReadScript(Option<io::Result<usize>>);
    impl Read for ReadScript {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if matches!(self.0, Some(Ok(1))) {
                out[0] = 0x5a;
            }
            self.0.take().expect("scripted read consumed once")
        }
    }

    #[test]
    fn read_one_maps_retry_eof_partial_eof_and_hard_io_exactly() {
        assert_eq!(
            read_one_from(
                &mut ReadScript(Some(Err(io::Error::from(io::ErrorKind::Interrupted)))),
                false
            ),
            Ok(None)
        );
        assert_eq!(
            read_one_from(
                &mut ReadScript(Some(Err(io::Error::from(io::ErrorKind::WouldBlock)))),
                false
            ),
            Ok(None)
        );
        assert_eq!(
            read_one_from(&mut ReadScript(Some(Ok(0))), false),
            Err(SocketStreamError::CleanEof)
        );
        assert_eq!(
            read_one_from(&mut ReadScript(Some(Ok(0))), true),
            Err(SocketStreamError::TruncatedFrame)
        );
        assert_eq!(
            read_one_from(
                &mut ReadScript(Some(Err(io::Error::from(io::ErrorKind::ConnectionReset)))),
                false
            ),
            Err(SocketStreamError::ReadIo(io::ErrorKind::ConnectionReset))
        );
        assert_eq!(
            read_one_from(&mut ReadScript(Some(Ok(1))), false),
            Ok(Some(0x5a))
        );
    }

    #[test]
    fn tcp_config_accepts_only_finite_caps_and_positive_budget() {
        let valid = [
            TcpServerConfig::default().with_timeouts(
                Duration::from_secs(60),
                Duration::from_secs(300),
                Duration::from_secs(30),
            ),
            TcpServerConfig::default().with_background_instruction_budget(100_000),
        ];
        for config in valid {
            assert!(config.is_valid());
        }
        for config in [
            TcpServerConfig::default().with_timeouts(
                Duration::ZERO,
                Duration::from_secs(300),
                Duration::from_secs(30),
            ),
            TcpServerConfig::default().with_timeouts(
                Duration::from_nanos(1),
                Duration::from_secs(300) + Duration::from_nanos(1),
                Duration::from_secs(30),
            ),
            TcpServerConfig::default().with_timeouts(
                Duration::from_secs(60) + Duration::from_nanos(1),
                Duration::from_secs(300),
                Duration::from_secs(30),
            ),
            TcpServerConfig::default().with_timeouts(
                Duration::from_secs(60),
                Duration::from_secs(300),
                Duration::from_secs(30) + Duration::from_nanos(1),
            ),
            TcpServerConfig::default().with_timeouts(
                Duration::from_secs(60),
                Duration::ZERO,
                Duration::from_secs(30),
            ),
            TcpServerConfig::default().with_timeouts(
                Duration::from_secs(60),
                Duration::from_secs(300),
                Duration::ZERO,
            ),
            TcpServerConfig::default().with_background_instruction_budget(0),
            TcpServerConfig::default().with_background_instruction_budget(100_001),
        ] {
            assert!(!config.is_valid());
        }
    }
}

#[cfg(test)]
mod adapter_unit_tests {
    use super::*;
    use std::net::Shutdown;

    fn connected_pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let peer = TcpStream::connect_timeout(&address, Duration::from_secs(10)).unwrap();
        peer.set_write_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let accepted = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("bounded accept failed: {error}"),
            }
        };
        (accepted, peer)
    }

    #[test]
    fn blocking_adapter_reads_complete_and_truncated_frames() {
        let (accepted, mut peer) = connected_pair();
        accepted.set_nonblocking(true).unwrap();
        peer.write_all(&[0x31, 0]).unwrap();
        peer.shutdown(Shutdown::Write).unwrap();
        let mut stream = TcpDeviceByteStream::new(accepted, TcpServerConfig::default());
        assert_eq!(stream.read_byte(), Ok(0x31));
        assert_eq!(stream.read_byte(), Ok(0));
        assert_eq!(stream.read_byte(), Err(SocketStreamError::CleanEof));

        let (accepted, mut peer) = connected_pair();
        accepted.set_nonblocking(true).unwrap();
        peer.write_all(&[0x32]).unwrap();
        peer.shutdown(Shutdown::Write).unwrap();
        let mut stream = TcpDeviceByteStream::new(accepted, TcpServerConfig::default());
        assert_eq!(stream.read_byte(), Ok(0x32));
        assert_eq!(stream.read_byte(), Err(SocketStreamError::TruncatedFrame));
    }

    #[test]
    fn blocking_adapter_write_enforces_response_bound_and_exact_bytes() {
        let (accepted, mut peer) = connected_pair();
        accepted.set_nonblocking(true).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut stream = TcpDeviceByteStream::new(accepted, TcpServerConfig::default());
        assert_eq!(
            stream.write_all(&[0u8; 1025]),
            Err(SocketStreamError::ResponseTooLarge)
        );
        let expected: Vec<u8> = (0..1024).map(|index| index as u8).collect();
        stream.write_all(&expected).unwrap();
        drop(stream);
        let mut actual = vec![0u8; 1024];
        peer.read_exact(&mut actual).unwrap();
        assert_eq!(actual, expected);
        let mut eof = [0u8; 1];
        assert_eq!(peer.read(&mut eof).unwrap(), 0);
    }

    #[test]
    fn blocking_adapter_reports_idle_and_partial_frame_deadlines() {
        let (accepted, _peer) = connected_pair();
        accepted.set_nonblocking(true).unwrap();
        let idle_config = TcpServerConfig::default().with_timeouts(
            Duration::from_millis(40),
            Duration::from_millis(20),
            Duration::from_secs(1),
        );
        let mut stream = TcpDeviceByteStream::new(accepted, idle_config);
        assert_eq!(stream.read_byte(), Err(SocketStreamError::IdleDeadline));

        let (accepted, mut peer) = connected_pair();
        accepted.set_nonblocking(true).unwrap();
        peer.write_all(&[0x33]).unwrap();
        let partial_config = TcpServerConfig::default().with_timeouts(
            Duration::from_millis(40),
            Duration::from_secs(1),
            Duration::from_secs(1),
        );
        let mut stream = TcpDeviceByteStream::new(accepted, partial_config);
        assert_eq!(stream.read_byte(), Ok(0x33));
        assert_eq!(stream.read_byte(), Err(SocketStreamError::FrameDeadline));
    }

    #[test]
    fn close_reason_preserves_typed_adapter_failures() {
        assert_eq!(
            close_reason(DeviceStreamError::Device(
                DeviceError::InvalidRequestEnvelope
            )),
            PeerCloseReason::InvalidEnvelope
        );
        assert_eq!(
            close_reason(DeviceStreamError::Device(DeviceError::OutputTooSmall)),
            PeerCloseReason::DeviceFailure
        );
        assert_eq!(
            close_reason(DeviceStreamError::Stream(SocketStreamError::ReadIo(
                io::ErrorKind::ConnectionReset
            ))),
            PeerCloseReason::ReadIo(io::ErrorKind::ConnectionReset)
        );
        assert_eq!(
            close_reason(DeviceStreamError::Stream(SocketStreamError::WriteIo(
                io::ErrorKind::BrokenPipe
            ))),
            PeerCloseReason::WriteIo(io::ErrorKind::BrokenPipe)
        );
        assert_eq!(
            close_reason(DeviceStreamError::Stream(SocketStreamError::WriteDeadline)),
            PeerCloseReason::WriteDeadline
        );
    }

    #[test]
    fn retry_cleanup_is_idempotent_without_pending_device() {
        let mut server = CliOwnedBoardVmTcpServer::bind_owned(
            (std::net::Ipv4Addr::LOCALHOST, 0).into(),
            TcpServerConfig::default(),
            DeviceDescriptor::blink_mvp("adapter-unit", 0x1234),
            board_vm_loopback::FakeHal::new,
        )
        .unwrap();
        server.retry_cleanup().unwrap();
        server.retry_cleanup().unwrap();
        server.shutdown().unwrap();
        server.retry_cleanup().unwrap();
    }
}
