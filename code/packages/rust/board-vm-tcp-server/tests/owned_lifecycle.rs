//! Source-first tests for the owned server candidate. Rebind this fragment as
//! `board-vm-tcp-server/tests/owned_lifecycle.rs`; it uses no private fields.

use std::cell::Cell;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use board_vm_device::DeviceDescriptor;
use board_vm_host::{HostSession, DEFAULT_PROGRAM_ID};
use board_vm_ir::CapabilitySet;
use board_vm_loopback::FakeHal;
use board_vm_protocol::encode_wire_frame;
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level, RuntimeErrorKind};
use board_vm_tcp_server::TcpServerPoll;
use board_vm_tcp_server::{
    ConnectionEvent, OwnedBoardVmTcpServer, PeerCloseReason, TcpServerConfig, TcpServerError,
};

fn loopback() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
}

fn descriptor() -> DeviceDescriptor<'static> {
    DeviceDescriptor::blink_mvp("owned-test", 0x1234_5678)
}

fn connect_peer(address: SocketAddr) -> TcpStream {
    let peer = TcpStream::connect_timeout(&address, Duration::from_secs(1)).unwrap();
    peer.set_write_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
    peer
}

const BLINK_MODULE: [u8; 36] = [
    0x42, 0x56, 0x4D, 0x31, 0x01, 0x01, 0x04, 0x00, 0x1A, 0x12, 0x0D, 0x12, 0x01, 0x40, 0x01, 0x20,
    0x11, 0x40, 0x02, 0x13, 0xFA, 0x00, 0x40, 0x10, 0x20, 0x10, 0x40, 0x02, 0x13, 0xFA, 0x00, 0x40,
    0x10, 0x30, 0xEC, 0x00,
];

#[derive(Clone)]
struct ScriptedHal {
    inner: FakeHal,
    fail_closes: Rc<Cell<usize>>,
    fail_writes: Rc<Cell<usize>>,
    close_attempts: Rc<Cell<usize>>,
    records: Rc<RefCell<Vec<HalRecord>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HalRecord {
    Open { pin: u16, token: u32 },
    Write { token: u32 },
    Close { token: u32 },
}

impl ScriptedHal {
    fn new(
        fail_closes: Rc<Cell<usize>>,
        fail_writes: Rc<Cell<usize>>,
        close_attempts: Rc<Cell<usize>>,
        records: Rc<RefCell<Vec<HalRecord>>>,
    ) -> Self {
        Self {
            inner: FakeHal::new(),
            fail_closes,
            fail_writes,
            close_attempts,
            records,
        }
    }
}

impl BoardHal for ScriptedHal {
    fn capabilities(&self) -> CapabilitySet {
        self.inner.capabilities()
    }
    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        let token = self.inner.gpio_open(pin, mode)?;
        self.records
            .borrow_mut()
            .push(HalRecord::Open { pin, token });
        Ok(token)
    }
    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        self.records.borrow_mut().push(HalRecord::Write { token });
        if self.fail_writes.get() != 0 {
            self.fail_writes.set(self.fail_writes.get() - 1);
            return Err(HalError::BoardFault);
        }
        self.inner.gpio_write(token, level)
    }
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        self.inner.gpio_read(token)
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.close_attempts.set(self.close_attempts.get() + 1);
        self.records.borrow_mut().push(HalRecord::Close { token });
        if self.fail_closes.get() != 0 {
            self.fail_closes.set(self.fail_closes.get() - 1);
            return Err(HalError::BoardFault);
        }
        self.inner.gpio_close(token)
    }
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.inner.sleep_ms(duration_ms)
    }
    fn now_ms(&self) -> u32 {
        self.inner.now_ms()
    }
}

/// Poll until something happens, for at most one second.
///
/// The server is non-blocking and caller-polled: a `poll` with nothing in the
/// accept queue answers `Idle`, which is correct, not a lost connection. A
/// client's `connect` returning does not mean the listener's queue already
/// holds the connection (the kernel finishes its side of the handshake on its
/// own schedule), so a test that wants `Accepted` must wait for it here
/// rather than require it of the first poll.
fn poll_until_non_idle<H, F, const W: usize, const R: usize, const P: usize>(
    server: &mut OwnedBoardVmTcpServer<'static, H, F, W, R, P>,
) -> TcpServerPoll
where
    H: BoardHal,
    F: FnMut() -> H,
{
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let poll = server.poll().unwrap();
        if poll.connection != ConnectionEvent::Idle {
            return poll;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
}

fn send_raw<H, F, const W: usize, const R: usize, const P: usize>(
    server: &mut OwnedBoardVmTcpServer<'static, H, F, W, R, P>,
    peer: &mut TcpStream,
    raw: &[u8],
) -> TcpServerPoll
where
    H: BoardHal,
    F: FnMut() -> H,
{
    let mut wire = [0u8; 1024];
    let wire_len = encode_wire_frame(raw, &mut wire).unwrap();
    peer.write_all(&wire[..wire_len]).unwrap();
    poll_until_non_idle(server)
}

fn upload_blink<H, F, const W: usize, const R: usize, const P: usize>(
    server: &mut OwnedBoardVmTcpServer<'static, H, F, W, R, P>,
    peer: &mut TcpStream,
) where
    H: BoardHal,
    F: FnMut() -> H,
{
    let mut session = HostSession::new();
    let module = &BLINK_MODULE;
    let mut payload = [0u8; 256];
    let mut raw = [0u8; 320];
    let begin = session
        .program_begin_frame(DEFAULT_PROGRAM_ID, module, &mut payload, &mut raw)
        .unwrap();
    send_raw(server, peer, &raw[..begin.len]);
    let chunk = session
        .program_chunk_frame(DEFAULT_PROGRAM_ID, 0, module, &mut payload, &mut raw)
        .unwrap();
    send_raw(server, peer, &raw[..chunk.len]);
    let end = session
        .program_end_frame(DEFAULT_PROGRAM_ID, &mut payload, &mut raw)
        .unwrap();
    send_raw(server, peer, &raw[..end.len]);
}

fn drain_responses(peer: &mut TcpStream, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(1);
    peer.set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    for _ in 0..count {
        let mut frame = Vec::new();
        loop {
            assert!(Instant::now() < deadline);
            let mut byte = [0u8; 1];
            match peer.read(&mut byte) {
                Ok(1) => {
                    frame.push(byte[0]);
                    if byte[0] == 0 {
                        break;
                    }
                }
                Ok(0) => panic!("peer closed before response drain completed"),
                Ok(_) => unreachable!(),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => continue,
                Err(error) => panic!("response drain failed: {error:?}"),
            }
        }
        assert!(frame.len() <= 1024);
    }
    peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
}

fn drive_background_failure<F>(
    server: &mut OwnedBoardVmTcpServer<'static, ScriptedHal, F, 1024, 512, 256>,
    peer: &mut TcpStream,
) -> TcpServerError
where
    F: FnMut() -> ScriptedHal,
{
    upload_blink(server, peer);
    let mut session = HostSession::new();
    let mut payload = [0u8; 256];
    let mut raw = [0u8; 320];
    let run = session
        .run_background_frame(DEFAULT_PROGRAM_ID, 3, &mut payload, &mut raw)
        .unwrap();
    let mut wire = [0u8; 1024];
    let wire_len = encode_wire_frame(&raw[..run.len], &mut wire).unwrap();
    peer.write_all(&wire[..wire_len]).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match server.poll() {
            Err(error) => return error,
            Ok(_) => {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

#[test]
fn accepted_poll_never_schedules_background_and_second_peer_waits() {
    let factory_calls = Rc::new(Cell::new(0));
    let calls = factory_calls.clone();
    let mut server = OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
        loopback(),
        TcpServerConfig::default(),
        descriptor(),
        move || {
            calls.set(calls.get() + 1);
            FakeHal::new()
        },
    )
    .unwrap();
    let address = server.local_addr().unwrap();
    let first = connect_peer(address);
    let accepted = poll_until_non_idle(&mut server);
    assert!(matches!(accepted.connection, ConnectionEvent::Accepted(_)));
    assert_eq!(accepted.background, None);
    let _second = connect_peer(address);
    assert_eq!(server.poll().unwrap().connection, ConnectionEvent::Idle);
    assert_eq!(factory_calls.get(), 1);
    drop(first);
    server.shutdown().unwrap();
}

#[test]
fn literal_ping_is_served_without_background_dispatch() {
    const PING_RAW: [u8; 8] = [0x01, 0x00, 0x14, 0x01, 0x22, 0x00, 0x52, 0xCD];
    let mut server = OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
        loopback(),
        TcpServerConfig::default(),
        descriptor(),
        FakeHal::new,
    )
    .unwrap();
    let address = server.local_addr().unwrap();
    let mut peer = connect_peer(address);
    assert!(matches!(
        poll_until_non_idle(&mut server).connection,
        ConnectionEvent::Accepted(_)
    ));
    let poll = send_raw(&mut server, &mut peer, &PING_RAW);
    assert!(
        matches!(poll.connection, ConnectionEvent::Served { response_wire_bytes } if response_wire_bytes == 10)
    );
    assert_eq!(poll.background, None);
    peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
    let mut response = [0u8; 10];
    peer.read_exact(&mut response).unwrap();
    assert_eq!(
        response,
        [0x06, 0x01, 0x02, 0x15, 0x01, 0x22, 0x03, 0x65, 0xFF, 0x00]
    );
    peer.shutdown(Shutdown::Write).unwrap();
    assert!(matches!(
        poll_until_non_idle(&mut server).connection,
        ConnectionEvent::Closed {
            reason: PeerCloseReason::CleanEof,
            ..
        }
    ));
    server.shutdown().unwrap();
}

#[test]
fn eof_resets_before_fresh_factory_accept() {
    let factory_calls = Rc::new(Cell::new(0));
    let calls = factory_calls.clone();
    let mut server = OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
        loopback(),
        TcpServerConfig::default(),
        descriptor(),
        move || {
            calls.set(calls.get() + 1);
            FakeHal::new()
        },
    )
    .unwrap();
    let address = server.local_addr().unwrap();
    let first = connect_peer(address);
    assert!(matches!(
        poll_until_non_idle(&mut server).connection,
        ConnectionEvent::Accepted(_)
    ));
    first.shutdown(Shutdown::Both).unwrap();
    assert!(matches!(
        poll_until_non_idle(&mut server).connection,
        ConnectionEvent::Closed {
            reason: PeerCloseReason::CleanEof,
            ..
        }
    ));
    let second = connect_peer(address);
    assert!(matches!(
        poll_until_non_idle(&mut server).connection,
        ConnectionEvent::Accepted(_)
    ));
    assert_eq!(factory_calls.get(), 2);
    drop(second);
    server.shutdown().unwrap();
}

#[test]
fn clean_eof_with_live_handle_runs_cleanup_before_next_accept() {
    let records = Rc::new(RefCell::new(Vec::new()));
    let expected_records = records.clone();
    let mut server = OwnedBoardVmTcpServer::<'static, ScriptedHal, _, 1024, 512, 256>::bind_owned(
        loopback(),
        TcpServerConfig::default().with_background_instruction_budget(3),
        descriptor(),
        || {
            ScriptedHal::new(
                Rc::new(Cell::new(0)),
                Rc::new(Cell::new(0)),
                Rc::new(Cell::new(0)),
                expected_records.clone(),
            )
        },
    )
    .unwrap();
    let address = server.local_addr().unwrap();
    let mut peer = connect_peer(address);
    assert!(matches!(
        poll_until_non_idle(&mut server).connection,
        ConnectionEvent::Accepted(_)
    ));
    upload_blink(&mut server, &mut peer);
    let mut session = HostSession::new();
    let mut payload = [0u8; 256];
    let mut raw = [0u8; 320];
    let run = session
        .run_background_frame(DEFAULT_PROGRAM_ID, 3, &mut payload, &mut raw)
        .unwrap();
    let mut wire = [0u8; 1024];
    let wire_len = encode_wire_frame(&raw[..run.len], &mut wire).unwrap();
    peer.write_all(&wire[..wire_len]).unwrap();
    let run_poll = poll_until_non_idle(&mut server);
    assert!(matches!(
        run_poll.connection,
        ConnectionEvent::Served { .. }
    ));
    assert_eq!(
        run_poll.background.map(|report| report.open_handles),
        Some(1)
    );
    drain_responses(&mut peer, 4);
    peer.shutdown(Shutdown::Write).unwrap();
    let closed = poll_until_non_idle(&mut server);
    assert!(matches!(
        closed.connection,
        ConnectionEvent::Closed {
            reason: PeerCloseReason::CleanEof,
            ..
        }
    ));
    let records = records.borrow();
    assert_eq!(
        records.first(),
        Some(&HalRecord::Open { pin: 13, token: 1 })
    );
    assert!(records.contains(&HalRecord::Write { token: 1 }));
    assert_eq!(records.last(), Some(&HalRecord::Close { token: 1 }));
    server.shutdown().unwrap();
}

