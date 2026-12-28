//! Command-line arguments, and choosing what to connect to.

use std::io::{BufRead, Write};

use board_vm_cli::{
    is_sim_endpoint, open_hardware_stream, ByteStream, HardwareStream, ReplOptions,
};
use board_vm_serial::{BoardSerialTransport, ClearBuffer, SerialConfig, SerialPort};
use std::io::{self, Read};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::response::Failure;
use crate::session::Session;
use crate::sync::{
    bounded_frames, open_in_step, BoundedTransport, ConsoleTransport, Micros, TimedPort, Timing,
};
use crate::transport::{Connector, EventSource, Hardware, SimBoard};
use board_vm_client::{RawFrameTransport, TransportError};

/// The serial transport's own default, so both front ends behave alike.
const DEFAULT_TIMEOUT_MS: u64 = 1_000;
const DEFAULT_BAUD_RATE: u32 = 115_200;
const MAX_TIMEOUT_MS: u64 = 600_000;
/// Time for a board that resets when its port is opened to boot.
const CONSOLE_SETTLE_MS: u64 = 2_000;
const MAX_CONSOLE_PREFIX: usize = 32;

pub const USAGE: &str = "usage: board-vm-session [--endpoint <ep> | --port <path>] \
[--board <id>] [--baud <n>] [--timeout-ms <n>] [--console-prefix <text>]
  --timeout-ms: longest silence from the board. On serial and TCP one request is also
  bounded as a whole: timeout plus the time the line carries 65536 bytes (655360000/baud ms)";

struct Options {
    board: ReplOptions,
    /// Text chunks to discard from the serial stream (BVM04h section 2.1).
    console_prefix: Option<String>,
}

fn options<I: Iterator<Item = String>>(mut args: I) -> Result<Options, String> {
    let mut console_prefix = None;
    let mut options = ReplOptions {
        port: None,
        endpoint: None,
        board: "auto".to_owned(),
        baud_rate: DEFAULT_BAUD_RATE,
        timeout_ms: DEFAULT_TIMEOUT_MS,
        program_id: 1,
        instruction_budget: 1,
        host_nonce: 0,
    };
    while let Some(name) = args.next() {
        let value = args.next().ok_or_else(|| format!("{name} needs a value"))?;
        match name.as_str() {
            "--endpoint" => options.endpoint = Some(value),
            "--port" => options.port = Some(value),
            "--board" => options.board = value,
            "--baud" => {
                options.baud_rate = value
                    .parse()
                    .ok()
                    .filter(|baud| *baud > 0)
                    .ok_or("--baud must be a positive number")?;
            }
            "--timeout-ms" => {
                options.timeout_ms = value
                    .parse()
                    .ok()
                    .filter(|ms| (1..=MAX_TIMEOUT_MS).contains(ms))
                    .ok_or("--timeout-ms must be 1..600000")?;
            }
            "--console-prefix" => {
                let fits = (1..=MAX_CONSOLE_PREFIX).contains(&value.len())
                    && value.bytes().all(|b| (0x20..0x7F).contains(&b));
                if !fits {
                    return Err("--console-prefix must be 1..32 printable characters".to_owned());
                }
                console_prefix = Some(value);
            }
            _ => return Err(format!("unknown option {name}")),
        }
    }
    if options.port.is_some() && options.endpoint.is_some() {
        return Err("--endpoint cannot be combined with --port".to_owned());
    }
    if console_prefix.is_some() && options.port.is_none() {
        return Err("--console-prefix needs --port".to_owned());
    }
    Ok(Options {
        board: options,
        console_prefix,
    })
}

/// The operating system's serial port, as start-up sees it.
struct SerialLine(Box<dyn SerialPort>);

impl Read for SerialLine {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.0.read(out)
    }
}

impl Write for SerialLine {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl TimedPort for SerialLine {
    fn set_read_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        self.0.set_timeout(timeout).map_err(io::Error::from)
    }
}

/// The host's monotonic clock in microseconds, counted from now.
fn monotonic_micros() -> Micros {
    let start = Instant::now();
    Rc::new(move || u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX))
}

/// HELLO nonces no earlier session used: the wall clock's nanoseconds, then
/// a xorshift step per nonce. They need to differ from old ones still on the
/// line, not to be secret.
fn fresh_nonces() -> impl FnMut() -> u32 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    // Fold all 128 bits in; xorshift must not start at zero.
    let mut state = (nanos as u32) ^ ((nanos >> 32) as u32) | 1;
    move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    }
}

/// Open a serial port for a board that prints on the protocol's wire: the
/// port is brought into step (`sync`), closes only when quiet, and has the
/// console filter between it and the frames.
fn open_console_port(
    path: &str,
    baud_rate: u32,
    timeout_ms: u64,
    prefix: &str,
) -> Result<(String, impl RawFrameTransport), String> {
    let timeout = Duration::from_millis(timeout_ms);
    let config = SerialConfig::new(path)
        .baud_rate(baud_rate)
        .timeout(timeout)
        .dtr_on_open(true)
        .clear_on_open(false)
        .settle_on_open(Duration::from_millis(CONSOLE_SETTLE_MS));
    let port = BoardSerialTransport::<_, 1024>::open(&config)
        .map_err(|error| format!("{error:?}"))?
        .into_inner()
        .into_inner();
    port.clear(ClearBuffer::Input)
        .map_err(|error| format!("{error:?}"))?;
    let timing = Timing { timeout, baud_rate };
    let transport = open_in_step(
        SerialLine(port),
        prefix,
        &timing,
        monotonic_micros(),
        &mut fresh_nonces(),
    )
    // What happened first, the port last: a long path must not push the
    // explanation out of the message.
    .map_err(|error| format!("{error} (serial {path})"))?;
    Ok((format!("serial {path} baud={baud_rate}"), transport))
}

