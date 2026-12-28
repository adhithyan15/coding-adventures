//! # The serial port: the one place this library touches a host device
//!
//! Everything else in this crate is pure computation on its arguments. These
//! five NIFs are the exception: they open a serial port by path and move
//! bytes through it, for `CodingAdventures.BoardVm.Transport.Serial`.
//!
//! They are deliberately thin. The port is opened the way the repository's
//! Rust host opens one (`board-vm-serial`: 8N1, no flow control, DTR
//! asserted); clearing the input, settling after the board's reset, deadlines,
//! framing and console filtering are all Elixir's business, where they can be
//! tested against a fake port.
//!
//! | NIF | answers |
//! |---|---|
//! | `serial_open(path, baud)` | `{:ok, port}` or `{:error, {kind, message}}` |
//! | `serial_clear_input(port)` | `:ok` or `{:error, reason}` |
//! | `serial_write(port, bytes, timeout_ms)` | `{:ok, written}` (may be short) |
//! | `serial_read(port, max, timeout_ms)` | `{:ok, bytes}` (empty on timeout) |
//! | `serial_close(port)` | `:ok`, also when already closed |
//!
//! All five run on **dirty I/O schedulers**: each one blocks in a system call
//! (or waits for a lock held by one that does). Timeouts are bounded, so no
//! call holds a scheduler thread for longer than the caller asked.
//!
//! A port is a BEAM resource. `serial_close` releases it at once; a resource
//! nobody holds any more is dropped by the garbage collector, which releases
//! it too.

use std::io::{ErrorKind, Read, Write};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use board_vm_serial::{
    BoardSerialTransport, ClearBuffer, SerialConfig, SerialPort, SerialTransportError,
};
use erl_nif_bridge::{unwrap_resource, wrap_resource, ErlNifEnv, ERL_NIF_TERM};

use crate::terms::*;

/// Longest path accepted: far past any real device name.
const MAX_PATH_BYTES: usize = 1024;
/// Highest baud rate accepted. Zero is allowed here (a pseudo-terminal has no
/// line speed, and macOS refuses one); the Elixir transport demands a real
/// rate.
const MAX_BAUD: i64 = 4_000_000;
/// Longest single wait, in milliseconds.
const MAX_TIMEOUT_MS: i64 = 60_000;
/// Largest single write: the NIF's bound on a wire frame.
const MAX_WRITE: usize = 70_000;
/// Largest single read.
const MAX_READ: i64 = 65_536;

/// An open port, or `None` once closed.
pub struct SerialResource(Mutex<Option<Box<dyn SerialPort>>>);

impl SerialResource {
    /// A poisoned lock only means a panic happened while it was held; an
    /// `Option<port>` has no half-updated state, and it must stay closable.
    fn lock(&self) -> MutexGuard<'_, Option<Box<dyn SerialPort>>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Release the port. Unsent output is discarded first: closing a tty
    /// otherwise waits for it to drain, which a board that has stopped
    /// reading can stretch into many seconds.
    fn close(&self) {
        if let Some(port) = self.lock().take() {
            let _ = port.clear(ClearBuffer::Output);
        }
    }
}

impl Drop for SerialResource {
    fn drop(&mut self) {
        self.close();
    }
}

fn kind_name(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::NotFound => "not_found",
        ErrorKind::PermissionDenied => "permission_denied",
        ErrorKind::BrokenPipe => "broken_pipe",
        ErrorKind::NotConnected => "not_connected",
        ErrorKind::UnexpectedEof => "eof",
        ErrorKind::InvalidInput => "invalid_input",
        _ => "io",
    }
}

unsafe fn io_error(env: ErlNifEnv, err: &std::io::Error) -> ERL_NIF_TERM {
    error(env, make_atom(env, kind_name(err.kind())))
}

unsafe fn open_error(env: ErlNifEnv, err: serialport::Error) -> ERL_NIF_TERM {
    let kind = match err.kind {
        serialport::ErrorKind::NoDevice => "no_device",
        serialport::ErrorKind::InvalidInput => "invalid_input",
        serialport::ErrorKind::Unknown => "unknown",
        serialport::ErrorKind::Io(kind) => kind_name(kind),
    };
    let message = make_binary(env, err.description.as_bytes());
    error(env, tagged(env, kind, message))
}

