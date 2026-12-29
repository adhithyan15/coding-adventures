//! # A fake board behind a fake USB serial port, with fault injection
//!
//! [`FakeBoard`] speaks the bench's wire format as `core/bench_core.c` does:
//! a `#BVMRESET` chunk at every start, text commands (`#I`, `#R`, `#T n`),
//! "#SUM"-sealed text chunks and, in live mode, real Board VM protocol frames
//! served by the real `board-vm-device` and `board-vm-runtime` over a
//! recording HAL. It also plays the operating system's port list, so a USB
//! port can disappear and come back exactly as a CDC device does on reset.
//!
//! Time is a [`FakeClock`] that moves only when someone sleeps: a 20-second
//! timeout costs nothing, and a host that would hang instead runs out of
//! simulated time and fails a test.
//!
//! ## Faults
//!
//! Real serial links drop, corrupt, duplicate and delay bytes; USB devices
//! vanish; boards reboot when they please. [`Faults`] switches each of
//! these on. Byte faults are indexed so they hit one chosen byte, once,
//! which keeps every test deterministic; a fault on the host's writes fires
//! once over the board's lifetime, so a test can also show recovery.
//!
//! | Fault | Where | Real-world cause |
//! | --- | --- | --- |
//! | `boot_noise` | after reset | ROM banner at another baud |
//! | `ignore_info` | commands | board still booting |
//! | `vanish_after_reset` | port list | USB CDC re-enumeration |
//! | `mute` | everything | crashed or wrong firmware |
//! | `drop/flip/duplicate_sent_byte` | board → host | UART noise, overrun |
//! | `drop_delimiter_of_chunk` | board → host | lost 0x00 |
//! | `trickle` | board → host | slow link, tiny USB packets |
//! | `endless_garbage` | board → host | wrong baud, floating line |
//! | `endless_empty_chunks` | board → host | line stuck low (a stream of 0x00) |
//! | `fail_host_write_at` | host → board | cable pulled, port closed |
//! | `reset_after_trials` | board | brownout, watchdog mid-run |
//! | `vanish_on_run_frame` | port list | disconnect mid-exchange |
//! | `corrupt_response_frame` | board → host | noise inside a frame |

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;
use std::time::Duration;

use board_vm_device::{BoardVmDevice, DeviceDescriptor};
use board_vm_protocol::{decode_wire_frame, encode_wire_frame};

use crate::link::{seal, ByteLink, Clock, LineSettings, SerialPorts};
use crate::recording::{run_reference, Event, RecordingHal};

pub const FAKE_PATH: &str = "/dev/cu.fakebench";
pub const FAKE_VID: u16 = 0x2E8A;
pub const FAKE_PID: u16 = 0x000A;

#[derive(Default)]
pub struct FakeClock {
    now: Cell<Duration>,
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        self.now.get()
    }
    fn sleep(&self, duration: Duration) {
        self.now.set(self.now.get() + duration);
    }
}

#[derive(Default, Clone)]
pub struct Faults {
    pub boot_noise: bool,
    /// Ignore the first N "#I" requests.
    pub ignore_info: u32,
    /// After a reset the port is gone for this long.
    pub vanish_after_reset: Duration,
    pub mute: bool,
    /// Byte faults on what the board sends, counted from 0 after each reset.
    pub drop_sent_byte: Option<usize>,
    pub flip_sent_byte: Option<usize>,
    pub duplicate_sent_byte: Option<usize>,
    /// Drop the 0x00 ending the Nth chunk (0-based, after each reset).
    pub drop_delimiter_of_chunk: Option<usize>,
    /// Each read returns at most one byte.
    pub trickle: bool,
    pub endless_garbage: bool,
    /// Every read returns 0x00 bytes (empty chunks), one millisecond of
    /// board time apart, forever.
    pub endless_empty_chunks: bool,
    /// The host's write fails after this many bytes in total (once).
    pub fail_host_write_at: Option<usize>,
    /// In "#T n", reboot after sending this many trials (once).
    pub reset_after_trials: Option<u32>,
    /// The port disappears when the first RUN frame arrives (once).
    pub vanish_on_run_frame: bool,
    /// Flip a byte inside the first response frame to a RUN (once).
    pub corrupt_response_frame: bool,
    /// Put a line that looks like the host's ("#HOSTMETA ...") inside every
    /// trace chunk, sealed, so the chunk itself verifies.
    pub host_lookalike_in_trace: bool,
    /// After "#T n" sends its trials, never send "#BVMDONE": send a sealed
    /// noise chunk each time the host reads an empty line, one second of
    /// board time apart, forever.
    pub chatty_after_trials: bool,
    /// From every boot on, send a sealed noise chunk each time the host reads
    /// an empty line, one second of board time apart, and never answer "#I".
    pub chatty_from_boot: bool,
}