#[test]
fn zero_configured_background_budget_is_rejected_before_bind() {
    let result = OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
        loopback(),
        TcpServerConfig::default().with_background_instruction_budget(0),
        descriptor(),
        FakeHal::new,
    );
    assert!(matches!(result, Err(TcpServerError::InvalidConfiguration)));
}

#[test]
fn scheduled_background_failure_retains_preceding_served_and_cleanup_custody() {
    let close_failures = Rc::new(Cell::new(1));
    let write_failures = Rc::new(Cell::new(1));
    let close_attempts = Rc::new(Cell::new(0));
    let records = Rc::new(RefCell::new(Vec::new()));
    let factory_close_failures = close_failures.clone();
    let factory_write_failures = write_failures.clone();
    let factory_close_attempts = close_attempts.clone();
    let factory_records = records.clone();
    let mut server = OwnedBoardVmTcpServer::<'static, ScriptedHal, _, 1024, 512, 256>::bind_owned(
        loopback(),
        TcpServerConfig::default().with_background_instruction_budget(3),
        descriptor(),
        move || {
            ScriptedHal::new(
                factory_close_failures.clone(),
                factory_write_failures.clone(),
                factory_close_attempts.clone(),
                factory_records.clone(),
            )
        },
    )
    .unwrap();
    let address = server.local_addr().unwrap();
    let mut peer = connect_peer(address);
    assert!(matches!(
        poll_until_non_idle(&mut server).connection,
        ConnectionEvent::Accepted(_)
    ));
    upload_blink(&mut server, &mut peer);
    let mut session = HostSession::new();
    let mut payload = [0u8; 256];
    let mut raw = [0u8; 320];
    let run = session
        .run_background_frame(DEFAULT_PROGRAM_ID, 3, &mut payload, &mut raw)
        .unwrap();
    let mut wire = [0u8; 1024];
    let wire_len = encode_wire_frame(&raw[..run.len], &mut wire).unwrap();
    peer.write_all(&wire[..wire_len]).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    let error = loop {
        match server.poll() {
            Err(error) => break error,
            Ok(_) => {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(1));
            }
        }
    };
    let expected_peer = peer.local_addr().unwrap();
    match error {
        TcpServerError::CleanupPending {
            peer: Some(actual_peer),
            reason:
                PeerCloseReason::Background {
                    preceding:
                        board_vm_tcp_server::BackgroundPreceding::Served {
                            response_wire_bytes: 24,
                        },
                    error:
                        board_vm_device::BackgroundRunError::Runtime(board_vm_runtime::RuntimeError {
                            ip: 8,
                            kind: RuntimeErrorKind::BoardFault,
                        }),
                },
            error:
                Some(board_vm_runtime::RuntimeError {
                    ip: 0,
                    kind: RuntimeErrorKind::BoardFault,
                }),
        } => assert_eq!(actual_peer, expected_peer),
        other => panic!("unexpected cleanup result: {other:?}"),
    }
    assert!(matches!(
        server.poll(),
        Err(TcpServerError::CleanupPending { .. })
    ));
    let attempts_before_shutdown = close_attempts.get();
    assert!(matches!(
        server.shutdown(),
        Err(TcpServerError::CleanupPending { .. })
    ));
    assert_eq!(close_attempts.get(), attempts_before_shutdown);
    assert!(server.retry_cleanup().is_ok());
    assert_eq!(close_attempts.get(), attempts_before_shutdown + 1);
    assert_eq!(
        records.borrow().as_slice(),
        &[
            HalRecord::Open { pin: 13, token: 1 },
            HalRecord::Write { token: 1 },
            HalRecord::Close { token: 1 },
            HalRecord::Close { token: 1 },
        ]
    );
}