pub unsafe fn serial_open(
    env: ErlNifEnv,
    argv: &[ERL_NIF_TERM],
    rtype: *mut erl_nif_bridge::ErlNifResourceType,
) -> TermResult<ERL_NIF_TERM> {
    let path = get_binary(env, argv[0], MAX_PATH_BYTES)?;
    let path = std::str::from_utf8(path).map_err(|_| Badarg)?;
    if path.is_empty() || path.contains('\0') {
        return Err(Badarg);
    }
    let baud = get_int_in(env, argv[1], 0, MAX_BAUD)? as u32;
    if rtype.is_null() {
        return Ok(error(env, make_atom(env, "not_loaded")));
    }

    let config = SerialConfig::new(path).baud_rate(baud).dtr_on_open(true);
    Ok(
        match BoardSerialTransport::<Box<dyn SerialPort>, 1024>::open(&config) {
            Ok(transport) => {
                let port = transport.into_inner().into_inner();
                ok(
                    env,
                    wrap_resource(env, rtype, SerialResource(Mutex::new(Some(port)))),
                )
            }
            Err(SerialTransportError::Open(err) | SerialTransportError::Configure(err)) => {
                open_error(env, err)
            }
            Err(SerialTransportError::Stream(_)) => error(env, make_atom(env, "stream")),
        },
    )
}

unsafe fn serial_arg<'a>(
    env: ErlNifEnv,
    term: ERL_NIF_TERM,
    rtype: *mut erl_nif_bridge::ErlNifResourceType,
) -> TermResult<&'a SerialResource> {
    if rtype.is_null() {
        return Err(Badarg);
    }
    match unwrap_resource::<SerialResource>(env, term, rtype) {
        Some(ptr) => Ok(&*ptr),
        None => Err(Badarg),
    }
}

pub unsafe fn serial_clear_input(
    env: ErlNifEnv,
    argv: &[ERL_NIF_TERM],
    rtype: *mut erl_nif_bridge::ErlNifResourceType,
) -> TermResult<ERL_NIF_TERM> {
    let resource = serial_arg(env, argv[0], rtype)?;
    let guard = resource.lock();
    Ok(match guard.as_ref() {
        None => error(env, make_atom(env, "closed")),
        Some(port) => match port.clear(ClearBuffer::Input) {
            Ok(()) => make_atom(env, "ok"),
            Err(err) => open_error(env, err),
        },
    })
}

pub unsafe fn serial_write(
    env: ErlNifEnv,
    argv: &[ERL_NIF_TERM],
    rtype: *mut erl_nif_bridge::ErlNifResourceType,
) -> TermResult<ERL_NIF_TERM> {
    let resource = serial_arg(env, argv[0], rtype)?;
    let bytes = get_binary(env, argv[1], MAX_WRITE)?;
    let timeout = get_int_in(env, argv[2], 1, MAX_TIMEOUT_MS)? as u64;
    let mut guard = resource.lock();
    Ok(match guard.as_mut() {
        None => error(env, make_atom(env, "closed")),
        Some(port) => {
            if port.set_timeout(Duration::from_millis(timeout)).is_err() {
                return Ok(error(env, make_atom(env, "io")));
            }
            match port.write(bytes) {
                Ok(written) => ok(env, make_int(env, written as i64)),
                Err(err) if retryable(&err) => ok(env, make_int(env, 0)),
                Err(err) => io_error(env, &err),
            }
        }
    })
}

/// A wait that ran out, or a signal: nothing is wrong with the port.
fn retryable(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock
    )
}

pub unsafe fn serial_read(
    env: ErlNifEnv,
    argv: &[ERL_NIF_TERM],
    rtype: *mut erl_nif_bridge::ErlNifResourceType,
) -> TermResult<ERL_NIF_TERM> {
    let resource = serial_arg(env, argv[0], rtype)?;
    let max = get_int_in(env, argv[1], 1, MAX_READ)? as usize;
    let timeout = get_int_in(env, argv[2], 0, MAX_TIMEOUT_MS)? as u64;
    let mut guard = resource.lock();
    Ok(match guard.as_mut() {
        None => error(env, make_atom(env, "closed")),
        Some(port) => {
            if port.set_timeout(Duration::from_millis(timeout)).is_err() {
                return Ok(error(env, make_atom(env, "io")));
            }
            let mut buf = vec![0u8; max];
            match port.read(&mut buf) {
                // A ready descriptor with nothing to read is end of file:
                // the device has gone.
                Ok(0) => error(env, make_atom(env, "closed")),
                Ok(n) => ok(env, make_binary(env, &buf[..n])),
                Err(err) if retryable(&err) => ok(env, make_binary(env, &[])),
                Err(err) => io_error(env, &err),
            }
        }
    })
}

pub unsafe fn serial_close(
    env: ErlNifEnv,
    argv: &[ERL_NIF_TERM],
    rtype: *mut erl_nif_bridge::ErlNifResourceType,
) -> TermResult<ERL_NIF_TERM> {
    serial_arg(env, argv[0], rtype)?.close();
    Ok(make_atom(env, "ok"))
}