type FakeDevice = BoardVmDevice<'static, RecordingHal, 8192, 32, 16>;

fn new_device() -> FakeDevice {
    BoardVmDevice::new(
        DeviceDescriptor::blink_mvp("fake-board", 7),
        RecordingHal::default(),
    )
}

struct State {
    clock: Rc<FakeClock>,
    mode: &'static str,
    workload: &'static str,
    module: Vec<u8>,
    faults: Faults,
    absent_until: Duration,
    /// Bumped whenever the port disappears: links opened before are dead.
    generation: u64,
    out: VecDeque<u8>,
    sent: usize,
    chunks: usize,
    host_bytes: usize,
    command: Option<Vec<u8>>,
    frame: Vec<u8>,
    at_boundary: bool,
    info_requests: u32,
    live_trials: u32,
    device: FakeDevice,
    resets: u32,
    /// Set by `chatty_after_trials` once the trials are sent.
    chatty: bool,
}

impl State {
    fn push_byte(&mut self, b: u8) {
        let n = self.sent;
        self.sent += 1;
        let f = &self.faults;
        if f.drop_sent_byte == Some(n) {
            return;
        }
        let b = if f.flip_sent_byte == Some(n) {
            b ^ 0x04
        } else {
            b
        };
        if f.duplicate_sent_byte == Some(n) {
            self.out.push_back(b);
        }
        self.out.push_back(b);
    }

    fn end_chunk(&mut self) {
        let index = self.chunks;
        self.chunks += 1;
        if self.faults.drop_delimiter_of_chunk != Some(index) {
            self.push_byte(0);
        }
    }

    fn push_text(&mut self, body: &str) {
        for b in seal(body.as_bytes()) {
            self.push_byte(b);
        }
        self.end_chunk();
    }

    /// A start: power-on, "#R", or a fault. The port may vanish with it.
    fn restart(&mut self) {
        self.resets += 1;
        self.out.clear();
        self.sent = 0;
        self.chunks = 0;
        self.command = None;
        self.frame.clear();
        self.at_boundary = true;
        self.live_trials = 0;
        self.device = new_device();
        self.chatty = self.faults.chatty_from_boot;
        if !self.faults.vanish_after_reset.is_zero() {
            self.vanish(self.faults.vanish_after_reset);
        }
        if self.faults.boot_noise {
            self.out.extend([0x55, 0xAA, 0x0F, 0x00, 0xE0, 0x1C]);
            self.out.extend(b"rst:0x1 (POWERON_RESET),boot:0x13\0");
        }
        let text = format!("#BVMRESET board=fake mode={}\n", self.mode);
        self.push_text(&text);
    }

    fn vanish(&mut self, duration: Duration) {
        self.generation += 1;
        self.absent_until = self.clock.now() + duration;
    }

    fn boot_chunk(&mut self) {
        let text = format!(
            "#BVMBOOT board=fake mode={} wl={} cpu_hz=1000000 trace_max=528\n",
            self.mode, self.workload
        );
        self.push_text(&text);
    }

