//! Command-line arguments, and choosing what to connect to.

use std::io::{BufRead, Write};

use board_vm_cli::{is_sim_endpoint, open_hardware_transport, ReplOptions};
use board_vm_serial::{BoardSerialTransport, ClearBuffer, SerialConfig};
use board_vm_stream::StreamTransport;
use std::time::Duration;

use crate::console::ConsoleFilter;

use crate::response::Failure;
use crate::session::Session;
use crate::transport::{Connector, EventSource, Hardware, SimBoard};
use board_vm_client::RawFrameTransport;

/// The serial transport's own default, so both front ends behave alike.
const DEFAULT_TIMEOUT_MS: u64 = 1_000;
const DEFAULT_BAUD_RATE: u32 = 115_200;
const MAX_TIMEOUT_MS: u64 = 600_000;
/// Time for a board that resets when its port is opened to boot.
const CONSOLE_SETTLE_MS: u64 = 2_000;
const MAX_CONSOLE_PREFIX: usize = 32;

pub const USAGE: &str = "usage: board-vm-session [--endpoint <ep> | --port <path>] \
[--board <id>] [--baud <n>] [--timeout-ms <n>] [--console-prefix <text>]";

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

/// Open a serial port with the console filter between it and the frames.
fn open_console_port(
    path: &str,
    baud_rate: u32,
    timeout_ms: u64,
    prefix: &str,
) -> Result<(String, impl RawFrameTransport), String> {
    let config = SerialConfig::new(path)
        .baud_rate(baud_rate)
        .timeout(Duration::from_millis(timeout_ms))
        .dtr_on_open(true)
        .clear_on_open(false)
        .settle_on_open(Duration::from_millis(CONSOLE_SETTLE_MS));
    let port = BoardSerialTransport::<_, 1024>::open(&config)
        .map_err(|error| format!("{error:?}"))?
        .into_inner()
        .into_inner();
    port.clear(ClearBuffer::Input)
        .map_err(|error| format!("{error:?}"))?;
    let transport: StreamTransport<_, 1024> =
        StreamTransport::new(ConsoleFilter::new(port, prefix));
    Ok((format!("serial {path} baud={baud_rate}"), transport))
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
            open_hardware_transport(&options)
                .map(|(label, transport)| (label, Hardware(transport)))
                .map_err(|error| error.to_string())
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
