//! Command-line arguments, and choosing what to connect to.

use std::io::{BufRead, Write};

use board_vm_cli::{
    is_sim_endpoint, open_hardware_stream, ByteStream, HardwareStream, ReplOptions, SimLink,
};
use std::time::Duration;

use crate::link::{open_serial_port, SerialOptions};
use crate::response::Failure;
use crate::session::Session;
use crate::sync::{bounded_frames, open_in_step, BoundedTransport, ConsoleTransport, Timing};
use crate::transport::{Connector, EventSource, Hardware, SimBoard};
use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_serial::line::{fresh_nonces, monotonic_micros, SerialLine};

/// The serial transport's own default, so both front ends behave alike.
const DEFAULT_TIMEOUT_MS: u64 = 1_000;
const DEFAULT_BAUD_RATE: u32 = 115_200;
const MAX_TIMEOUT_MS: u64 = 600_000;
const MAX_CONSOLE_PREFIX: usize = 32;

pub const USAGE: &str = "usage: board-vm-session [--endpoint <ep> | --port <path>] \
[--board <id>] [--baud <n>] [--timeout-ms <n>] [--console-prefix <text>]
  <ep>: serial://, tcp://, ble://, btspp://, or a simulated board: sim://, sim://<profile>
  (uno-r4-wifi, esp32, pico, pico-w) or sim://<scenario text>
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
                SerialLine::new(port),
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

/// Say why the arguments cannot be used, and give the usage status.
fn refuse<W: Write, E: Write>(message: String, output: &mut W, log: &mut E) -> u8 {
    // Diagnostics are best effort; the `err` line is the contract.
    let _ = writeln!(log, "{USAGE}");
    let line = Failure::new("session", "usage", message).render(&[]);
    let _ = writeln!(output, "{line}").and_then(|()| output.flush());
    2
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
        Err(message) => return refuse(message, output, log),
    };
    let Options {
        board: options,
        console_prefix,
    } = options;
    if let Some(endpoint) = options.endpoint.as_deref().filter(|ep| is_sim_endpoint(ep)) {
        // Built here, so that a bad name or scenario is a usage error; the
        // connector then hands out the same board each time.
        let link = match SimLink::open(endpoint) {
            Ok(link) => link,
            Err(message) => return refuse(message, output, log),
        };
        let label = link.label();
        let board = SimBoard::new(link);
        let connect = Box::new(move || Ok((label.clone(), board.clone())));
        start(connect, input, output, log)
    } else if let (Some(prefix), Some(path)) = (console_prefix, options.port.clone()) {
        let mut serial = SerialOptions::new(path);
        serial.baud_rate = options.baud_rate;
        serial.timeout = Duration::from_millis(options.timeout_ms);
        serial.console_prefix = prefix;
        let connect = Box::new(move || {
            open_serial_port(&serial).map(|transport| (serial.label(), Hardware(transport)))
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