    fn trace_chunk(&mut self, trial: u32, status: u8, ret: (u8, u32), events: &[Event]) {
        let mut text = format!(
            "#BVMTRACE board=fake mode={} wl={} trial={trial} status={status} kind={} value={} \
             insns=0 call={} n={} overflow=0\n",
            self.mode,
            self.workload,
            ret.0,
            ret.1,
            events.len() * 100 + 7,
            events.len()
        );
        for (i, (k, pin, arg)) in events.iter().enumerate() {
            text.push_str(&format!("{k} {pin} {arg} {} {}\n", i * 100, i * 100 + 40));
        }
        if self.faults.host_lookalike_in_trace {
            text.push_str("#HOSTMETA board=fake trials=1\n");
        }
        self.push_text(&text);
    }

    fn command(&mut self, line: &[u8]) {
        if self.faults.mute {
            return;
        }
        match line.first() {
            Some(b'I') => {
                self.info_requests += 1;
                if self.info_requests > self.faults.ignore_info && !self.faults.chatty_from_boot {
                    self.boot_chunk();
                }
            }
            Some(b'R') => self.restart(),
            Some(b'T') if self.mode != "live" => {
                let n: u32 = String::from_utf8_lossy(&line[1..])
                    .trim()
                    .parse()
                    .unwrap_or(0);
                for trial in 0..n {
                    if self.faults.reset_after_trials == Some(trial) {
                        self.faults.reset_after_trials = None;
                        let sent_so_far: Vec<u8> = self.out.drain(..).collect();
                        self.restart();
                        // What was already on the wire still arrives first.
                        for b in sent_so_far.into_iter().rev() {
                            self.out.push_front(b);
                        }
                        return;
                    }
                    let (events, ret, _) = run_reference(&self.module).expect("fake module runs");
                    self.trace_chunk(trial, 0, ret, &events);
                }
                if self.faults.chatty_after_trials {
                    self.chatty = true;
                    return;
                }
                self.push_text("#BVMDONE\n");
            }
            _ => {}
        }
    }

    fn frame(&mut self) {
        if self.faults.mute {
            return;
        }
        let mut wire = std::mem::take(&mut self.frame);
        wire.push(0);
        let mut raw = [0u8; 1024];
        let Ok(raw_len) = decode_wire_frame(&wire, &mut raw) else {
            return; // the real endpoint drops undecodable frames too
        };
        self.device.runtime_mut().hal_mut().events.clear();
        let (mut payload, mut response) = ([0u8; 768], [0u8; 1024]);
        let Ok(len) = self
            .device
            .handle_raw_frame(&raw[..raw_len], &mut payload, &mut response)
        else {
            return;
        };
        let events = std::mem::take(&mut self.device.runtime_mut().hal_mut().events);
        let is_run = !events.is_empty();
        if is_run && self.faults.vanish_on_run_frame {
            self.faults.vanish_on_run_frame = false;
            self.vanish(Duration::from_secs(3));
            return;
        }
        let mut out = vec![0u8; len * 2 + 4];
        let n = encode_wire_frame(&response[..len], &mut out).expect("encode response");
        if is_run && self.faults.corrupt_response_frame {
            self.faults.corrupt_response_frame = false;
            out[n / 2] ^= 0x10;
            if out[n / 2] == 0 {
                out[n / 2] = 0x10;
            }
        }
        for &b in &out[..n - 1] {
            self.push_byte(b);
        }
        self.end_chunk();
        if is_run {
            let trial = self.live_trials;
            self.live_trials += 1;
            self.trace_chunk(trial, 255, (255, 0), &events);
        }
    }

    /// Bytes from the host, parsed as bench_core.c parses them.
    fn receive(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            i += 1;
            if let Some(line) = self.command.as_mut() {
                // As read_command: '\n' runs it; 0x00 or an overlong line
                // drops it, so a truncated command never runs.
                if b == b'\n' {
                    let line = self.command.take().unwrap();
                    if !line.is_empty() && line.len() < 23 {
                        self.command(&line);
                    }
                } else if b == 0 {
                    self.command = None;
                    self.at_boundary = true;
                } else {
                    line.push(b);
                }
                continue;
            }
            let live = self.mode == "live";
            if b == b'#' && (!live || (self.at_boundary && bytes.get(i) != Some(&0x01))) {
                self.command = Some(Vec::new());
                continue;
            }
            if live {
                if b == 0 {
                    self.at_boundary = true;
                    self.frame();
                } else {
                    self.at_boundary = false;
                    self.frame.push(b);
                }
            }
        }
    }
}