#[test]
fn scheduled_background_failure_with_successful_cleanup_allows_fresh_factory_peer() {
    let write_failures = Rc::new(Cell::new(1));
    let close_attempts = Rc::new(Cell::new(0));
    let factory_calls = Rc::new(Cell::new(0));
    let records = Rc::new(RefCell::new(Vec::new()));
    let factory_write_failures = write_failures.clone();
    let factory_close_attempts = close_attempts.clone();
    let factory_calls_seen = factory_calls.clone();
    let factory_records = records.clone();
    let mut server = OwnedBoardVmTcpServer::<'static, ScriptedHal, _, 1024, 512, 256>::bind_owned(
        loopback(),
        TcpServerConfig::default().with_background_instruction_budget(3),
        descriptor(),
        move || {
            factory_calls_seen.set(factory_calls_seen.get() + 1);
            ScriptedHal::new(
                Rc::new(Cell::new(0)),
                factory_write_failures.clone(),
                factory_close_attempts.clone(),
                factory_records.clone(),
            )
        },
    )
    .unwrap();
    let address = server.local_addr().unwrap();
    let mut peer = connect_peer(address);
    let first_peer = peer.local_addr().unwrap();
    assert!(matches!(
        poll_until_non_idle(&mut server).connection,
        ConnectionEvent::Accepted(_)
    ));
    upload_blink(&mut server, &mut peer);
    let mut session = HostSession::new();
    let mut payload = [0u8; 256];
    let mut raw = [0u8; 320];
    let run = session
        .run_background_frame(DEFAULT_PROGRAM_ID, 3, &mut payload, &mut raw)
        .unwrap();
    let mut wire = [0u8; 1024];
    let wire_len = encode_wire_frame(&raw[..run.len], &mut wire).unwrap();
    peer.write_all(&wire[..wire_len]).unwrap();
    let closed = poll_until_non_idle(&mut server);
    match closed.connection {
        ConnectionEvent::Closed {
            peer: closed_peer,
            reason:
                PeerCloseReason::Background {
                    preceding:
                        board_vm_tcp_server::BackgroundPreceding::Served {
                            response_wire_bytes: 24,
                        },
                    error:
                        board_vm_device::BackgroundRunError::Runtime(board_vm_runtime::RuntimeError {
                            ip: 8,
                            kind: RuntimeErrorKind::BoardFault,
                        }),
                },
        } => assert_eq!(closed_peer, first_peer),
        other => panic!("unexpected background close: {other:?}"),
    }
    assert_eq!(closed.background, None);
    assert_eq!(close_attempts.get(), 1);
    assert_eq!(factory_calls.get(), 1);
    assert_eq!(
        records.borrow().as_slice(),
        &[
            HalRecord::Open { pin: 13, token: 1 },
            HalRecord::Write { token: 1 },
            HalRecord::Close { token: 1 },
        ]
    );
    let next = connect_peer(address);
    let next_peer = next.local_addr().unwrap();
    let accepted = poll_until_non_idle(&mut server);
    assert!(matches!(accepted.connection, ConnectionEvent::Accepted(peer) if peer == next_peer));
    assert_eq!(factory_calls.get(), 2);
    assert_eq!(accepted.background, None);
    drop(next);
    server.shutdown().unwrap();
}

#[test]
fn queued_peer_waits_for_explicit_retry_before_accept() {
    let close_failures = Rc::new(Cell::new(1));
    let write_failures = Rc::new(Cell::new(1));
    let close_attempts = Rc::new(Cell::new(0));
    let factory_calls = Rc::new(Cell::new(0));
    let records = Rc::new(RefCell::new(Vec::new()));
    let cf = close_failures.clone();
    let wf = write_failures.clone();
    let ca = close_attempts.clone();
    let fc = factory_calls.clone();
    let rec = records.clone();
    let mut server = OwnedBoardVmTcpServer::<'static, ScriptedHal, _, 1024, 512, 256>::bind_owned(
        loopback(),
        TcpServerConfig::default().with_background_instruction_budget(3),
        descriptor(),
        move || {
            fc.set(fc.get() + 1);
            ScriptedHal::new(cf.clone(), wf.clone(), ca.clone(), rec.clone())
        },
    )
    .unwrap();
    let address = server.local_addr().unwrap();
    let mut first = connect_peer(address);
    let first_addr = first.local_addr().unwrap();
    assert!(matches!(
        poll_until_non_idle(&mut server).connection,
        ConnectionEvent::Accepted(_)
    ));
    let error = drive_background_failure(&mut server, &mut first);
    assert!(matches!(
        error,
        TcpServerError::CleanupPending {
            peer: Some(peer),
            reason: PeerCloseReason::Background { .. },
            error: Some(_),
        } if peer == first_addr
    ));
    let queued = connect_peer(address);
    assert_eq!(factory_calls.get(), 1);
    assert!(matches!(
        server.poll(),
        Err(TcpServerError::CleanupPending { .. })
    ));
    assert_eq!(close_attempts.get(), 1);
    assert!(server.retry_cleanup().is_ok());
    assert_eq!(close_attempts.get(), 2);
    assert_eq!(factory_calls.get(), 1);
    let accepted = poll_until_non_idle(&mut server);
    assert!(
        matches!(accepted.connection, ConnectionEvent::Accepted(peer) if peer == queued.local_addr().unwrap())
    );
    assert_eq!(factory_calls.get(), 2);
    drop(first);
    drop(queued);
    server.shutdown().unwrap();
}

#[test]
fn pending_drop_does_not_implicitly_retry_cleanup() {
    let close_failures = Rc::new(Cell::new(1));
    let write_failures = Rc::new(Cell::new(1));
    let close_attempts = Rc::new(Cell::new(0));
    let records = Rc::new(RefCell::new(Vec::new()));
    let cf = close_failures.clone();
    let wf = write_failures.clone();
    let ca = close_attempts.clone();
    let rec = records.clone();
    let mut server = OwnedBoardVmTcpServer::<'static, ScriptedHal, _, 1024, 512, 256>::bind_owned(
        loopback(),
        TcpServerConfig::default().with_background_instruction_budget(3),
        descriptor(),
        move || ScriptedHal::new(cf.clone(), wf.clone(), ca.clone(), rec.clone()),
    )
    .unwrap();
    let address = server.local_addr().unwrap();
    let mut peer = connect_peer(address);
    assert!(matches!(
        poll_until_non_idle(&mut server).connection,
        ConnectionEvent::Accepted(_)
    ));
    let error = drive_background_failure(&mut server, &mut peer);
    assert!(matches!(
        error,
        TcpServerError::CleanupPending { error: Some(_), .. }
    ));
    assert_eq!(close_attempts.get(), 1);
    drop(peer);
    drop(server);
    assert_eq!(close_attempts.get(), 1);
}

mod p1_23_owned_server {
    use super::*;
    use std::io::Read;

