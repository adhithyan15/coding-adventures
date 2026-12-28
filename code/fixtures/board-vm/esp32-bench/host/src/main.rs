//! # bvm-bench: the host side of the BVM20 benchmark
//!
//! ```text
//! bvm-bench emit <dir> [workload...]
//!     For each workload write <wl>.bvm (module bytes), <wl>.c (native C
//!     ejected from those bytes), <wl>.vmtrace (the effect trace from the
//!     Rust VM with a recording HAL) and bvm_native.h.
//!
//! bvm-bench collect <port> <mode> <workload> <trials> <out>
//!     Reset the board, wait for its boot chunk, run the workload <trials>
//!     times and save every chunk the board sent. In live mode the host
//!     uploads the module and sends RUN frames; otherwise it sends "R <n>".
//!
//! bvm-bench live-iterate <port> <edits> <out>
//!     The live edit loop: for each edit, assemble a changed program, upload
//!     it, run it and wait for its trace. Records host wall time per edit.
//! ```
//!
//! Wire: the board sends two kinds of 0x00-terminated chunks. Protocol frames
//! are COBS-encoded; text chunks start with "#BVM". A COBS frame's second
//! byte is the protocol version (0x01), never 'B', so the two never collide.

mod workloads;

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use board_vm_client::{BoardVmClient, RawFrameTransport, RunValue, TransportError};
use board_vm_eject::native_c::{eject_native_c, write_native_header, NativeTarget};
use board_vm_ir::{parse_module, CapabilitySet};
use board_vm_protocol::{decode_wire_frame, encode_wire_frame};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level, Runtime, RunStatus, Value};

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

/// The client's error type does not implement `std::error::Error`; keep its
/// Debug form so a failed exchange still says what went wrong.
fn board<T>(result: Result<T, board_vm_client::ClientError>) -> Fallible<T> {
    result.map_err(|e| format!("board exchange failed: {e:?}").into())
}

const BAUD: u32 = 921_600;
const VM_BUDGET: u32 = 10_000_000;

// ----- Recording HAL: the reference VM trace ---------------------------------

/// Effect kinds, numbered as in the firmware's bench_hooks.cpp.
const EV_OPEN: u8 = 1;
const EV_WRITE: u8 = 2;
const EV_READ: u8 = 3;
const EV_CLOSE: u8 = 4;
const EV_SLEEP: u8 = 5;

/// Mirrors the bench pin policy: GPIO2 and GPIO4 only; GPIO4 reads HIGH.
#[derive(Default)]
struct RecordingHal {
    events: Vec<(u8, u16, u16)>,
}

impl BoardHal for RecordingHal {
    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet::blink_mvp()
    }
    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        if pin != 2 && pin != 4 {
            return Err(HalError::InvalidPin);
        }
        let mode = match mode {
            GpioMode::Input => 0,
            GpioMode::Output => 1,
            GpioMode::InputPullup => 2,
            GpioMode::InputPulldown => 3,
        };
        self.events.push((EV_OPEN, pin, mode));
        Ok(pin as u32)
    }
    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        self.events
            .push((EV_WRITE, token as u16, (level == Level::High) as u16));
        Ok(())
    }
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        let level = if token == 4 { Level::High } else { Level::Low };
        self.events
            .push((EV_READ, token as u16, (level == Level::High) as u16));
        Ok(level)
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.events.push((EV_CLOSE, token as u16, 0));
        Ok(())
    }
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.events.push((EV_SLEEP, 0, duration_ms));
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        0
    }
}

/// (kind, value) as the firmware encodes a return: 0 unit, 1 bool, 2 u8,
/// 3 u16, 4 u32.
fn value_code(value: &Value) -> (u8, u32) {
    match *value {
        Value::Bool(b) => (1, b as u32),
        Value::U8(v) => (2, v as u32),
        Value::U16(v) => (3, v as u32),
        Value::U32(v) => (4, v),
        _ => (0, 0),
    }
}

fn run_value_code(values: &[RunValue]) -> (u8, u32) {
    match values.first() {
        Some(RunValue::Bool(b)) => (1, *b as u32),
        Some(RunValue::U8(v)) => (2, *v as u32),
        Some(RunValue::U16(v)) => (3, *v as u32),
        Some(RunValue::U32(v)) => (4, *v),
        _ => (0, 0),
    }
}