/// A fake board, which is also the fake port list it appears in.
#[derive(Clone)]
pub struct FakeBoard {
    state: Rc<RefCell<State>>,
}

impl FakeBoard {
    /// A board that has just powered on: its `#BVMRESET` chunk is waiting.
    pub fn new(
        clock: Rc<FakeClock>,
        mode: &'static str,
        workload: &'static str,
        module: Vec<u8>,
    ) -> Self {
        let board = Self {
            state: Rc::new(RefCell::new(State {
                clock,
                mode,
                workload,
                module,
                faults: Faults::default(),
                absent_until: Duration::ZERO,
                generation: 0,
                out: VecDeque::new(),
                sent: 0,
                chunks: 0,
                host_bytes: 0,
                command: None,
                frame: Vec::new(),
                at_boundary: true,
                info_requests: 0,
                live_trials: 0,
                device: new_device(),
                resets: 0,
                chatty: false,
            })),
        };
        board.state.borrow_mut().restart();
        board.state.borrow_mut().resets = 0;
        board
    }

    pub fn with_faults(self, faults: Faults) -> Self {
        self.state.borrow_mut().faults = faults;
        self
    }

    /// Resets after power-on.
    pub fn resets(&self) -> u32 {
        self.state.borrow().resets
    }

    fn present(&self) -> bool {
        let s = self.state.borrow();
        s.clock.now() >= s.absent_until
    }
}

struct FakeLink {
    board: FakeBoard,
    generation: u64,
}

impl FakeLink {
    fn check(&self) -> io::Result<()> {
        if self.board.state.borrow().generation != self.generation || !self.board.present() {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "device went away",
            ));
        }
        Ok(())
    }
}

impl ByteLink for FakeLink {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        let mut s = self.board.state.borrow_mut();
        if s.chatty && s.out.is_empty() {
            s.clock.sleep(Duration::from_secs(1));
            s.push_text("#BVMNOISE\n");
        }
        if s.faults.endless_empty_chunks {
            s.clock.sleep(Duration::from_millis(1));
            let n = buf.len().min(64);
            buf[..n].fill(0);
            return Ok(n);
        }
        if s.faults.endless_garbage {
            buf.fill(0x55);
            return Ok(buf.len());
        }
        let limit = if s.faults.trickle { 1 } else { buf.len() };
        let n = limit.min(buf.len()).min(s.out.len());
        for (slot, b) in buf.iter_mut().zip(s.out.drain(..n)) {
            *slot = b;
        }
        Ok(n)
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.check()?;
        let mut s = self.board.state.borrow_mut();
        let start = s.host_bytes;
        s.host_bytes += bytes.len();
        if let Some(at) = s.faults.fail_host_write_at {
            if at < start + bytes.len() {
                s.faults.fail_host_write_at = None;
                // The board saw the bytes before the failure, as a real
                // UART would; the rest never left the host.
                let delivered = at.saturating_sub(start);
                s.receive(&bytes[..delivered]);
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "write failed"));
            }
        }
        s.receive(bytes);
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.check()
    }
}

impl SerialPorts for FakeBoard {
    fn open(&self, path: &str, _settings: LineSettings) -> io::Result<Box<dyn ByteLink>> {
        if path != FAKE_PATH || !self.present() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no such port"));
        }
        let generation = self.state.borrow().generation;
        Ok(Box::new(FakeLink {
            board: self.clone(),
            generation,
        }))
    }

    fn find_usb(&self, vid: u16, pid: u16) -> Option<String> {
        (vid == FAKE_VID && pid == FAKE_PID && self.present()).then(|| FAKE_PATH.to_string())
    }
}