    fn start_live_handle<F>(
        server: &mut OwnedBoardVmTcpServer<'static, ScriptedHal, F, 1024, 512, 256>,
        peer: &mut TcpStream,
    ) where
        F: FnMut() -> ScriptedHal,
    {
        upload_blink(server, peer);
        let mut session = HostSession::new();
        let mut payload = [0u8; 256];
        let mut raw = [0u8; 320];
        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 3, &mut payload, &mut raw)
            .unwrap();
        let poll = send_raw(server, peer, &raw[..run.len]);
        assert!(matches!(
            poll.connection,
            ConnectionEvent::Served {
                response_wire_bytes: 24
            }
        ));
        assert_eq!(poll.background.map(|report| report.open_handles), Some(1));
        drain_responses(peer, 4);
    }

    fn read_one_wire(peer: &mut TcpStream) -> Vec<u8> {
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let mut bytes = Vec::new();
        loop {
            let mut byte = [0u8; 1];
            peer.read_exact(&mut byte).unwrap();
            bytes.push(byte[0]);
            if byte[0] == 0 {
                return bytes;
            }
            assert!(bytes.len() <= 1024);
        }
    }

    fn assert_exact_wire(peer: &mut TcpStream, expected: &[u8]) {
        let actual = read_one_wire(peer);
        assert_eq!(actual, expected);
    }

    fn assert_shutdown_pending(error: TcpServerError, expected_peer: SocketAddr) {
        assert!(matches!(
            error,
            TcpServerError::CleanupPending {
                peer: Some(peer),
                reason: PeerCloseReason::Shutdown,
                error: Some(board_vm_runtime::RuntimeError { ip: 0, kind: RuntimeErrorKind::BoardFault }),
            } if peer == expected_peer
        ));
    }

    #[test]
    fn active_shutdown_quarantines_live_token_until_explicit_retry() {
        let close_failures = Rc::new(Cell::new(2));
        let close_attempts = Rc::new(Cell::new(0));
        let records = Rc::new(RefCell::new(Vec::new()));
        let cf = close_failures.clone();
        let ca = close_attempts.clone();
        let rec = records.clone();
        let mut server =
            OwnedBoardVmTcpServer::<'static, ScriptedHal, _, 1024, 512, 256>::bind_owned(
                loopback(),
                TcpServerConfig::default().with_background_instruction_budget(3),
                descriptor(),
                move || {
                    ScriptedHal::new(cf.clone(), Rc::new(Cell::new(0)), ca.clone(), rec.clone())
                },
            )
            .unwrap();
        let address = server.local_addr().unwrap();
        let mut peer = connect_peer(address);
        let expected_peer = peer.local_addr().unwrap();
        assert!(matches!(
            poll_until_non_idle(&mut server).connection,
            ConnectionEvent::Accepted(_)
        ));
        start_live_handle(&mut server, &mut peer);

        assert_shutdown_pending(server.shutdown().unwrap_err(), expected_peer);
        assert_eq!(close_attempts.get(), 1);
        assert_shutdown_pending(server.poll().unwrap_err(), expected_peer);
        assert_shutdown_pending(server.shutdown().unwrap_err(), expected_peer);
        assert_eq!(close_attempts.get(), 1);

        assert_shutdown_pending(server.retry_cleanup().unwrap_err(), expected_peer);
        assert_eq!(close_attempts.get(), 2);
        assert!(server.retry_cleanup().is_ok());
        assert_eq!(close_attempts.get(), 3);
        assert!(matches!(
            server.poll(),
            Err(TcpServerError::Listener(std::io::ErrorKind::NotConnected))
        ));
        drop(peer);
        drop(server);
        assert_eq!(close_attempts.get(), 3);
        assert_eq!(
            records.borrow().as_slice(),
            &[
                HalRecord::Open { pin: 13, token: 1 },
                HalRecord::Write { token: 1 },
                HalRecord::Close { token: 1 },
                HalRecord::Close { token: 1 },
                HalRecord::Close { token: 1 },
            ]
        );
    }

    #[test]
    fn active_drop_attempts_at_most_one_reset() {
        for failures in [0usize, 1usize] {
            let close_attempts = Rc::new(Cell::new(0));
            let records = Rc::new(RefCell::new(Vec::new()));
            let cf = Rc::new(Cell::new(failures));
            let ca = close_attempts.clone();
            let rec = records.clone();
            let mut server =
                OwnedBoardVmTcpServer::<'static, ScriptedHal, _, 1024, 512, 256>::bind_owned(
                    loopback(),
                    TcpServerConfig::default().with_background_instruction_budget(3),
                    descriptor(),
                    move || {
                        ScriptedHal::new(cf.clone(), Rc::new(Cell::new(0)), ca.clone(), rec.clone())
                    },
                )
                .unwrap();
            let address = server.local_addr().unwrap();
            let mut peer = connect_peer(address);
            assert!(matches!(
                poll_until_non_idle(&mut server).connection,
                ConnectionEvent::Accepted(_)
            ));
            start_live_handle(&mut server, &mut peer);
            drop(peer);
            drop(server);
            assert_eq!(close_attempts.get(), 1);
            assert_eq!(
                records.borrow().as_slice(),
                &[
                    HalRecord::Open { pin: 13, token: 1 },
                    HalRecord::Write { token: 1 },
                    HalRecord::Close { token: 1 },
                ]
            );
        }
    }

    #[test]
    fn admission_boundaries_have_literal_refusal_and_error_oracles() {
        let mut ping_256_raw = [0u8; 265];
        ping_256_raw[..7].copy_from_slice(&[0x01, 0x00, 0x14, 0x01, 0x22, 0x80, 0x02]);
        ping_256_raw[263..].copy_from_slice(&[0x02, 0x86]);
        let mut ping_257_raw = [0u8; 266];
        ping_257_raw[..7].copy_from_slice(&[0x01, 0x00, 0x14, 0x01, 0x22, 0x81, 0x02]);
        ping_257_raw[264..].copy_from_slice(&[0x4B, 0x0B]);
        let mut server = OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
            loopback(),
            TcpServerConfig::default(),
            descriptor(),
            FakeHal::new,
        )
        .unwrap();
        let address = server.local_addr().unwrap();
        let mut refused = connect_peer(address);
        let refused_peer = refused.local_addr().unwrap();
        assert!(matches!(
            poll_until_non_idle(&mut server).connection,
            ConnectionEvent::Accepted(_)
        ));
        let refusal = send_raw(&mut server, &mut refused, &ping_257_raw);
        assert!(matches!(
            refusal.connection,
            ConnectionEvent::AdmissionRefused {
                peer,
                refusal: board_vm_tcp_server::AdmissionRefusal::PayloadTooLarge {
                    actual: 257,
                    maximum: 256
                }
            } if peer == refused_peer
        ));
        let mut byte = [0u8; 1];
        assert_eq!(refused.read(&mut byte).unwrap(), 0);

        let mut control = connect_peer(address);
        assert!(matches!(
            poll_until_non_idle(&mut server).connection,
            ConnectionEvent::Accepted(_)
        ));
        let served = send_raw(&mut server, &mut control, &ping_256_raw);
        assert!(matches!(
            served.connection,
            ConnectionEvent::Served {
                response_wire_bytes: 34
            }
        ));
        // The 256-byte PING is an invalid frame, and a PING error carries
        // NO_PROGRAM_ID (0xFFFF) rather than the loaded program's id, per
        // the dual-profile PING endpoint work in board-vm-device.
        assert_exact_wire(
            &mut control,
            &[
                0x08, 0x01, 0x06, 0x13, 0x01, 0x22, 0x18, 0x01, 0x19, 0x01, 0x22, 0xFF, 0xFF, 0xFF,
                0xFF, 0xFF, 0xFF, 0x0D, 0x69, 0x6E, 0x76, 0x61, 0x6C, 0x69, 0x64, 0x20, 0x66, 0x72,
                0x61, 0x6D, 0x65, 0x07, 0x44, 0x00,
            ],
        );
        drop(refused);
        drop(control);
        server.shutdown().unwrap();
    }

    #[test]
    fn foreground_and_background_budget_admission_edges_are_typed() {
        const RUN_100_000: [u8; 19] = [
            0x01, 0x00, 0x08, 0x01, 0x22, 0x0B, 0x01, 0x00, 0x00, 0xA0, 0x86, 0x01, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x6F, 0x23,
        ];
        const RUN_100_001: [u8; 19] = [
            0x01, 0x00, 0x08, 0x01, 0x22, 0x0B, 0x01, 0x00, 0x00, 0xA1, 0x86, 0x01, 0x00, 0x00,
            0x00, 0x00, 0x00, 0xBC, 0x64,
        ];
        const BG_100_001: [u8; 19] = [
            0x01, 0x00, 0x08, 0x01, 0x22, 0x0B, 0x01, 0x00, 0x04, 0xA1, 0x86, 0x01, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x53, 0xF8,
        ];
        let mut server = OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
            loopback(),
            TcpServerConfig::default(),
            descriptor(),
            FakeHal::new,
        )
        .unwrap();
        let address = server.local_addr().unwrap();
        let mut refused = connect_peer(address);
        let refused_peer = refused.local_addr().unwrap();
        assert!(matches!(
            poll_until_non_idle(&mut server).connection,
            ConnectionEvent::Accepted(_)
        ));
        let result = send_raw(&mut server, &mut refused, &RUN_100_001);
        assert!(matches!(
            result.connection,
            ConnectionEvent::AdmissionRefused {
                peer,
                refusal: board_vm_tcp_server::AdmissionRefusal::ForegroundRunBudgetTooLarge {
                    actual: 100_001,
                    maximum: 100_000
                }
            } if peer == refused_peer
        ));
        let mut byte = [0u8; 1];
        assert_eq!(refused.read(&mut byte).unwrap(), 0);

        let mut admitted = connect_peer(address);
        assert!(matches!(
            poll_until_non_idle(&mut server).connection,
            ConnectionEvent::Accepted(_)
        ));
        let served = send_raw(&mut server, &mut admitted, &RUN_100_000);
        assert!(matches!(
            served.connection,
            ConnectionEvent::Served {
                response_wire_bytes: 36
            }
        ));
        assert_exact_wire(
            &mut admitted,
            &[
                0x07, 0x01, 0x06, 0x13, 0x01, 0x22, 0x1A, 0x04, 0x02, 0x01, 0x22, 0x01, 0x17, 0xFF,
                0xFF, 0xFF, 0xFF, 0x0F, 0x69, 0x6E, 0x76, 0x61, 0x6C, 0x69, 0x64, 0x20, 0x70, 0x72,
                0x6F, 0x67, 0x72, 0x61, 0x6D, 0x49, 0x11, 0x00,
            ],
        );

        let served = send_raw(&mut server, &mut admitted, &BG_100_001);
        assert!(matches!(
            served.connection,
            ConnectionEvent::Served {
                response_wire_bytes: 36
            }
        ));
        assert_exact_wire(
            &mut admitted,
            &[
                0x07, 0x01, 0x06, 0x13, 0x01, 0x22, 0x1A, 0x04, 0x02, 0x01, 0x22, 0x01, 0x17, 0xFF,
                0xFF, 0xFF, 0xFF, 0x0F, 0x69, 0x6E, 0x76, 0x61, 0x6C, 0x69, 0x64, 0x20, 0x70, 0x72,
                0x6F, 0x67, 0x72, 0x61, 0x6D, 0x49, 0x11, 0x00,
            ],
        );
        drop(refused);
        drop(admitted);
        server.shutdown().unwrap();
    }
}
// Source-first follow-up cases 3–4. Append as a child module to the accepted
// lifecycle integration test; no production hooks are required.

