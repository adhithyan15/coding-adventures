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
    /// Writes that succeed before `fail_writes` starts to apply. The first
    /// slice of a run already writes; a test that wants a later slice to
    /// fail lets the earlier slices' writes pass.
    pass_writes: Rc<Cell<usize>>,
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
            pass_writes: Rc::new(Cell::new(0)),
            close_attempts,
            records,
        }
    }

    /// Let the first `writes` writes succeed whatever `fail_writes` says.
    fn passing_writes(self, writes: usize) -> Self {
        self.pass_writes.set(writes);
        self
    }
}

/// # A reference model of the fixture programs under the smallest slices
///
/// The tests below need to know what a background run has done after each
/// slice: how many instructions, which board calls, how much virtual time,
/// where a scripted write fault lands. Those numbers used to be typed in by
/// hand from an interpreter that stopped at exactly its budget. They are now
/// computed, by this model, from the fixture's bytes and from three rules
/// stated in the specs, so that no expectation in this file is a copy of
/// what the server was seen to do:
///
/// 1. **A slice ends where a loop closes** (BVM03, "Instruction Budget").
///    The budget is checked immediately after a taken jump with a negative
///    offset. A slice ends at such a jump once it has executed at least its
///    budget.
/// 2. **A slice ends when a waiting call returns** (same section). The
///    budget is also checked when a capability call that may have waited
///    returns and code remains. Of the model's three capabilities only
///    `time.sleep_ms` may wait; `gpio.open` and `gpio.write` return at once.
/// 3. **What budget a background slice gets** (`board-vm-device`). Every
///    background slice, the first one a `RUN` makes included, gets a budget
///    of [`SLICE_BUDGET`], whatever the request or the server's
///    configuration asks for.
///
/// With a budget of 1, rules 1 and 2 read: a slice runs to the first
/// backward jump it takes, the first sleep that returns, or the program's
/// end. Blink's lap is two halves that each end in a sleep, and a jump:
///
/// ```text
///   slice 1: open, write high, sleep     slice 4: write high, sleep
///   slice 2: write low, sleep            slice 5: write low, sleep
///   slice 3: jump                        slice 6: jump
/// ```
///
/// The model is deliberately not the runtime. It decodes the handful of
/// opcodes the fixtures use with its own table, keeps its own stack, and
/// knows three capabilities by number. It shares no code with
/// `board-vm-runtime`, `board-vm-ir` or `board-vm-device`.
mod lap_model {
    /// The budget every background slice gets: the smallest there is.
    pub const SLICE_BUDGET: u32 = 1;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Call {
        Open { pin: u16 },
        Write { high: bool },
        Sleep(u16),
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum End {
        /// Stopped by its budget, at a backward jump or when a sleep
        /// returned; more slices follow.
        Running,
        Halted,
        /// The scripted write failed; `ip` is the offset of its `CALL`.
        WriteFault {
            ip: usize,
        },
    }

    /// The state of a run at the end of one slice. Counts are cumulative
    /// over the run, as the run report's are; `calls` are this slice's own.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Slice {
        pub executed: u32,
        pub stack_depth: u8,
        pub elapsed_ms: u32,
        pub open_handles: u8,
        pub calls: Vec<Call>,
        pub end: End,
    }

    impl Slice {
        pub fn writes(&self) -> usize {
            self.calls
                .iter()
                .filter(|call| matches!(call, Call::Write { .. }))
                .count()
        }
    }

    /// The code section of a BVM1 module: an 8-byte header, a one-byte code
    /// length, the code, then the constant count.
    fn code_of(module: &[u8]) -> &[u8] {
        assert_eq!(&module[..4], b"BVM1");
        let len = usize::from(module[8]);
        assert_eq!(module.len(), 9 + len + 1, "one code section, no constants");
        &module[9..9 + len]
    }

