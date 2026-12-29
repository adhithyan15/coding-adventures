//! # The serial port: the one place this library touches a host device
//!
//! Everything else in this crate is pure computation on its arguments. These
//! five NIFs are the exception: they open a serial port by path and move
//! bytes through it, for `CodingAdventures.BoardVm.Transport.Serial`.
//!
//! They are deliberately thin. The port is opened with the settings of the
//! repository's Rust host (`board-vm-serial`'s `SerialConfig`: 8N1, no flow
//! control, DTR asserted); clearing the input, settling after the board's
//! reset, deadlines, framing and console filtering are all Elixir's
//! business, where they can be tested against a fake port.
//!
//! | NIF | answers |
//! |---|---|
//! | `serial_open(path, baud)` | `{:ok, port}` or `{:error, {kind, message}}` |
//! | `serial_clear_input(port)` | `:ok` or `{:error, reason}` |
//! | `serial_write(port, bytes, timeout_ms)` | `{:ok, written}` (may be short) |
//! | `serial_read(port, max, timeout_ms)` | `{:ok, bytes}` (empty on timeout) |
//! | `serial_close(port)` | `:ok`, also when already closed |
//!
//! A panic in any of them is `{:error, :native_panic}` (the net in `lib.rs`),
//! and the port it was working on is closed first: it may be half changed, so
//! it reads as closed from then on.
//!
//! All five run on **dirty I/O schedulers**, and none waits longer than the
//! timeout it was given:
//!
//! * A **read** polls for at most the timeout, then takes what is there.
//! * A **write** polls for at most the timeout, then writes what fits. On
//!   Unix this needs the descriptor to be non-blocking: `serialport` clears
//!   `O_NONBLOCK` after opening, and a blocking `write(2)` of a large buffer
//!   waits until *all* of it is taken, for ever if the board has stopped
//!   reading. `open_port` sets the flag again, so a full queue gives a short
//!   count instead. On Windows the driver enforces the timeout itself
//!   (`serialport` sets `COMMTIMEOUTS.WriteTotalTimeoutConstant`).
//! * A port already in use by another process answers `:busy` to read, write
//!   and clear at once, rather than parking a scheduler thread on its lock.
//!   `serial_close` does wait for the call in progress, which that call's own
//!   timeout bounds.
//!
//! A port is a BEAM resource. `serial_close` releases it at once: the Elixir
//! transport has waited for the line to go quiet first. A resource nobody
//! closed is dropped by the garbage collector; closing a USB serial adapter
//! while input is arriving can break its driver for the next open, so the
//! drop hands the port to a short-lived thread that reads and discards until
//! `QUIET`, for at most `QUIET_LIMIT`, and then closes it. (A dtor runs on a
//! normal scheduler and must not wait.)

use std::io::{ErrorKind, Read, Write};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use board_vm_serial::{ClearBuffer, SerialConfig, SerialPort};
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

/// A line with nothing on it for this long is quiet.
const QUIET: Duration = Duration::from_millis(50);
/// Longest a dropped port is drained before it is closed anyway.
const QUIET_LIMIT: Duration = Duration::from_millis(1_000);