mod p1_24_cases_3_4 {
    use super::*;
    use std::io::Read;

    fn send_wire<H, F, const W: usize, const R: usize, const P: usize>(
        server: &mut OwnedBoardVmTcpServer<'static, H, F, W, R, P>,
        peer: &mut TcpStream,
        wire: &[u8],
    ) -> TcpServerPoll
    where
        H: BoardHal,
        F: FnMut() -> H,
    {
        peer.write_all(wire).unwrap();
        poll_until_non_idle(server)
    }

    fn start_live_handle<F>(
        server: &mut OwnedBoardVmTcpServer<'static, ScriptedHal, F, 1024, 512, 256>,
        peer: &mut TcpStream,
    ) where
        F: FnMut() -> ScriptedHal,
    {
        upload_blink(server, peer);
        let mut session = HostSession::new();
        let mut payload = [0u8; 256];
        let mut raw = [0u8; 320];
        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 3, &mut payload, &mut raw)
            .unwrap();
        let poll = send_raw(server, peer, &raw[..run.len]);
        assert!(matches!(
            poll.connection,
            ConnectionEvent::Served {
                response_wire_bytes: 24
            }
        ));
        assert_eq!(poll.background.map(|report| report.open_handles), Some(1));
        drain_responses(peer, 4);
    }

    fn assert_eof(peer: &mut TcpStream) {
        let mut byte = [0u8; 1];
        assert_eq!(peer.read(&mut byte).unwrap(), 0);
    }

    #[test]
    fn framing_envelope_and_capacity_rows_keep_exact_causes() {
        let rows: &[(&[u8], PeerCloseReason)] = &[
            (&[0x02, 0x00], PeerCloseReason::MalformedFrame),
            (
                &[0x06, 0x01, 0x02, 0x15, 0x01, 0x22, 0x03, 0x65, 0xFF, 0x00],
                PeerCloseReason::InvalidEnvelope,
            ),
            (
                &[0x02, 0x01, 0x02, 0x14, 0x01, 0x01, 0x03, 0xE6, 0x9A, 0x00],
                PeerCloseReason::InvalidEnvelope,
            ),
        ];
        for (wire, expected_reason) in rows {
            let mut server =
                OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
                    loopback(),
                    TcpServerConfig::default(),
                    descriptor(),
                    FakeHal::new,
                )
                .unwrap();
            let peer_addr = server.local_addr().unwrap();
            let mut peer = connect_peer(peer_addr);
            let actual_peer = peer.local_addr().unwrap();
            assert!(matches!(
                poll_until_non_idle(&mut server).connection,
                ConnectionEvent::Accepted(_)
            ));
            let poll = send_wire(&mut server, &mut peer, wire);
            assert!(
                matches!(poll.connection, ConnectionEvent::Closed { peer, reason } if peer == actual_peer && reason == *expected_reason)
            );
            assert_eq!(poll.background, None);
            assert_eof(&mut peer);
            server.shutdown().unwrap();
        }
    }

    #[test]
    fn valid_constrained_pong_and_bad_crc_have_literal_responses() {
        let mut server = OwnedBoardVmTcpServer::<'static, FakeHal, _, 10, 8, 256>::bind_owned(
            loopback(),
            TcpServerConfig::default(),
            descriptor(),
            FakeHal::new,
        )
        .unwrap();
        let address = server.local_addr().unwrap();
        let mut peer = connect_peer(address);
        assert!(matches!(
            poll_until_non_idle(&mut server).connection,
            ConnectionEvent::Accepted(_)
        ));
        let pong = send_wire(
            &mut server,
            &mut peer,
            &[0x02, 0x01, 0x04, 0x14, 0x01, 0x22, 0x03, 0x52, 0xCD, 0x00],
        );
        assert!(matches!(
            pong.connection,
            ConnectionEvent::Served {
                response_wire_bytes: 10
            }
        ));
        let mut response = [0u8; 10];
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        peer.read_exact(&mut response).unwrap();
        assert_eq!(
            response,
            [0x06, 0x01, 0x02, 0x15, 0x01, 0x22, 0x03, 0x65, 0xFF, 0x00]
        );
        peer.shutdown(Shutdown::Write).unwrap();
        let closed = poll_until_non_idle(&mut server);
        assert!(matches!(
            closed.connection,
            ConnectionEvent::Closed { peer: closed_peer, reason: PeerCloseReason::CleanEof }
                if closed_peer == peer.local_addr().unwrap()
        ));
        assert_eq!(closed.background, None);
        assert_eof(&mut peer);

        let mut crc_server =
            OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
                loopback(),
                TcpServerConfig::default(),
                descriptor(),
                FakeHal::new,
            )
            .unwrap();
        let crc_addr = crc_server.local_addr().unwrap();
        let mut crc_peer = connect_peer(crc_addr);
        assert!(matches!(
            poll_until_non_idle(&mut crc_server).connection,
            ConnectionEvent::Accepted(_)
        ));
        let poll = send_wire(
            &mut crc_server,
            &mut crc_peer,
            &[0x02, 0x01, 0x04, 0x14, 0x01, 0x22, 0x03, 0x52, 0xCC, 0x00],
        );
        let response_wire_bytes = match poll.connection {
            ConnectionEvent::Served {
                response_wire_bytes,
            } => response_wire_bytes,
            other => panic!("unexpected CRC result: {other:?}"),
        };
        assert_eq!(poll.background, None);
        assert_eq!(response_wire_bytes, 34);
        crc_peer
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut crc_response = [0u8; 34];
        crc_peer.read_exact(&mut crc_response).unwrap();
        assert_eq!(
            crc_response,
            [
                0x04, 0x01, 0x06, 0x13, 0x01, 0x03, 0x18, 0x05, 0x01, 0x01, 0x17, 0xFF, 0xFF, 0xFF,
                0xFF, 0xFF, 0xFF, 0x0D, 0x69, 0x6E, 0x76, 0x61, 0x6C, 0x69, 0x64, 0x20, 0x66, 0x72,
                0x61, 0x6D, 0x65, 0x94, 0xD0, 0x00,
            ]
        );
        crc_server.shutdown().unwrap();
        server.shutdown().unwrap();
    }

    #[test]
    fn constrained_capacity_rows_report_exact_causes() {
        macro_rules! row {
            ($wire:literal, $raw:literal, $payload:literal, $input:expr, $reason:expr) => {{
                let mut server = OwnedBoardVmTcpServer::<'static, FakeHal, _, $wire, $raw, $payload>::bind_owned(
                    loopback(), TcpServerConfig::default(), descriptor(), FakeHal::new,
                ).unwrap();
                let address = server.local_addr().unwrap();
                let mut peer = connect_peer(address);
                let actual_peer = peer.local_addr().unwrap();
                assert!(matches!(poll_until_non_idle(&mut server).connection, ConnectionEvent::Accepted(peer) if peer == actual_peer));
                let poll = send_wire(&mut server, &mut peer, $input);
                assert!(matches!(poll.connection, ConnectionEvent::Closed { peer, reason } if peer == actual_peer && reason == $reason));
                assert_eq!(poll.background, None);
                assert_eof(&mut peer);
                server.shutdown().unwrap();
            }};
        }
        row!(
            9,
            512,
            256,
            &[0x02, 0x01, 0x04, 0x14, 0x01, 0x22, 0x03, 0x52, 0xCD, 0x00],
            PeerCloseReason::OversizedFrame
        );
        row!(
            1024,
            7,
            256,
            &[0x02, 0x01, 0x04, 0x14, 0x01, 0x22, 0x03, 0x52, 0xCD, 0x00],
            PeerCloseReason::RawCapacityFailure
        );
        row!(
            10,
            512,
            256,
            &[0x02, 0x01, 0x04, 0x08, 0x01, 0x22, 0x03, 0xC7, 0x99, 0x00],
            PeerCloseReason::OversizedResponse
        );
    }

    #[test]
    fn zero_and_max_plus_one_capacities_fail_before_factory() {
        let calls = Rc::new(Cell::new(0));
        macro_rules! invalid {
            ($wire:literal, $raw:literal, $payload:literal) => {{
                let seen = calls.clone();
                let result =
                    OwnedBoardVmTcpServer::<'static, FakeHal, _, $wire, $raw, $payload>::bind_owned(
                        loopback(),
                        TcpServerConfig::default(),
                        descriptor(),
                        move || {
                            seen.set(seen.get() + 1);
                            FakeHal::new()
                        },
                    );
                assert!(matches!(result, Err(TcpServerError::InvalidBufferCapacity)));
            }};
        }
        invalid!(0, 512, 256);
        invalid!(1025, 512, 256);
        invalid!(1024, 0, 256);
        invalid!(1024, 513, 256);
        invalid!(1024, 512, 0);
        invalid!(1024, 512, 257);
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn bounded_idle_and_frame_deadlines_close_exact_peer() {
        let config = TcpServerConfig::default().with_timeouts(
            Duration::from_millis(200),
            Duration::from_millis(20),
            Duration::from_secs(1),
        );
        let mut server = OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
            loopback(),
            config,
            descriptor(),
            FakeHal::new,
        )
        .unwrap();
        assert_eq!(server.poll().unwrap().connection, ConnectionEvent::Idle);
        let address = server.local_addr().unwrap();
        let mut peer = connect_peer(address);
        let actual_peer = peer.local_addr().unwrap();
        let earliest_idle_close = Instant::now() + Duration::from_millis(20);
        assert!(matches!(
            poll_until_non_idle(&mut server).connection,
            ConnectionEvent::Accepted(_)
        ));
        let deadline = Instant::now() + Duration::from_secs(1);
        let idle = loop {
            let poll = server.poll().unwrap();
            if poll.connection != ConnectionEvent::Idle {
                break poll;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        };
        assert!(
            matches!(idle.connection, ConnectionEvent::Closed { peer, reason: PeerCloseReason::IdleDeadline } if peer == actual_peer)
        );
        assert!(Instant::now() >= earliest_idle_close);
        assert_eq!(idle.background, None);
        assert_eof(&mut peer);
        server.shutdown().unwrap();

        let config = TcpServerConfig::default().with_timeouts(
            Duration::from_millis(20),
            Duration::from_secs(1),
            Duration::from_secs(1),
        );
        let mut framed = OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
            loopback(),
            config,
            descriptor(),
            FakeHal::new,
        )
        .unwrap();
        let address = framed.local_addr().unwrap();
        let mut partial = connect_peer(address);
        let actual_peer = partial.local_addr().unwrap();
        let earliest_frame_close = Instant::now() + Duration::from_millis(20);
        assert!(matches!(
            poll_until_non_idle(&mut framed).connection,
            ConnectionEvent::Accepted(_)
        ));
        partial.write_all(&[0x01]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        let frame = loop {
            let poll = framed.poll().unwrap();
            if poll.connection != ConnectionEvent::Idle {
                break poll;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        };
        assert!(
            matches!(frame.connection, ConnectionEvent::Closed { peer, reason: PeerCloseReason::FrameDeadline } if peer == actual_peer)
        );
        assert!(Instant::now() >= earliest_frame_close);
        assert_eq!(frame.background, None);
        assert_eof(&mut partial);
        framed.shutdown().unwrap();
    }

    #[test]
    fn truncated_live_handle_quarantines_then_retries_for_queued_peer() {
        let close_failures = Rc::new(Cell::new(1));
        let close_attempts = Rc::new(Cell::new(0));
        let records = Rc::new(RefCell::new(Vec::new()));
        let cf = close_failures.clone();
        let ca = close_attempts.clone();
        let rec = records.clone();
        let mut server =
            OwnedBoardVmTcpServer::<'static, ScriptedHal, _, 1024, 512, 256>::bind_owned(
                loopback(),
                TcpServerConfig::default().with_background_instruction_budget(3),
                descriptor(),
                move || {
                    ScriptedHal::new(cf.clone(), Rc::new(Cell::new(0)), ca.clone(), rec.clone())
                },
            )
            .unwrap();
        let address = server.local_addr().unwrap();
        let mut peer = connect_peer(address);
        let expected_peer = peer.local_addr().unwrap();
        assert!(matches!(
            poll_until_non_idle(&mut server).connection,
            ConnectionEvent::Accepted(_)
        ));
        start_live_handle(&mut server, &mut peer);
        peer.write_all(&[0x01]).unwrap();
        peer.shutdown(Shutdown::Write).unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        let error = loop {
            match server.poll() {
                Err(error) => break error,
                Ok(poll) => {
                    assert!(matches!(poll.connection, ConnectionEvent::Idle));
                    assert!(Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(1));
                }
            }
        };
        assert!(
            matches!(error, TcpServerError::CleanupPending { peer: Some(actual_peer), reason: PeerCloseReason::TruncatedFrame, error: Some(board_vm_runtime::RuntimeError { ip: 0, kind: RuntimeErrorKind::BoardFault }) } if actual_peer == expected_peer)
        );
        assert_eq!(close_attempts.get(), 1);
        assert_eof(&mut peer);
        assert!(matches!(
            server.poll(),
            Err(TcpServerError::CleanupPending {
                peer: Some(actual_peer),
                reason: PeerCloseReason::TruncatedFrame,
                error: Some(board_vm_runtime::RuntimeError { ip: 0, kind: RuntimeErrorKind::BoardFault }),
            }) if actual_peer == expected_peer
        ));
        let quarantined = records.borrow().clone();
        assert!(matches!(
            quarantined.first(),
            Some(HalRecord::Open { pin: 13, token: 1 })
        ));
        assert!(matches!(
            quarantined.last(),
            Some(HalRecord::Close { token: 1 })
        ));
        assert!(quarantined.len() >= 3);
        assert!(quarantined[1..quarantined.len() - 1]
            .iter()
            .all(|record| matches!(record, HalRecord::Write { token: 1 })));
        let queued = connect_peer(address);
        assert!(matches!(
            server.poll(),
            Err(TcpServerError::CleanupPending {
                peer: Some(actual_peer),
                reason: PeerCloseReason::TruncatedFrame,
                error: Some(board_vm_runtime::RuntimeError { ip: 0, kind: RuntimeErrorKind::BoardFault }),
            }) if actual_peer == expected_peer
        ));
        assert_eq!(close_attempts.get(), 1);
        assert_eq!(*records.borrow(), quarantined);
        assert!(server.retry_cleanup().is_ok());
        assert_eq!(close_attempts.get(), 2);
        assert_eq!(
            *records.borrow(),
            [quarantined.clone(), vec![HalRecord::Close { token: 1 }]].concat()
        );
        assert!(
            matches!(poll_until_non_idle(&mut server).connection, ConnectionEvent::Accepted(peer) if peer == queued.local_addr().unwrap())
        );
        drop(peer);
        drop(queued);
        server.shutdown().unwrap();
    }
}