    /// Run `module` in the background for at most `slices` slices. The
    /// `failing_write`-th write of the run (counted from 1) fails.
    pub fn run(module: &[u8], slices: usize, failing_write: Option<usize>) -> Vec<Slice> {
        let code = code_of(module);
        let mut ip = 0usize;
        let mut stack: Vec<u32> = Vec::new();
        let (mut executed, mut elapsed_ms, mut open_handles) = (0u32, 0u32, 0u8);
        let mut writes = 0usize;
        let mut out = Vec::new();
        'slices: for _ in 0..slices {
            let mut in_slice = 0u32;
            let mut calls = Vec::new();
            let end = loop {
                let at = ip;
                let opcode = code[ip];
                executed += 1;
                in_slice += 1;
                match opcode {
                    0x00 => break End::Halted,
                    0x01 => ip += 1,
                    0x10 | 0x11 => {
                        stack.push(u32::from(opcode == 0x11));
                        ip += 1;
                    }
                    0x12 => {
                        stack.push(u32::from(code[ip + 1]));
                        ip += 2;
                    }
                    0x13 => {
                        stack.push(u32::from(u16::from_le_bytes([code[ip + 1], code[ip + 2]])));
                        ip += 3;
                    }
                    0x20 => {
                        stack.push(*stack.last().unwrap());
                        ip += 1;
                    }
                    0x30 => {
                        let offset = isize::from(code[ip + 1] as i8);
                        ip = (ip as isize + 2 + offset) as usize;
                        // Rule 1: a taken backward jump.
                        if offset < 0 && in_slice >= SLICE_BUDGET {
                            break End::Running;
                        }
                    }
                    0x40 => {
                        // Whether the call is one that may wait. Of the
                        // three in the model only the sleep is; the pin
                        // operations return at once.
                        let may_wait = match code[ip + 1] {
                            // gpio.open(pin, mode) -> handle
                            0x01 => {
                                let _mode = stack.pop().unwrap();
                                let pin = stack.pop().unwrap() as u16;
                                calls.push(Call::Open { pin });
                                open_handles += 1;
                                stack.push(1);
                                false
                            }
                            // gpio.write(handle, level)
                            0x02 => {
                                let high = stack.pop().unwrap() != 0;
                                let _handle = stack.pop().unwrap();
                                calls.push(Call::Write { high });
                                writes += 1;
                                if failing_write == Some(writes) {
                                    break End::WriteFault { ip: at };
                                }
                                false
                            }
                            // time.sleep_ms(duration)
                            0x10 => {
                                let duration = stack.pop().unwrap() as u16;
                                calls.push(Call::Sleep(duration));
                                elapsed_ms += u32::from(duration);
                                true
                            }
                            other => panic!("capability {other:#x} is not in the model"),
                        };
                        ip += 2;
                        // Rule 2: a call that may have waited has returned
                        // and there is more of the program to run.
                        if may_wait && ip < code.len() && in_slice >= SLICE_BUDGET {
                            break End::Running;
                        }
                    }
                    other => panic!("opcode {other:#x} is not in the model"),
                }
            };
            out.push(Slice {
                executed,
                stack_depth: stack.len() as u8,
                elapsed_ms,
                open_handles,
                calls,
                end,
            });
            if end != End::Running {
                break 'slices;
            }
        }
        out
    }
}

/// What [`ScriptedHal`] records for the model's calls: opens and writes
/// (it does not record sleeps), all on token 1.
fn model_records(slices: &[lap_model::Slice]) -> Vec<HalRecord> {
    slices
        .iter()
        .flat_map(|slice| &slice.calls)
        .filter_map(|call| match *call {
            lap_model::Call::Open { pin } => Some(HalRecord::Open { pin, token: 1 }),
            lap_model::Call::Write { .. } => Some(HalRecord::Write { token: 1 }),
            lap_model::Call::Sleep(_) => None,
        })
        .collect()
}

/// The model's records followed by `closes` attempts to close token 1.
fn model_records_then_closes(slices: &[lap_model::Slice], closes: usize) -> Vec<HalRecord> {
    let mut records = model_records(slices);
    records.extend(std::iter::repeat_n(HalRecord::Close { token: 1 }, closes));
    records
}

/// A background `RUN` served by the server makes two slices in one poll:
/// the one the `RUN` request itself runs, and the one the poll schedules
/// after serving it. A write fault scripted for "the scheduled slice" is
/// therefore the first write after the `RUN` slice's own.
fn first_write_of_the_scheduled_slice() -> usize {
    lap_model::run(&BLINK_MODULE, 1, None)[0].writes() + 1
}