/// Every hardware endpoint without `--console-prefix`, each with the bounds
/// its kind of stream can take.
///
/// ```text
///  serial      in step at start, quiet close, exchange deadline
///  TCP         exchange deadline
///  Bluetooth   whole frames from the operating system; nothing to bound here
/// ```
enum Bounded {
    Serial(ConsoleTransport<SerialLine>),
    Tcp(BoundedTransport<Box<dyn ByteStream>>),
    Framed(Box<dyn RawFrameTransport>),
}

impl RawFrameTransport for Bounded {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        match self {
            Self::Serial(transport) => transport.exchange_raw_frame(request, response_out),
            Self::Tcp(transport) => transport.exchange_raw_frame(request, response_out),
            Self::Framed(transport) => transport.exchange_raw_frame(request, response_out),
        }
    }
}

/// Open what `options` names and put the session's bounds on it. The
/// streams are opened by `board-vm-cli`, exactly as its own front end
/// opens them (board open plans, settle times, socket timeouts).
fn open_bounded(options: &ReplOptions) -> Result<(String, Bounded), String> {
    let timing = Timing {
        timeout: Duration::from_millis(options.timeout_ms),
        baud_rate: options.baud_rate,
    };
    let (label, stream) = open_hardware_stream(options).map_err(|error| error.to_string())?;
    let transport = match stream {
        HardwareStream::Serial(port) => Bounded::Serial(
            open_in_step(
                SerialLine(port),
                "",
                &timing,
                monotonic_micros(),
                &mut fresh_nonces(),
            )
            .map_err(|error| format!("{error} ({label})"))?,
        ),
        HardwareStream::Tcp(stream) => {
            Bounded::Tcp(bounded_frames(stream, &timing, monotonic_micros()))
        }
        HardwareStream::Framed(transport) => Bounded::Framed(transport),
    };
    Ok((label, transport))
}

/// Run a whole session and return the process exit status: 0 for a clean end,
/// 1 if the session could not start or the pipes failed, 2 for bad arguments.
pub fn run<I, R, W, E>(args: I, input: &mut R, output: &mut W, log: &mut E) -> u8
where
    I: Iterator<Item = String>,
    R: BufRead,
    W: Write,
    E: Write,
{
    let options = match options(args) {
        Ok(options) => options,
        Err(message) => {
            // Diagnostics are best effort; the `err` line is the contract.
            let _ = writeln!(log, "{USAGE}");
            let line = Failure::new("session", "usage", message).render(&[]);
            let _ = writeln!(output, "{line}").and_then(|()| output.flush());
            return 2;
        }
    };
    let Options {
        board: options,
        console_prefix,
    } = options;
    if options.endpoint.as_deref().is_some_and(is_sim_endpoint) {
        let connect = Box::new(|| {
            Ok((
                "sim://loopback (simulated board, no hardware)".to_owned(),
                SimBoard::default(),
            ))
        });
        start(connect, input, output, log)
    } else if let (Some(prefix), Some(path)) = (console_prefix, options.port.clone()) {
        let connect = Box::new(move || {
            open_console_port(&path, options.baud_rate, options.timeout_ms, &prefix)
                .map(|(label, transport)| (label, Hardware(transport)))
        });
        start(connect, input, output, log)
    } else {
        let connect = Box::new(move || {
            open_bounded(&options).map(|(label, transport)| (label, Hardware(transport)))
        });
        start(connect, input, output, log)
    }
}

/// Run a session over any connector; tests pass faulty ones here.
pub fn start<T, R, W, E>(connect: Connector<T>, input: &mut R, output: &mut W, log: &mut E) -> u8
where
    T: RawFrameTransport + EventSource,
    R: BufRead,
    W: Write,
    E: Write,
{
    let mut session = Session::new(connect);
    let (banner, opened) = match session.open() {
        Ok(line) => (line, true),
        Err(line) => (line, false),
    };
    let result = writeln!(output, "{banner}")
        .and_then(|()| output.flush())
        .and_then(|()| {
            if opened {
                session.serve(input, output)
            } else {
                Ok(())
            }
        });
    match result {
        Ok(()) if opened => 0,
        Ok(()) => 1,
        Err(error) => {
            let _ = writeln!(log, "board-vm-session: {error}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonces_differ_and_the_clock_does_not_go_back() {
        let mut next = fresh_nonces();
        let drawn: Vec<u32> = (0..64).map(|_| next()).collect();
        let mut distinct = drawn.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), drawn.len());
        assert!(drawn.iter().all(|nonce| *nonce != 0));
        let clock = monotonic_micros();
        let first = clock();
        assert!(clock() >= first);
    }
}