// Source-first P1-26 budget fragment. Append as a child module to the
// immutable owned lifecycle integration source; do not add production hooks.

mod p1_26_instruction_budget {
    use super::*;
    use board_vm_device::BoardVmDevice;
    use board_vm_loopback::FakeEvent;
    use board_vm_protocol::{decode_frame, decode_run_report_header, RunReportHeader, RunStatus};

    const FINITE_MODULE: [u8; 36] = [
        0x42, 0x56, 0x4D, 0x31, 0x01, 0x01, 0x04, 0x00, 0x1A, 0x12, 0x0D, 0x12, 0x01, 0x40, 0x01,
        0x20, 0x11, 0x40, 0x02, 0x13, 0xFA, 0x00, 0x40, 0x10, 0x20, 0x10, 0x40, 0x02, 0x13, 0xFA,
        0x00, 0x40, 0x10, 0x01, 0x00, 0x00,
    ];
    const FINITE_CRC32: u32 = 0x6DB4_A7D9;

    fn direct_device() -> BoardVmDevice<'static, FakeHal, 4096, 8, 8> {
        BoardVmDevice::new(
            DeviceDescriptor::blink_mvp("p1-26", 0x1234_5678),
            FakeHal::new(),
        )
    }

    fn handle(
        device: &mut BoardVmDevice<'static, FakeHal, 4096, 8, 8>,
        raw: &[u8],
        payload: &mut [u8; 256],
        response: &mut [u8; 512],
    ) -> RunReportHeader {
        let response_len = device.handle_raw_frame(raw, payload, response).unwrap();
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(
            frame.message_type,
            board_vm_protocol::MessageType::RUN_REPORT
        );
        assert_eq!(frame.flags, 0x02);
        assert_eq!(frame.request_id, 4);
        let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
        decoder.finish().unwrap();
        assert_eq!(report.program_id, DEFAULT_PROGRAM_ID);
        report
    }

    fn upload_and_run(
        module: &[u8],
        requested: u32,
    ) -> (BoardVmDevice<'static, FakeHal, 4096, 8, 8>, RunReportHeader) {
        let mut device = direct_device();
        let mut session = HostSession::new();
        let mut payload = [0u8; 256];
        let mut raw = [0u8; 512];
        let mut response = [0u8; 512];
        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, module, &mut payload, &mut raw)
            .unwrap();
        let _ = device
            .handle_raw_frame(&raw[..begin.len], &mut payload, &mut response)
            .unwrap();
        let chunk = session
            .program_chunk_frame(DEFAULT_PROGRAM_ID, 0, module, &mut payload, &mut raw)
            .unwrap();
        let _ = device
            .handle_raw_frame(&raw[..chunk.len], &mut payload, &mut response)
            .unwrap();
        let end = session
            .program_end_frame(DEFAULT_PROGRAM_ID, &mut payload, &mut raw)
            .unwrap();
        let _ = device
            .handle_raw_frame(&raw[..end.len], &mut payload, &mut response)
            .unwrap();
        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, requested, &mut payload, &mut raw)
            .unwrap();
        let report = handle(&mut device, &raw[..run.len], &mut payload, &mut response);
        (device, report)
    }

    #[test]
    fn direct_slice_clamp_rows_are_finite_and_hal_observable() {
        for (requested, expected, expected_events) in [
            (0, 1, &[][..]),
            (1, 1, &[][..]),
            (
                12,
                12,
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
                    FakeEvent::SleepMs(250),
                    FakeEvent::GpioWrite {
                        token: 1,
                        level: Level::Low,
                    },
                ][..],
            ),
            (
                13,
                13,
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
                    FakeEvent::SleepMs(250),
                    FakeEvent::GpioWrite {
                        token: 1,
                        level: Level::Low,
                    },
                    FakeEvent::SleepMs(250),
                ][..],
            ),
            (
                14,
                13,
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
                    FakeEvent::SleepMs(250),
                    FakeEvent::GpioWrite {
                        token: 1,
                        level: Level::Low,
                    },
                    FakeEvent::SleepMs(250),
                ][..],
            ),
        ] {
            let (mut device, report) = upload_and_run(&BLINK_MODULE, requested);
            assert_eq!(report.instructions_executed, expected);
            assert_eq!(report.status, RunStatus::Running);
            assert_eq!(report.open_handles, u8::from(expected >= 3));
            assert_eq!(device.hal().events(), expected_events);
            if expected == 12 {
                assert_eq!(report.stack_depth, 2);
                assert_eq!(report.elapsed_ms, 250);
            }
            if expected == 13 {
                assert_eq!(report.stack_depth, 1);
                assert_eq!(report.elapsed_ms, 500);
            }
            if expected <= 1 {
                assert_eq!(report.stack_depth, 1);
                assert_eq!(report.elapsed_ms, 0);
            }
            assert_eq!(report.return_count, 0);
            device.stop_and_reset().unwrap();
            let mut expected_after = expected_events.to_vec();
            if expected >= 3 {
                expected_after.push(FakeEvent::GpioClose { token: 1 });
            }
            assert_eq!(device.hal().events(), expected_after.as_slice());
        }
    }

    #[test]
    fn max_budget_uses_independent_finite_fixture() {
        assert_eq!(&FINITE_MODULE[33..], &[0x01, 0x00, 0x00]);
        let (mut device, report) = upload_and_run(&FINITE_MODULE, u32::MAX);
        assert_eq!(report.status, RunStatus::Running);
        assert_eq!(report.instructions_executed, 13);
        assert_eq!(report.stack_depth, 1);
        assert_eq!(report.open_handles, 1);
        assert_eq!(report.elapsed_ms, 500);
        let halted = device.poll_background(13).unwrap().unwrap();
        assert_eq!(halted.program_id, DEFAULT_PROGRAM_ID);
        assert_eq!(halted.status, RunStatus::Halted);
        assert_eq!(halted.instructions_executed, 15);
        assert_eq!(halted.stack_depth, 1);
        assert_eq!(halted.open_handles, 1);
        assert_eq!(halted.return_value, board_vm_runtime::Value::Unit);
        device.stop_and_reset().unwrap();
        assert!(!device.is_background_running());
        assert_eq!(
            device.hal().events(),
            [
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
                FakeEvent::GpioClose { token: 1 },
            ]
            .as_slice()
        );
        assert_eq!(board_vm_host::crc32_ieee(&FINITE_MODULE), FINITE_CRC32);
    }

    #[test]
    fn server_scheduled_slice_is_one_bounded_step_per_poll() {
        for (
            configured,
            expected_delta,
            first_total,
            first_stack,
            first_elapsed,
            next_total,
            next_stack,
            next_elapsed,
        ) in [
            (1, 1, 14, 1, 500, 15, 2, 500),
            (13, 13, 26, 2, 1000, 39, 1, 1500),
            (14, 13, 26, 2, 1000, 39, 1, 1500),
            (100_000, 13, 26, 2, 1000, 39, 1, 1500),
        ] {
            let mut server =
                OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
                    loopback(),
                    TcpServerConfig::default().with_background_instruction_budget(configured),
                    descriptor(),
                    FakeHal::new,
                )
                .unwrap();
            let mut peer = connect_peer(server.local_addr().unwrap());
            let accepted = poll_until_non_idle(&mut server);
            assert!(matches!(accepted.connection, ConnectionEvent::Accepted(_)));
            assert_eq!(accepted.background, None);
            upload_blink(&mut server, &mut peer);
            drain_responses(&mut peer, 3);
            let mut session = HostSession::new();
            let mut payload = [0u8; 256];
            let mut raw = [0u8; 320];
            let run = session
                .run_background_frame(DEFAULT_PROGRAM_ID, 13, &mut payload, &mut raw)
                .unwrap();
            let poll = send_raw(&mut server, &mut peer, &raw[..run.len]);
            assert_eq!(
                poll.connection,
                ConnectionEvent::Served {
                    response_wire_bytes: 24
                }
            );
            peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
            let mut immediate = [0u8; 24];
            peer.read_exact(&mut immediate).unwrap();
            assert_eq!(
                immediate,
                [
                    0x05, 0x01, 0x02, 0x09, 0x01, 0x03, 0x0E, 0x01, 0x03, 0x01, 0x0D, 0x01, 0x01,
                    0x03, 0xF4, 0x01, 0x01, 0x03, 0x01, 0x01, 0x03, 0xED, 0x73, 0x00,
                ]
            );
            let report = poll.background.expect("one scheduled background slice");
            assert_eq!(report.program_id, DEFAULT_PROGRAM_ID);
            assert_eq!(report.status, RunStatus::Running);
            assert_eq!(report.open_handles, 1);
            assert_eq!(report.instructions_executed, first_total);
            assert_eq!(report.stack_depth, first_stack);
            assert_eq!(report.elapsed_ms, first_elapsed);
            assert_eq!(report.return_value, board_vm_runtime::Value::Unit);
            assert!(report.instructions_executed <= 26);
            let next = server.poll().unwrap();
            assert_eq!(next.connection, ConnectionEvent::Idle);
            let next_report = next.background.expect("one scheduled slice on Idle");
            assert_eq!(next_report.program_id, DEFAULT_PROGRAM_ID);
            assert_eq!(next_report.status, RunStatus::Running);
            assert_eq!(next_report.open_handles, 1);
            assert_eq!(next_report.instructions_executed, next_total);
            assert_eq!(next_report.stack_depth, next_stack);
            assert_eq!(next_report.elapsed_ms, next_elapsed);
            assert_eq!(next_report.return_value, board_vm_runtime::Value::Unit);
            assert_eq!(
                next_report.instructions_executed - report.instructions_executed,
                expected_delta
            );
            let expected_peer = peer.local_addr().unwrap();
            peer.shutdown(Shutdown::Write).unwrap();
            let closed = poll_until_non_idle(&mut server);
            assert!(matches!(
                closed.connection,
                ConnectionEvent::Closed {
                    peer,
                    reason: PeerCloseReason::CleanEof
                } if peer == expected_peer
            ));
            assert_eq!(closed.background, None);
            let mut eof = [0u8; 1];
            assert_eq!(peer.read(&mut eof).unwrap(), 0);

            let mut refused = connect_peer(server.local_addr().unwrap());
            let refused_peer = refused.local_addr().unwrap();
            let accepted = poll_until_non_idle(&mut server);
            assert!(matches!(
                accepted.connection,
                ConnectionEvent::Accepted(peer) if peer == refused_peer
            ));
            assert_eq!(accepted.background, None);
            let mut refusal_session = HostSession::new();
            let mut refusal_payload = [0u8; 256];
            let mut refusal_raw = [0u8; 320];
            let refusal = refusal_session
                .run_frame(
                    DEFAULT_PROGRAM_ID,
                    0,
                    100_001,
                    0,
                    &mut refusal_payload,
                    &mut refusal_raw,
                )
                .unwrap();
            let refused_poll = send_raw(&mut server, &mut refused, &refusal_raw[..refusal.len]);
            assert!(matches!(
                refused_poll.connection,
                ConnectionEvent::AdmissionRefused {
                    peer,
                    refusal: board_vm_tcp_server::AdmissionRefusal::ForegroundRunBudgetTooLarge {
                        actual: 100_001,
                        maximum: 100_000
                    }
                } if peer == refused_peer
            ));
            assert_eq!(refused_poll.background, None);
            assert_eq!(refused.read(&mut eof).unwrap(), 0);
            server.shutdown().unwrap();
        }
    }
}