fn vm_trace(module: &[u8]) -> Fallible<String> {
    let parsed = parse_module(module).map_err(|e| format!("{e:?}"))?;
    let mut runtime: Runtime<RecordingHal, 32, 16> = Runtime::new(RecordingHal::default());
    let report = runtime
        .run_code(parsed.code, VM_BUDGET)
        .map_err(|e| format!("{e:?}"))?;
    if report.status != RunStatus::Halted {
        return Err(format!("reference run ended {:?}", report.status).into());
    }
    let (kind, value) = value_code(&report.return_value);
    let mut out = format!(
        "return kind={kind} value={value} insns={}\n",
        report.instructions_executed
    );
    for (k, pin, arg) in &runtime.hal().events {
        writeln!(out, "{k} {pin} {arg}")?;
    }
    Ok(out)
}

fn emit(dir: &Path, names: &[String]) -> Fallible<()> {
    fs::create_dir_all(dir)?;
    let mut header = String::new();
    write_native_header(&mut header)?;
    fs::write(dir.join("bvm_native.h"), header)?;
    for name in names {
        let module = workloads::by_name(name)
            .ok_or_else(|| format!("unknown workload {name}"))?
            .map_err(|e| format!("{name}: {e:?}"))?;
        let mut c = String::from("#include \"bvm_native.h\"\n\n");
        let summary = eject_native_c(&module, "bench_workload", &NativeTarget::ESP32_BENCH, &mut c)
            .map_err(|e| format!("{name}: ejection refused: {e:?}"))?;
        fs::write(dir.join(format!("{name}.bvm")), &module)?;
        fs::write(dir.join(format!("{name}.c")), c)?;
        fs::write(dir.join(format!("{name}.vmtrace")), vm_trace(&module)?)?;
        println!("{name}: module {} bytes, {summary:?}", module.len());
    }
    Ok(())
}

// ----- Serial link -----------------------------------------------------------

struct Link {
    port: Box<dyn serialport::SerialPort>,
    rx: Vec<u8>,
    text: VecDeque<Vec<u8>>,
    timeout: Duration,
}

fn is_text(chunk: &[u8]) -> bool {
    chunk.starts_with(b"#BVM")
}

impl Link {
    fn open(path: &str) -> Fallible<Self> {
        let port = serialport::new(path, BAUD)
            .timeout(Duration::from_millis(50))
            .open()?;
        Ok(Self {
            port,
            rx: Vec::new(),
            text: VecDeque::new(),
            timeout: Duration::from_secs(30),
        })
    }

    /// EN low via RTS with GPIO0 high (DTR released): a normal reset into
    /// the flashed application, on the DevKit's two-transistor reset circuit.
    fn reset_board(&mut self) -> Fallible<()> {
        self.port.write_data_terminal_ready(false)?;
        self.port.write_request_to_send(true)?;
        std::thread::sleep(Duration::from_millis(120));
        self.port.write_request_to_send(false)?;
        self.rx.clear();
        self.text.clear();
        Ok(())
    }

    /// The next 0x00-terminated chunk, without its terminator.
    fn next_chunk(&mut self) -> io::Result<Vec<u8>> {
        let deadline = Instant::now() + self.timeout;
        let mut buf = [0u8; 4096];
        loop {
            if let Some(end) = self.rx.iter().position(|&b| b == 0) {
                let chunk = self.rx[..end].to_vec();
                self.rx.drain(..=end);
                return Ok(chunk);
            }
            if Instant::now() > deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "no chunk from board"));
            }
            match self.port.read(&mut buf) {
                Ok(n) => self.rx.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// The next text chunk, whether it was queued while waiting for a frame
    /// or arrives now. Non-text chunks here are unexpected and skipped.
    fn next_text(&mut self) -> io::Result<Vec<u8>> {
        if let Some(chunk) = self.text.pop_front() {
            return Ok(chunk);
        }
        loop {
            let chunk = self.next_chunk()?;
            if is_text(&chunk) {
                return Ok(chunk);
            }
        }
    }

    /// Discard everything (ROM boot messages included) up to the boot chunk.
    fn wait_boot(&mut self) -> io::Result<Vec<u8>> {
        loop {
            let chunk = self.next_chunk()?;
            if chunk.starts_with(b"#BVMBOOT") {
                return Ok(chunk);
            }
        }
    }
}

impl RawFrameTransport for Link {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let mut wire = vec![0u8; request.len() * 2 + 8];
        let n = encode_wire_frame(request, &mut wire).map_err(|_| TransportError::Io)?;
        self.port.write_all(&wire[..n]).map_err(|_| TransportError::Io)?;
        self.port.flush().map_err(|_| TransportError::Io)?;
        loop {
            let mut chunk = self.next_chunk().map_err(|_| TransportError::Io)?;
            if is_text(&chunk) {
                self.text.push_back(chunk);
                continue;
            }
            if chunk.is_empty() {
                continue;
            }
            chunk.push(0);
            return decode_wire_frame(&chunk, response_out).map_err(|_| TransportError::Io);
        }
    }
}