/// Close a port nobody closed, once its line is quiet.
fn drain_and_close(mut port: Box<dyn SerialPort>) {
    let start = Instant::now();
    let mut last_byte = start;
    let mut buffer = [0u8; 256];
    if port.set_timeout(Duration::from_millis(10)).is_ok() {
        while start.elapsed() < QUIET_LIMIT {
            match port.read(&mut buffer) {
                Ok(0) => break,
                Ok(_) => last_byte = Instant::now(),
                Err(err) if retryable(&err) => {
                    if last_byte.elapsed() >= QUIET {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    }
    let _ = port.clear(ClearBuffer::Output);
}

/// An open port, or `None` once closed.
pub struct SerialResource(Mutex<Option<Box<dyn SerialPort>>>);

impl SerialResource {
    /// The port for one I/O call, or `None` when another call holds it: a
    /// handle shared between processes must not queue dirty threads.
    fn try_lock(&self) -> Option<MutexGuard<'_, Option<Box<dyn SerialPort>>>> {
        match self.0.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// A poisoned lock only means a panic happened while it was held; an
    /// `Option<port>` has no half-updated state, and it must stay closable.
    fn lock(&self) -> MutexGuard<'_, Option<Box<dyn SerialPort>>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Release the port, discarding unsent output first. A panic on the way
    /// still closes it, and the same way.
    fn close(&self) {
        closing_on_panic(&mut self.lock(), |slot| {
            if slot.is_some() {
                probe::trip("serial_close");
            }
            if let Some(port) = slot.take() {
                discard_and_close(port);
            }
        });
    }
}

/// Throw away unsent output, then close. Closing a tty otherwise waits for
/// the output to drain, which a board that has stopped reading can stretch
/// into many seconds, on a scheduler thread.
fn discard_and_close(port: Box<dyn SerialPort>) {
    let _ = port.clear(ClearBuffer::Output);
}

/// Run `work` on an open port's slot, closing the port if it panics: its
/// unsent output is discarded, as for any close that cannot wait. The caller
/// holds the lock, so no other process sees the port in between. The panic
/// carries on to the net, which answers `{:error, :native_panic}`.
fn closing_on_panic<R>(
    slot: &mut Option<Box<dyn SerialPort>>,
    work: impl FnOnce(&mut Option<Box<dyn SerialPort>>) -> R,
) -> R {
    match catch_unwind(AssertUnwindSafe(|| work(slot))) {
        Ok(result) => result,
        Err(panic) => {
            // Closing a half-changed port may panic too (it is then dropped
            // while unwinding, so still closed); the first panic is what is
            // reported.
            if let Some(port) = slot.take() {
                let closing = catch_unwind(AssertUnwindSafe(|| discard_and_close(port)));
                if let Err(second) = closing {
                    // Forgotten: its own `Drop` could panic too.
                    std::mem::forget(second);
                }
            }
            resume_unwind(panic)
        }
    }
}

/// A deliberate panic at a named NIF, so the tests can show the net. Without
/// the `panic-probe` feature it does nothing and nothing can arm it.
pub mod probe {
    #[cfg(feature = "panic-probe")]
    static ARMED: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());

    /// Make the next [`trip`] of `entry` panic. True if a panic armed before
    /// was still waiting: how a test learns that a destructor, which answers
    /// to no one, has tripped its own.
    #[cfg(feature = "panic-probe")]
    pub fn arm(entry: &[u8]) -> bool {
        let mut armed = ARMED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        !std::mem::replace(&mut *armed, entry.to_vec()).is_empty()
    }

    #[inline]
    pub fn trip(entry: &str) {
        #[cfg(feature = "panic-probe")]
        {
            let mut armed = ARMED
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if armed.as_slice() == entry.as_bytes() {
                armed.clear();
                drop(armed);
                panic!("panic probe at {entry}");
            }
        }
        #[cfg(not(feature = "panic-probe"))]
        let _ = entry;
    }
}

impl Drop for SerialResource {
    fn drop(&mut self) {
        if let Some(port) = self.lock().take() {
            // If no thread can be had, the closure is dropped, and the port
            // with it: closed at once.
            let _ = std::thread::Builder::new()
                .name("board-vm-serial-close".into())
                .spawn(move || drain_and_close(port));
        }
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
    Ok(match open_port(&config) {
        Ok(port) => {
            // A panic here drops the port, which closes it. Nothing has
            // been written to it, so there is no output to wait for.
            probe::trip("serial_open");
            ok(
                env,
                wrap_resource(env, rtype, SerialResource(Mutex::new(Some(port)))),
            )
        }
        Err(err) => open_error(env, err),
    })
}

fn builder(config: &SerialConfig) -> serialport::SerialPortBuilder {
    let builder = serialport::new(&config.path, config.baud_rate)
        .timeout(config.timeout)
        .data_bits(config.data_bits)
        .flow_control(config.flow_control)
        .parity(config.parity)
        .stop_bits(config.stop_bits);
    match config.dtr_on_open {
        Some(dtr) => builder.dtr_on_open(dtr),
        None => builder,
    }
}

/// Open, then make the descriptor non-blocking again (see the module docs).
/// This needs the concrete `TTYPort`, which `board-vm-serial` boxes away, so
/// the port is built here from its `SerialConfig`.
#[cfg(unix)]
fn open_port(config: &SerialConfig) -> serialport::Result<Box<dyn SerialPort>> {
    use std::os::unix::io::AsRawFd;

    let port = builder(config).open_native()?;
    let fd = port.as_raw_fd();
    // SAFETY: `fd` is the open descriptor `port` owns; F_GETFL and F_SETFL
    // read and write its status flags and nothing else.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(Box::new(port))
}

#[cfg(not(unix))]
fn open_port(config: &SerialConfig) -> serialport::Result<Box<dyn SerialPort>> {
    builder(config).open()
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
    let Some(mut guard) = resource.try_lock() else {
        return Ok(error(env, make_atom(env, "busy")));
    };
    Ok(closing_on_panic(&mut guard, |slot| match slot.as_ref() {
        None => error(env, make_atom(env, "closed")),
        Some(port) => {
            probe::trip("serial_clear_input");
            match port.clear(ClearBuffer::Input) {
                Ok(()) => make_atom(env, "ok"),
                Err(err) => open_error(env, err),
            }
        }
    }))
}

pub unsafe fn serial_write(
    env: ErlNifEnv,
    argv: &[ERL_NIF_TERM],
    rtype: *mut erl_nif_bridge::ErlNifResourceType,
) -> TermResult<ERL_NIF_TERM> {
    let resource = serial_arg(env, argv[0], rtype)?;
    let bytes = get_binary(env, argv[1], MAX_WRITE)?;
    let timeout = get_int_in(env, argv[2], 1, MAX_TIMEOUT_MS)? as u64;
    let Some(mut guard) = resource.try_lock() else {
        return Ok(error(env, make_atom(env, "busy")));
    };
    Ok(closing_on_panic(&mut guard, |slot| match slot.as_mut() {
        None => error(env, make_atom(env, "closed")),
        Some(port) => {
            probe::trip("serial_write");
            if port.set_timeout(Duration::from_millis(timeout)).is_err() {
                return error(env, make_atom(env, "io"));
            }
            match port.write(bytes) {
                Ok(written) => ok(env, make_int(env, written as i64)),
                Err(err) if retryable(&err) => ok(env, make_int(env, 0)),
                Err(err) => io_error(env, &err),
            }
        }
    }))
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
    let Some(mut guard) = resource.try_lock() else {
        return Ok(error(env, make_atom(env, "busy")));
    };
    Ok(closing_on_panic(&mut guard, |slot| match slot.as_mut() {
        None => error(env, make_atom(env, "closed")),
        Some(port) => {
            probe::trip("serial_read");
            if port.set_timeout(Duration::from_millis(timeout)).is_err() {
                return error(env, make_atom(env, "io"));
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
    }))
}

pub unsafe fn serial_close(
    env: ErlNifEnv,
    argv: &[ERL_NIF_TERM],
    rtype: *mut erl_nif_bridge::ErlNifResourceType,
) -> TermResult<ERL_NIF_TERM> {
    serial_arg(env, argv[0], rtype)?.close();
    Ok(make_atom(env, "ok"))
}

#[cfg(test)]
mod tests {
    //! The closes that must not wait, on a port that only takes notes.

    use super::*;
    use board_vm_serial::{DataBits, FlowControl, Parity};
    use serialport::StopBits;
    use std::io;
    use std::sync::Arc;

    type Log = Arc<Mutex<Vec<String>>>;

    struct FakePort {
        log: Log,
        clear_panics: bool,
    }

    impl Drop for FakePort {
        fn drop(&mut self) {
            self.log.lock().unwrap().push("closed".to_owned());
        }
    }

    impl Read for FakePort {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
    }

    impl Write for FakePort {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            Ok(bytes.len())
        }
        /// A real tty's flush waits for the output to drain.
        fn flush(&mut self) -> io::Result<()> {
            self.log.lock().unwrap().push("waited".to_owned());
            Ok(())
        }
    }

    impl SerialPort for FakePort {
        fn clear(&self, buffer: ClearBuffer) -> serialport::Result<()> {
            self.log.lock().unwrap().push(format!("cleared {buffer:?}"));
            assert!(!self.clear_panics, "clear fails");
            Ok(())
        }
        fn name(&self) -> Option<String> {
            None
        }
        fn baud_rate(&self) -> serialport::Result<u32> {
            Ok(0)
        }
        fn data_bits(&self) -> serialport::Result<DataBits> {
            Ok(DataBits::Eight)
        }
        fn flow_control(&self) -> serialport::Result<FlowControl> {
            Ok(FlowControl::None)
        }
        fn parity(&self) -> serialport::Result<Parity> {
            Ok(Parity::None)
        }
        fn stop_bits(&self) -> serialport::Result<StopBits> {
            Ok(StopBits::One)
        }
        fn timeout(&self) -> Duration {
            Duration::ZERO
        }
        fn set_baud_rate(&mut self, _: u32) -> serialport::Result<()> {
            Ok(())
        }
        fn set_data_bits(&mut self, _: DataBits) -> serialport::Result<()> {
            Ok(())
        }
        fn set_flow_control(&mut self, _: FlowControl) -> serialport::Result<()> {
            Ok(())
        }
        fn set_parity(&mut self, _: Parity) -> serialport::Result<()> {
            Ok(())
        }
        fn set_stop_bits(&mut self, _: StopBits) -> serialport::Result<()> {
            Ok(())
        }
        fn set_timeout(&mut self, _: Duration) -> serialport::Result<()> {
            Ok(())
        }
        fn write_request_to_send(&mut self, _: bool) -> serialport::Result<()> {
            Ok(())
        }
        fn write_data_terminal_ready(&mut self, _: bool) -> serialport::Result<()> {
            Ok(())
        }
        fn read_clear_to_send(&mut self) -> serialport::Result<bool> {
            Ok(true)
        }
        fn read_data_set_ready(&mut self) -> serialport::Result<bool> {
            Ok(true)
        }
        fn read_ring_indicator(&mut self) -> serialport::Result<bool> {
            Ok(false)
        }
        fn read_carrier_detect(&mut self) -> serialport::Result<bool> {
            Ok(false)
        }
        fn bytes_to_read(&self) -> serialport::Result<u32> {
            Ok(0)
        }
        fn bytes_to_write(&self) -> serialport::Result<u32> {
            Ok(1)
        }
        fn try_clone(&self) -> serialport::Result<Box<dyn SerialPort>> {
            Err(serialport::Error::new(
                serialport::ErrorKind::Unknown,
                "no clone",
            ))
        }
        fn set_break(&self) -> serialport::Result<()> {
            Ok(())
        }
        fn clear_break(&self) -> serialport::Result<()> {
            Ok(())
        }
    }

    /// `probe` is one global, and every `close` trips it: the tests that
    /// close a resource take turns.
    static CLOSING: Mutex<()> = Mutex::new(());

    fn fake(clear_panics: bool) -> (Box<dyn SerialPort>, Log) {
        let log = Log::default();
        let port = FakePort {
            log: Arc::clone(&log),
            clear_panics,
        };
        (Box::new(port), log)
    }

    fn panic_text(panic: Box<dyn std::any::Any + Send>) -> &'static str {
        panic
            .downcast_ref::<&str>()
            .copied()
            .unwrap_or("another panic")
    }

    #[test]
    fn a_panic_path_close_discards_output_before_the_port_goes() {
        let (port, log) = fake(false);
        let mut slot = Some(port);
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            closing_on_panic(&mut slot, |_| -> () { panic!("the work fails") })
        }));
        assert_eq!(panic_text(outcome.unwrap_err()), "the work fails");
        assert!(slot.is_none());
        assert_eq!(*log.lock().unwrap(), ["cleared Output", "closed"]);
    }

    #[test]
    fn a_clear_that_panics_still_closes_and_the_first_panic_is_reported() {
        let (port, log) = fake(true);
        let mut slot = Some(port);
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            closing_on_panic(&mut slot, |_| -> () { panic!("the work fails") })
        }));
        assert_eq!(panic_text(outcome.unwrap_err()), "the work fails");
        assert!(slot.is_none());
        assert_eq!(*log.lock().unwrap(), ["cleared Output", "closed"]);
    }

    #[test]
    fn work_that_succeeds_keeps_the_port() {
        let (port, log) = fake(false);
        let mut slot = Some(port);
        assert_eq!(closing_on_panic(&mut slot, |_| 7), 7);
        assert!(slot.is_some());
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn close_discards_output_and_may_be_called_twice() {
        let _turn = CLOSING
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (port, log) = fake(false);
        let resource = SerialResource(Mutex::new(Some(port)));
        resource.close();
        resource.close();
        assert_eq!(*log.lock().unwrap(), ["cleared Output", "closed"]);
    }

    #[cfg(feature = "panic-probe")]
    #[test]
    fn a_close_that_panics_discards_output_and_closes_all_the_same() {
        let _turn = CLOSING
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (port, log) = fake(false);
        let resource = SerialResource(Mutex::new(Some(port)));
        probe::arm(b"serial_close");
        let outcome = catch_unwind(AssertUnwindSafe(|| resource.close()));
        assert!(outcome.is_err());
        assert!(resource.lock().is_none());
        assert_eq!(*log.lock().unwrap(), ["cleared Output", "closed"]);
    }
}