// Source-first public lifecycle regression. Append as a child module to the
// immutable owned lifecycle integration source.

mod p1_idle_background_failure {
    use super::*;

    #[test]
    fn idle_background_failure_retains_exact_custody_without_extra_traffic() {
        let close_failures = Rc::new(Cell::new(1));
        let write_failures = Rc::new(Cell::new(0));
        let close_attempts = Rc::new(Cell::new(0));
        let records = Rc::new(RefCell::new(Vec::new()));
        let factory_close_failures = close_failures.clone();
        let factory_write_failures = write_failures.clone();
        let factory_close_attempts = close_attempts.clone();
        let factory_records = records.clone();
        let mut server =
            OwnedBoardVmTcpServer::<'static, ScriptedHal, _, 1024, 512, 256>::bind_owned(
                loopback(),
                TcpServerConfig::default().with_background_instruction_budget(4),
                descriptor(),
                move || {
                    ScriptedHal::new(
                        factory_close_failures.clone(),
                        factory_write_failures.clone(),
                        factory_close_attempts.clone(),
                        factory_records.clone(),
                    )
                },
            )
            .unwrap();
        let address = server.local_addr().unwrap();
        let mut peer = connect_peer(address);
        let expected_peer = peer.local_addr().unwrap();
        let accepted = poll_until_non_idle(&mut server);
        assert!(
            matches!(accepted.connection, ConnectionEvent::Accepted(peer) if peer == expected_peer)
        );
        assert_eq!(accepted.background, None);