// ----- Collection ------------------------------------------------------------

fn text(chunk: &[u8]) -> String {
    String::from_utf8_lossy(chunk).into_owned()
}

fn collect(port: &str, mode: &str, name: &str, trials: u32, out: &Path) -> Fallible<()> {
    let module = workloads::by_name(name)
        .ok_or("unknown workload")?
        .map_err(|e| format!("{e:?}"))?;
    let mut link = Link::open(port)?;
    link.reset_board()?;
    let boot = text(&link.wait_boot()?);
    let mut log = format!("#HOSTMETA mode={mode} wl={name} module_len={}\n", module.len());
    log.push_str(&boot);
    if !boot.contains(&format!("mode={mode} ")) {
        return Err(format!("board is running a different build: {boot}").into());
    }

    if mode == "live" {
        let mut client: BoardVmClient<Link, 512, 768, 768> = BoardVmClient::new(link);
        board(client.hello(0xB20_0001))?;
        let upload_start = Instant::now();
        board(client.upload_program(1, &module))?;
        writeln!(log, "#HOSTUPLOAD us={}", upload_start.elapsed().as_micros())?;
        for trial in 0..trials {
            let start = Instant::now();
            let report = board(client.run(1, 0, VM_BUDGET, 0))?;
            let host_us = start.elapsed().as_micros();
            let chunk = client.transport_mut().next_text()?;
            let (kind, value) = run_value_code(&report.returns);
            let status = (report.status != board_vm_protocol::RunStatus::Halted) as u8;
            log.push_str(&text(&chunk));
            writeln!(
                log,
                "#HOST trial={trial} status={status} kind={kind} value={value} insns={} \
                 host_us={host_us} elapsed_ms={}",
                report.instructions_executed, report.elapsed_ms
            )?;
            std::thread::sleep(Duration::from_millis(20));
        }
    } else {
        link.port.write_all(format!("R {trials}\n").as_bytes())?;
        loop {
            let chunk = link.next_text()?;
            let done = chunk.starts_with(b"#BVMDONE");
            log.push_str(&text(&chunk));
            if done {
                break;
            }
        }
    }
    fs::write(out, log)?;
    Ok(())
}

fn live_iterate(port: &str, edits: u16, out: &Path) -> Fallible<()> {
    let mut link = Link::open(port)?;
    link.reset_board()?;
    let boot = text(&link.wait_boot()?);
    if !boot.contains("mode=live ") {
        return Err("board is not running the live build".into());
    }
    let mut client: BoardVmClient<Link, 512, 768, 768> = BoardVmClient::new(link);
    board(client.hello(0xB20_0002))?;
    let mut log = String::from("edit,module_bytes,assemble_us,upload_us,run_us,total_us,trace_ok\n");
    for e in 0..edits {
        // The edit is "saved" here: everything after is the tool's latency.
        let t0 = Instant::now();
        let module = workloads::edit(e).map_err(|err| format!("{err:?}"))?;
        let t1 = Instant::now();
        board(client.upload_program(1, &module))?;
        let t2 = Instant::now();
        board(client.run(1, 0, VM_BUDGET, 0))?;
        let chunk = client.transport_mut().next_text()?;
        let t3 = Instant::now();
        // The trace must show exactly the edited number of writes.
        let writes = text(&chunk).lines().filter(|l| l.starts_with("2 2 ")).count();
        let ok = writes == (10 + 2 * e) as usize;
        writeln!(
            log,
            "{e},{},{},{},{},{},{ok}",
            module.len(),
            (t1 - t0).as_micros(),
            (t2 - t1).as_micros(),
            (t3 - t2).as_micros(),
            (t3 - t0).as_micros()
        )?;
    }
    fs::write(out, log)?;
    Ok(())
}

fn main() -> Fallible<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("emit") if args.len() >= 2 => {
            let names: Vec<String> = if args.len() > 2 {
                args[2..].to_vec()
            } else {
                workloads::NAMES.iter().map(|s| s.to_string()).collect()
            };
            emit(Path::new(&args[1]), &names)
        }
        Some("collect") if args.len() == 6 => collect(
            &args[1],
            &args[2],
            &args[3],
            args[4].parse()?,
            Path::new(&args[5]),
        ),
        Some("live-iterate") if args.len() == 4 => {
            live_iterate(&args[1], args[2].parse()?, Path::new(&args[3]))
        }
        _ => Err("usage: bvm-bench emit <dir> [wl...] | collect <port> <mode> <wl> <trials> <out> \
                  | live-iterate <port> <edits> <out>"
            .into()),
    }
}