/// The `RUN` slice and the scheduled slice whose first write fails.
fn model_scheduled_write_fault() -> Vec<lap_model::Slice> {
    let failing = first_write_of_the_scheduled_slice();
    let slices = lap_model::run(&BLINK_MODULE, 2, Some(failing));
    assert_eq!(slices.len(), 2);
    assert!(matches!(slices[1].end, lap_model::End::WriteFault { .. }));
    slices
}

/// The offset a model slice's write fault reports.
fn fault_ip(slice: &lap_model::Slice) -> usize {
    match slice.end {
        lap_model::End::WriteFault { ip } => ip,
        other => panic!("the model slice did not fault: {other:?}"),
    }
}

impl BoardHal for ScriptedHal {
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
        true
    }

    /// No buses: nothing for a bus to hold.
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
    }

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
        if self.pass_writes.get() != 0 {
            self.pass_writes.set(self.pass_writes.get() - 1);
        } else if self.fail_writes.get() != 0 {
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

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        self.inner.read_clock_ms()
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
    // Two close failures: the run's own release after the write fault
    // (BVM22, "Run-time faults and release") and the server's
    // `stop_and_reset` when it closes the peer. Only then is custody
    // retained.
    let close_failures = Rc::new(Cell::new(2));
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
            .passing_writes(first_write_of_the_scheduled_slice() - 1)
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
    let model = model_scheduled_write_fault();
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
                            ip,
                            kind: RuntimeErrorKind::CleanupFailed,
                        }),
                },
            error:
                Some(board_vm_runtime::RuntimeError {
                    ip: 0,
                    kind: RuntimeErrorKind::BoardFault,
                }),
        } => {
            assert_eq!(actual_peer, expected_peer);
            // The fault is the scheduled slice's first write, where the
            // model puts it.
            assert_eq!(ip, fault_ip(&model[1]));
        }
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
    // The model's calls up to the failing write, then the run's release
    // and the server's close that failed, and the retry that succeeded.
    assert_eq!(*records.borrow(), model_records_then_closes(&model, 3));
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
            .passing_writes(first_write_of_the_scheduled_slice() - 1)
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
    let model = model_scheduled_write_fault();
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
                            ip,
                            kind: RuntimeErrorKind::BoardFault,
                        }),
                },
        } => {
            assert_eq!(closed_peer, first_peer);
            assert_eq!(ip, fault_ip(&model[1]));
        }
        other => panic!("unexpected background close: {other:?}"),
    }
    assert_eq!(closed.background, None);
    assert_eq!(close_attempts.get(), 1);
    assert_eq!(factory_calls.get(), 1);
    // The model's calls up to the failing write, then the one close.
    assert_eq!(*records.borrow(), model_records_then_closes(&model, 1));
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
    // Two close failures: the run's own release after the write fault
    // (BVM22, "Run-time faults and release") and the server's
    // `stop_and_reset` when it closes the peer. Only then is custody
    // retained.
    let close_failures = Rc::new(Cell::new(2));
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
                .passing_writes(first_write_of_the_scheduled_slice() - 1)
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
    assert_eq!(close_attempts.get(), 2);
    assert!(server.retry_cleanup().is_ok());
    assert_eq!(close_attempts.get(), 3);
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
    // Two close failures: the run's own release after the write fault
    // (BVM22, "Run-time faults and release") and the server's
    // `stop_and_reset` when it closes the peer. Only then is custody
    // retained.
    let close_failures = Rc::new(Cell::new(2));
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
        move || {
            ScriptedHal::new(cf.clone(), wf.clone(), ca.clone(), rec.clone())
                .passing_writes(first_write_of_the_scheduled_slice() - 1)
        },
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
    assert_eq!(close_attempts.get(), 2);
    drop(peer);
    drop(server);
    assert_eq!(close_attempts.get(), 2);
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
        // `start_live_handle` ran the RUN slice and one scheduled slice;
        // then two failed closes and the one that succeeded.
        assert_eq!(
            *records.borrow(),
            model_records_then_closes(&lap_model::run(&BLINK_MODULE, 2, None), 3)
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
            // The RUN slice, one scheduled slice, and the drop's one close.
            assert_eq!(
                *records.borrow(),
                model_records_then_closes(&lap_model::run(&BLINK_MODULE, 2, None), 1)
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

    /// The model's calls as the loopback board's observer records them.
    fn model_events(slices: &[lap_model::Slice]) -> Vec<FakeEvent> {
        slices
            .iter()
            .flat_map(|slice| &slice.calls)
            .map(|call| match *call {
                lap_model::Call::Open { pin } => FakeEvent::GpioOpen {
                    pin,
                    mode: GpioMode::Output,
                    token: 1,
                },
                lap_model::Call::Write { high } => FakeEvent::GpioWrite {
                    token: 1,
                    level: if high { Level::High } else { Level::Low },
                },
                lap_model::Call::Sleep(duration) => FakeEvent::SleepMs(duration),
            })
            .collect()
    }

    /// The most one slice may execute: BVM03's bound, `b - 1 + L`, for the
    /// background budget and this module's code length.
    fn slice_bound(module: &[u8]) -> u32 {
        lap_model::SLICE_BUDGET - 1 + u32::from(module[8])
    }

    #[test]
    fn the_device_and_the_server_default_to_the_models_budget() {
        // The model's rule 3, checked against the two constants it stands
        // for. If either moves, every expectation below must be re-derived.
        assert_eq!(
            board_vm_device::DEFAULT_BACKGROUND_INSTRUCTION_SLICE,
            lap_model::SLICE_BUDGET
        );
        assert_eq!(
            board_vm_tcp_server::DEFAULT_BACKGROUND_INSTRUCTION_SLICE,
            lap_model::SLICE_BUDGET
        );
    }

    #[test]
    fn direct_slice_clamp_rows_are_finite_and_hal_observable() {
        // Whatever a background RUN asks for, its first slice gets the one
        // budget there is. So every row is the model's first slice: the
        // setup and the blink loop up to its first sleep.
        let model = lap_model::run(&BLINK_MODULE, 1, None);
        let slice = &model[0];
        assert_eq!(slice.end, lap_model::End::Running);
        // The row is not trivially empty, and it is inside the spec's bound.
        assert!(slice.writes() > 0);
        assert!(slice.executed <= slice_bound(&BLINK_MODULE));
        let expected_events = model_events(&model);
        for requested in [0, 1, 2, 12, 13, 14, 100_000, u32::MAX] {
            let (mut device, report) = upload_and_run(&BLINK_MODULE, requested);
            assert_eq!(report.instructions_executed, slice.executed, "{requested}");
            assert_eq!(report.status, RunStatus::Running, "{requested}");
            assert_eq!(report.open_handles, slice.open_handles, "{requested}");
            assert_eq!(report.stack_depth, slice.stack_depth, "{requested}");
            assert_eq!(report.elapsed_ms, slice.elapsed_ms, "{requested}");
            assert_eq!(report.return_count, 0);
            assert_eq!(device.hal().events(), expected_events.as_slice());
            device.stop_and_reset().unwrap();
            let mut expected_after = expected_events.clone();
            expected_after.push(FakeEvent::GpioClose { token: 1 });
            assert_eq!(device.hal().events(), expected_after.as_slice());
        }
    }

    #[test]
    fn max_budget_uses_independent_finite_fixture() {
        // The fixture is the blink module with its backward jump replaced by
        // NOP and HALT. It never jumps back, but it sleeps twice, and a
        // slice ends when a sleep returns: the model runs it in three
        // slices (to each sleep, then NOP and HALT), on any budget. The
        // largest budget a request can carry buys nothing more.
        assert_eq!(&FINITE_MODULE[33..], &[0x01, 0x00, 0x00]);
        let model = lap_model::run(&FINITE_MODULE, 8, None);
        assert_eq!(model.len(), 3);
        let (last, earlier) = model.split_last().unwrap();
        assert_eq!(last.end, lap_model::End::Halted);
        let mut before = 0;
        for slice in &model {
            assert!(slice.executed - before <= slice_bound(&FINITE_MODULE));
            before = slice.executed;
        }

        let (mut device, report) = upload_and_run(&FINITE_MODULE, u32::MAX);
        // The RUN's own slice, then one slice per poll until the HALT.
        let (first, scheduled) = earlier.split_first().unwrap();
        assert_eq!(first.end, lap_model::End::Running);
        assert_eq!(report.status, RunStatus::Running);
        assert_eq!(report.instructions_executed, first.executed);
        assert_eq!(report.stack_depth, first.stack_depth);
        assert_eq!(report.open_handles, first.open_handles);
        assert_eq!(report.elapsed_ms, first.elapsed_ms);
        for slice in scheduled.iter().chain([last]) {
            assert!(device.is_background_running());
            let report = device.poll_background(u32::MAX).unwrap().unwrap();
            let status = match slice.end {
                lap_model::End::Running => RunStatus::Running,
                lap_model::End::Halted => RunStatus::Halted,
                other => panic!("the model faulted: {other:?}"),
            };
            assert_eq!(report.status, status);
            assert_eq!(report.instructions_executed, slice.executed);
            // A halt without keep releases the pin and empties the stack
            // before the report (BVM22); a pause keeps both.
            let (depth, open) = if status == RunStatus::Halted {
                (0, 0)
            } else {
                (slice.stack_depth, slice.open_handles)
            };
            assert_eq!(report.stack_depth, depth);
            assert_eq!(report.open_handles, open);
            assert_eq!(report.elapsed_ms, slice.elapsed_ms);
        }
        // Nothing is left to schedule.
        assert!(!device.is_background_running());
        assert_eq!(device.poll_background(u32::MAX).unwrap(), None);
        // The halt's release closed the pin; `stop_and_reset` finds nothing
        // left to close.
        let mut expected_events = model_events(&model);
        expected_events.push(FakeEvent::GpioClose { token: 1 });
        assert_eq!(device.hal().events(), expected_events.as_slice());
        device.stop_and_reset().unwrap();
        assert_eq!(device.hal().events(), expected_events.as_slice());
        assert_eq!(board_vm_host::crc32_ieee(&FINITE_MODULE), FINITE_CRC32);
    }

    #[test]
    fn server_scheduled_slice_is_one_bounded_step_per_poll() {
        // Three slices of the model: the one the RUN request runs, the one
        // the same poll schedules after serving it, and the next poll's.
        // The configured budget does not appear in the model, because the
        // device clamps every background slice to a budget of 1: all four rows
        // must behave alike.
        let model = lap_model::run(&BLINK_MODULE, 3, None);
        assert_eq!(model.len(), 3);
        for configured in [1, 13, 14, 100_000] {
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
            // The RUN_REPORT the peer reads is the model's first slice,
            // encoded here with the protocol crate's own encoders.
            let mut header = [0u8; 32];
            let header_len = board_vm_protocol::encode_run_report_header(
                &RunReportHeader {
                    program_id: DEFAULT_PROGRAM_ID,
                    status: RunStatus::Running,
                    instructions_executed: model[0].executed,
                    elapsed_ms: model[0].elapsed_ms,
                    stack_depth: model[0].stack_depth,
                    open_handles: model[0].open_handles,
                    return_count: 0,
                },
                &mut header,
            )
            .unwrap();
            let mut expected_raw = [0u8; 64];
            let expected_raw_len = board_vm_protocol::encode_frame(
                &board_vm_protocol::Frame {
                    flags: 0x02,
                    message_type: board_vm_protocol::MessageType::RUN_REPORT,
                    request_id: run.request_id,
                    payload: &header[..header_len],
                },
                &mut expected_raw,
            )
            .unwrap();
            let mut expected_wire = [0u8; 64];
            let expected_wire_len =
                encode_wire_frame(&expected_raw[..expected_raw_len], &mut expected_wire).unwrap();
            assert_eq!(expected_wire_len, 24);
            let mut immediate = [0u8; 24];
            peer.read_exact(&mut immediate).unwrap();
            assert_eq!(immediate, expected_wire[..24]);

            let report = poll.background.expect("one scheduled background slice");
            let next = server.poll().unwrap();
            assert_eq!(next.connection, ConnectionEvent::Idle);
            let next_report = next.background.expect("one scheduled slice on Idle");
            for (actual, slice) in [(&report, &model[1]), (&next_report, &model[2])] {
                assert_eq!(actual.program_id, DEFAULT_PROGRAM_ID);
                assert_eq!(actual.status, RunStatus::Running);
                assert_eq!(slice.end, lap_model::End::Running);
                assert_eq!(actual.open_handles, slice.open_handles);
                assert_eq!(actual.instructions_executed, slice.executed);
                assert_eq!(actual.stack_depth, slice.stack_depth);
                assert_eq!(actual.elapsed_ms, slice.elapsed_ms);
                assert_eq!(actual.return_value, board_vm_runtime::Value::Unit);
            }
            // One poll, one slice, and a slice is bounded: the step between
            // two polls is real work and no more than the spec allows.
            let step = next_report.instructions_executed - report.instructions_executed;
            assert!(step > 0);
            assert!(step <= slice_bound(&BLINK_MODULE));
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
        // Two close failures: the run's own release after the write fault
        // (BVM22) and the server's `stop_and_reset` when it closes the
        // peer. Only then is custody retained.
        let close_failures = Rc::new(Cell::new(2));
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
        // The model: the RUN slice, the slice the Served poll schedules,
        // and then one slice per Idle poll up to the one that makes the
        // next write, which is made to fail. (Not every slice writes: the
        // slice after a lap's second sleep is the backward jump alone.)
        let before_idle = lap_model::run(&BLINK_MODULE, 2, None);
        let failing = before_idle
            .iter()
            .map(lap_model::Slice::writes)
            .sum::<usize>()
            + 1;
        let model = lap_model::run(&BLINK_MODULE, 8, Some(failing));
        let (faulting, healthy) = model.split_last().unwrap();
        assert!(matches!(faulting.end, lap_model::End::WriteFault { .. }));
        assert!(healthy.len() >= 2);
        let first_background = served.background.expect("first scheduled Idle predecessor");
        assert_eq!(first_background.instructions_executed, model[1].executed);
        assert_eq!(first_background.stack_depth, model[1].stack_depth);
        assert_eq!(first_background.open_handles, model[1].open_handles);
        assert_eq!(first_background.elapsed_ms, model[1].elapsed_ms);
        drain_responses(&mut peer, 1);

        // No bytes are written after the Served poll. Every poll from here
        // is Idle and schedules one slice. The slices the model says make
        // no write pass, although the next write is already set to fail;
        // the slice that reaches that write does not.
        write_failures.set(1);
        for slice in &healthy[2..] {
            assert_eq!(slice.writes(), 0);
            let idle = server.poll().unwrap();
            assert!(matches!(idle.connection, ConnectionEvent::Idle));
            let background = idle.background.expect("an Idle poll schedules a slice");
            assert_eq!(background.instructions_executed, slice.executed);
            assert_eq!(background.elapsed_ms, slice.elapsed_ms);
            assert_eq!(background.open_handles, slice.open_handles);
        }
        let pending = server.poll().unwrap_err();
        let expected_ip = fault_ip(faulting);
        assert!(matches!(
            pending,
            TcpServerError::CleanupPending {
                peer: Some(peer),
                reason: PeerCloseReason::Background {
                    preceding: board_vm_tcp_server::BackgroundPreceding::Idle,
                    error: board_vm_device::BackgroundRunError::Runtime(
                        board_vm_runtime::RuntimeError {
                            ip,
                            kind: RuntimeErrorKind::CleanupFailed
                        }
                    )
                },
                error: Some(board_vm_runtime::RuntimeError {
                    ip: 0,
                    kind: RuntimeErrorKind::BoardFault
                })
            } if peer == expected_peer && ip == expected_ip
        ));
        assert_eq!(close_attempts.get(), 2);
        let quarantined = records.borrow().clone();
        // Every call the model makes up to the failing write, then the two
        // closes that failed: the run's release and the server's.
        assert_eq!(quarantined, model_records_then_closes(&model, 2));

        let repeated = server.poll().unwrap_err();
        assert!(matches!(
            repeated,
            TcpServerError::CleanupPending {
                peer: Some(peer), ..
            } if peer == expected_peer
        ));
        assert_eq!(*records.borrow(), quarantined);
        assert!(server.retry_cleanup().is_ok());
        assert_eq!(close_attempts.get(), 3);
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