        upload_blink(&mut server, &mut peer);
        drain_responses(&mut peer, 3);
        let mut session = HostSession::new();
        let mut payload = [0u8; 256];
        let mut raw = [0u8; 320];
        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 3, &mut payload, &mut raw)
            .unwrap();
        let served = send_raw(&mut server, &mut peer, &raw[..run.len]);
        assert!(matches!(
            served.connection,
            ConnectionEvent::Served {
                response_wire_bytes: 24
            }
        ));
        let first_background = served.background.expect("first scheduled Idle predecessor");
        assert_eq!(first_background.instructions_executed, 7);
        assert_eq!(first_background.stack_depth, 2);
        assert_eq!(first_background.open_handles, 1);
        assert_eq!(first_background.elapsed_ms, 0);
        drain_responses(&mut peer, 1);

        // No bytes are written after the Served poll. The next poll is Idle,
        // but its scheduled slice reaches the deliberately failing write.
        write_failures.set(1);
        let pending = server.poll().unwrap_err();
        assert!(matches!(
            pending,
            TcpServerError::CleanupPending {
                peer: Some(peer),
                reason: PeerCloseReason::Background {
                    preceding: board_vm_tcp_server::BackgroundPreceding::Idle,
                    error: board_vm_device::BackgroundRunError::Runtime(
                        board_vm_runtime::RuntimeError {
                            ip: 17,
                            kind: RuntimeErrorKind::BoardFault
                        }
                    )
                },
                error: Some(board_vm_runtime::RuntimeError {
                    ip: 0,
                    kind: RuntimeErrorKind::BoardFault
                })
            } if peer == expected_peer
        ));
        assert_eq!(close_attempts.get(), 1);
        let quarantined = records.borrow().clone();
        assert_eq!(
            quarantined,
            vec![
                HalRecord::Open { pin: 13, token: 1 },
                HalRecord::Write { token: 1 },
                HalRecord::Write { token: 1 },
                HalRecord::Close { token: 1 },
            ]
        );

        let repeated = server.poll().unwrap_err();
        assert!(matches!(
            repeated,
            TcpServerError::CleanupPending {
                peer: Some(peer), ..
            } if peer == expected_peer
        ));
        assert_eq!(*records.borrow(), quarantined);
        assert!(server.retry_cleanup().is_ok());
        assert_eq!(close_attempts.get(), 2);
        assert_eq!(
            *records.borrow(),
            [quarantined, vec![HalRecord::Close { token: 1 }]].concat()
        );
        drop(peer);
        server.shutdown().unwrap();
    }
}

// Source-first public diagnostics/state tests for the v27 owned server.
// Append as a child module to the immutable owned lifecycle integration test.

mod p1_public_diagnostics_state {
    use super::*;

    #[test]
    fn tcp_server_error_display_has_literal_public_contracts() {
        let peer = "127.0.0.1:4321".parse().unwrap();
        let runtime = board_vm_runtime::RuntimeError {
            ip: 7,
            kind: RuntimeErrorKind::BoardFault,
        };
        let cases = [
            (
                TcpServerError::NonLoopbackBind,
                "TCP virtual board only binds loopback addresses",
            ),
            (
                TcpServerError::InvalidConfiguration,
                "TCP server limits are outside their finite bounds",
            ),
            (
                TcpServerError::InvalidBufferCapacity,
                "TCP server buffer capacities exceed fixed limits",
            ),
            (
                TcpServerError::Listener(std::io::ErrorKind::AddrInUse),
                "TCP listener error: AddrInUse",
            ),
            (
                TcpServerError::CleanupPending {
                    peer: Some(peer),
                    reason: PeerCloseReason::Shutdown,
                    error: Some(runtime),
                },
                "cleanup pending for Some(127.0.0.1:4321) after Shutdown: Some(RuntimeError { ip: 7, kind: BoardFault })",
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(error.to_string(), expected);
        }
    }

    #[test]
    fn public_state_tracks_accept_close_pending_and_listener_retirement() {
        let mut server = OwnedBoardVmTcpServer::<'static, FakeHal, _, 1024, 512, 256>::bind_owned(
            loopback(),
            TcpServerConfig::default(),
            descriptor(),
            FakeHal::new,
        )
        .unwrap();
        assert!(!server.has_active_peer());
        let address = server.local_addr().unwrap();
        let peer = connect_peer(address);
        let expected_peer = peer.local_addr().unwrap();
        let accepted = poll_until_non_idle(&mut server);
        assert!(matches!(
            accepted.connection,
            ConnectionEvent::Accepted(peer) if peer == expected_peer
        ));
        assert!(server.has_active_peer());

        peer.shutdown(Shutdown::Write).unwrap();
        let closed = poll_until_non_idle(&mut server);
        assert!(matches!(
            closed.connection,
            ConnectionEvent::Closed {
                peer,
                reason: PeerCloseReason::CleanEof
            } if peer == expected_peer
        ));
        assert!(!server.has_active_peer());
        assert_eq!(closed.background, None);
        server.shutdown().unwrap();
        assert!(!server.has_active_peer());
        assert!(matches!(
            server.local_addr(),
            Err(TcpServerError::Listener(std::io::ErrorKind::NotConnected))
        ));

        let close_failures = Rc::new(Cell::new(1));
        let close_attempts = Rc::new(Cell::new(0));
        let records = Rc::new(RefCell::new(Vec::new()));
        let cf = close_failures.clone();
        let ca = close_attempts.clone();
        let rec = records.clone();
        let mut pending_server =
            OwnedBoardVmTcpServer::<'static, ScriptedHal, _, 1024, 512, 256>::bind_owned(
                loopback(),
                TcpServerConfig::default().with_background_instruction_budget(3),
                descriptor(),
                move || {
                    ScriptedHal::new(cf.clone(), Rc::new(Cell::new(0)), ca.clone(), rec.clone())
                },
            )
            .unwrap();
        let mut live_peer = connect_peer(pending_server.local_addr().unwrap());
        assert!(matches!(
            poll_until_non_idle(&mut pending_server).connection,
            ConnectionEvent::Accepted(_)
        ));
        upload_blink(&mut pending_server, &mut live_peer);
        drain_responses(&mut live_peer, 3);
        let mut session = HostSession::new();
        let mut payload = [0u8; 256];
        let mut raw = [0u8; 320];
        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 3, &mut payload, &mut raw)
            .unwrap();
        let served = send_raw(&mut pending_server, &mut live_peer, &raw[..run.len]);
        assert!(matches!(served.connection, ConnectionEvent::Served { .. }));
        let expected_live_peer = live_peer.local_addr().unwrap();
        let pending = pending_server.shutdown().unwrap_err();
        assert!(matches!(
            pending,
            TcpServerError::CleanupPending {
                peer: Some(peer),
                reason: PeerCloseReason::Shutdown,
                error: Some(board_vm_runtime::RuntimeError { ip: 0, kind: RuntimeErrorKind::BoardFault })
            } if peer == expected_live_peer
        ));
        assert!(!pending_server.has_active_peer());
        assert_eq!(close_attempts.get(), 1);
        assert!(matches!(
            pending_server.local_addr(),
            Err(TcpServerError::Listener(std::io::ErrorKind::NotConnected))
        ));
        assert!(pending_server.retry_cleanup().is_ok());
        assert_eq!(close_attempts.get(), 2);
        assert!(!pending_server.has_active_peer());
        drop(live_peer);
    }
}
