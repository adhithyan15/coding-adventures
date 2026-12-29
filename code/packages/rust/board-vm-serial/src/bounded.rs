//! Serial I/O that cannot outlive its timeout.
//!
//! # The bug this module exists for
//!
//! On Unix, the `serialport` crate opens the tty with `O_NONBLOCK` and then
//! clears the flag. Its `write` is:
//!
//! ```text
//!   poll(POLLOUT, timeout)     <- the timeout covers only this
//!   write(fd, buf)             <- blocking: waits until ALL of buf is taken
//! ```
//!
//! `POLLOUT` only promises that *some* room is free. If the buffer is larger
//! than that room and the far end stops reading (a hung board, a USB-CDC
//! device that answers every packet with NAK), the `write(2)` sleeps forever.
//! Think of a letterbox that says "I have space" when it can take one more
//! letter, and a postman who will not leave until all two hundred are inside.
//!
//! `flush` has the same shape: `tcdrain` waits for the output queue to empty,
//! however long that takes.
//!
//! # The fix
//!
//! 1. Put `O_NONBLOCK` back. A full queue now yields a short count or
//!    `EAGAIN` (`WouldBlock`) instead of sleeping.
//! 2. Do the waiting here, against a single deadline per operation.
//! 3. Replace `tcdrain` with "watch the output queue length until it is zero".
//!
//! | operation    | bound                                                    |
//! |--------------|----------------------------------------------------------|
//! | `read`       | returns data, or `TimedOut` after `timeout`              |
//! | `read_exact` | one `timeout` for the *whole* buffer                     |
//! | `write`      | returns a partial count, or `TimedOut` after `timeout`   |
//! | `write_all`  | one `timeout` for the *whole* buffer                     |
//! | `flush`      | `timeout` for the queue to drain                         |
//! | `set_break`  | `timeout` to drain, else an error and no break           |
//! | drop         | last handle only: drain (1 s to 5 s), then discard       |
//!
//! One deadline for the whole of `write_all` matters: a per-call timeout would
//! let a board that accepts one byte every `timeout - 1ms` hold a 64 KiB write
//! for hours.
//!
//! # Clones share one output queue
//!
//! `try_clone` makes a second handle on the *same* device, not a second queue.
//! Discarding output (`tcflush`, or `PurgeComm`, which also cancels writes in
//! flight) through any handle discards everybody's. So only the drop of the
//! last handle may drain and discard, and it waits at least
//! `DROP_DRAIN_FLOOR` however short that handle's own timeout is: a zero I/O
//! timeout means "do not wait for the board", not "throw away bytes that were
//! already reported as written".
//!
//! # What a send error means
//!
//! `TimedOut` on a send is not "nothing was delivered". A `write_all` that ran
//! out of time may have sent the front of a frame, and after a timed-out
//! `flush` the whole frame may still be queued and arrive later. Callers must
//! resynchronise before retrying:
//!
//! ```text
//!  1. clear(ClearBuffer::Output)   drop what has not left the host
//!  2. write a lone 00              ends the half frame in the board's decoder
//!  3. HELLO with a fresh nonce     discard everything until it is answered
//! ```
//!
//! None of this cancels what the board already received: it still carries
//! out those requests, and a program running in the background keeps running
//! (HELLO does not stop it; send STOP).
//!
//! # Linux caveat
//!
//! `close(2)` on a tty may itself wait up to the port's `closing_wait` (30 s by
//! default) whatever `O_NONBLOCK` says, and the `cdc-acm` driver may keep
//! transfers in flight after `tcflush`. Neither can be bounded from here.
//!
//! # Windows
//!
//! `serialport` sets `COMMTIMEOUTS` with `WriteTotalTimeoutMultiplier = 0` and
//! `WriteTotalTimeoutConstant = timeout`, so each `WriteFile` call is already
//! bounded and returns how much it took. Two gaps remain, both closed by the
//! same loop used on Unix: the standard `write_all` would grant a fresh
//! timeout to every partial write, and a constant of `0` (any timeout under a
//! millisecond) means *no timeout at all*, so the value handed to the driver
//! is never below 1 ms. `FlushFileBuffers` is unbounded and is not called.
//!
//! `try_clone` uses `DuplicateHandle`, so clones share one set of
//! `COMMTIMEOUTS`. If two clones do I/O at the same time, each sets the
//! timeouts before its own call, and one call can run under the other's value:
//! its bound stretches to the longer of the two.

use std::fmt;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serialport::{
    ClearBuffer, DataBits, FlowControl, Parity, SerialPort, SerialPortBuilder, StopBits,
};

/// How long to sleep between looks when the driver gives us nothing to wait on.
const RETRY_PAUSE: Duration = Duration::from_millis(1);

/// The smallest timeout ever handed to the driver. Zero means "forever" to the
/// Windows write timeout.
const MIN_DRIVER_TIMEOUT: Duration = Duration::from_millis(1);

/// The least time the last drop gives queued output to leave.
const DROP_DRAIN_FLOOR: Duration = Duration::from_millis(crate::DEFAULT_TIMEOUT_MS);

/// The most time the last drop waits, even if the port's timeout is
/// `Duration::MAX`.
const DROP_DRAIN_CAP: Duration = Duration::from_secs(5);

/// The payload of the `TimedOut` error returned by a `write_all` that ran out
/// of time, so a caller can tell how far it got.
///
/// ```
/// # use board_vm_serial::SerialWriteTimeout;
/// fn bytes_sent(error: &std::io::Error) -> Option<usize> {
///     let timeout = error.get_ref()?.downcast_ref::<SerialWriteTimeout>()?;
///     Some(timeout.written)
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SerialWriteTimeout {
    /// Bytes the driver accepted before the deadline. They may still be queued.
    pub written: usize,
    /// Bytes the caller asked to write.
    pub total: usize,
}

impl fmt::Display for SerialWriteTimeout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "serial write timed out after {} of {} bytes",
            self.written, self.total
        )
    }
}

impl std::error::Error for SerialWriteTimeout {}

/// The narrow view of a port that the deadline loops need. Keeping it small
/// lets tests inject a fake that stalls or misbehaves on demand.
trait TimedIo: Read + Write {
    /// Cap how long the next `read` or `write` may wait for readiness.
    fn set_wait(&mut self, wait: Duration) -> io::Result<()>;
    /// Bytes accepted by the driver but not yet sent.
    fn queued(&self) -> io::Result<u32>;
    /// Throw away everything queued, for every handle on the device.
    fn discard_output(&mut self) -> io::Result<()>;
    /// Start a break condition. May block while output is queued.
    fn start_break(&self) -> io::Result<()>;
}

impl TimedIo for Box<dyn SerialPort> {
    fn set_wait(&mut self, wait: Duration) -> io::Result<()> {
        Ok(self.set_timeout(wait.max(MIN_DRIVER_TIMEOUT))?)
    }

    fn queued(&self) -> io::Result<u32> {
        Ok(self.bytes_to_write()?)
    }

    fn discard_output(&mut self) -> io::Result<()> {
        Ok(self.clear(ClearBuffer::Output)?)
    }

    fn start_break(&self) -> io::Result<()> {
        Ok(self.set_break()?)
    }
}

/// A countdown. It measures elapsed time rather than computing an end instant,
/// so an enormous timeout such as `Duration::MAX` cannot overflow.
struct Deadline {
    started: Instant,
    timeout: Duration,
}

impl Deadline {
    fn after(timeout: Duration) -> Self {
        Self {
            started: Instant::now(),
            timeout,
        }
    }

    fn remaining(&self) -> Duration {
        self.timeout.saturating_sub(self.started.elapsed())
    }

    fn expired(&self) -> bool {
        self.remaining().is_zero()
    }
}

/// "Nothing happened yet" answers, which are worth another try.
fn is_retryable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
    )
}

fn timed_out(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, what)
}

/// Pause briefly after a fruitless attempt. A driver can report "writable" and
/// then accept nothing; without this the loop would spin a core.
fn pause(deadline: &Deadline) {
    std::thread::sleep(RETRY_PAUSE.min(deadline.remaining()));
}

/// Write at least one byte of `buf`, or fail once `deadline` passes. Always
/// makes one attempt, so a zero timeout means "take what fits right now".
fn write_some<P: TimedIo + ?Sized>(
    port: &mut P,
    buf: &[u8],
    deadline: &Deadline,
) -> io::Result<usize> {
    if buf.is_empty() {
        return Ok(0);
    }
    loop {
        port.set_wait(deadline.remaining())?;
        match port.write(buf) {
            Ok(0) => {}
            Ok(written) => return Ok(written),
            Err(error) if is_retryable(&error) => {}
            Err(error) => return Err(error),
        }
        if deadline.expired() {
            return Err(timed_out("serial write timed out"));
        }
        pause(deadline);
    }
}

fn write_all_within<P: TimedIo + ?Sized>(
    port: &mut P,
    buf: &[u8],
    timeout: Duration,
) -> io::Result<()> {
    let deadline = Deadline::after(timeout);
    let mut written = 0;
    while written < buf.len() {
        let out_of_time = || {
            io::Error::new(
                io::ErrorKind::TimedOut,
                SerialWriteTimeout {
                    written,
                    total: buf.len(),
                },
            )
        };
        // A far end that accepts a trickle keeps `write_some` succeeding, so
        // the deadline has to be checked between successes as well.
        if written > 0 && deadline.expired() {
            return Err(out_of_time());
        }
        match write_some(port, &buf[written..], &deadline) {
            Ok(count) => written += count,
            Err(error) if error.kind() == io::ErrorKind::TimedOut => return Err(out_of_time()),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Read at least one byte, or fail once `deadline` passes. Always makes one
/// attempt. `Ok(0)` is passed on: it means the other end has gone.
fn read_some<P: TimedIo + ?Sized>(
    port: &mut P,
    buf: &mut [u8],
    deadline: &Deadline,
) -> io::Result<usize> {
    loop {
        port.set_wait(deadline.remaining())?;
        match port.read(buf) {
            Err(error) if is_retryable(&error) => {}
            other => return other,
        }
        if deadline.expired() {
            return Err(timed_out("serial read timed out"));
        }
        pause(deadline);
    }
}

/// Fill `buf` under a single deadline. The standard `read_exact` calls `read`
/// repeatedly, which would give a board that trickles bytes a fresh timeout
/// for each one.
fn read_exact_within<P: TimedIo + ?Sized>(
    port: &mut P,
    buf: &mut [u8],
    timeout: Duration,
) -> io::Result<()> {
    let deadline = Deadline::after(timeout);
    let mut filled = 0;
    while filled < buf.len() {
        if filled > 0 && deadline.expired() {
            return Err(timed_out("serial read timed out"));
        }
        match read_some(port, &mut buf[filled..], &deadline)? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            count => filled += count,
        }
    }
    Ok(())
}

/// The bounded replacement for `tcdrain`.
fn drain_within<P: TimedIo + ?Sized>(port: &P, timeout: Duration) -> io::Result<()> {
    let deadline = Deadline::after(timeout);
    while port.queued()? > 0 {
        if deadline.expired() {
            return Err(timed_out("serial flush timed out"));
        }
        pause(&deadline);
    }
    Ok(())
}

/// A serial port whose every blocking operation is bounded by `timeout`.
///
/// It is itself a `SerialPort`, so callers keep the `Box<dyn SerialPort>` they
/// always had. The type parameter exists so that tests can drop one around a
/// scripted fake.
struct BoundedPort<P: TimedIo = Box<dyn SerialPort>> {
    inner: P,
    /// The caller's timeout. `inner`'s own timeout is scratch space that the
    /// deadline loops overwrite with whatever time is left.
    timeout: Duration,
    /// One reference per live handle on this device; see the module notes.
    handles: Arc<()>,
}

impl<P: TimedIo> BoundedPort<P> {
    fn new(inner: P, timeout: Duration) -> Self {
        Self {
            inner,
            timeout,
            handles: Arc::new(()),
        }
    }

    /// Another handle on the same device as `self`.
    fn sibling(&self, inner: P) -> Self {
        Self {
            inner,
            timeout: self.timeout,
            handles: Arc::clone(&self.handles),
        }
    }

    /// Linux waits, with no limit, for output to leave before it starts a
    /// break, so wait here (with a limit) and give up if it does not leave.
    fn break_within(&self) -> io::Result<()> {
        drain_within(&self.inner, self.timeout)?;
        self.inner.start_break()
    }
}

/// How long the last handle's drop waits for queued output.
fn drop_drain_time(timeout: Duration) -> Duration {
    timeout.clamp(DROP_DRAIN_FLOOR, DROP_DRAIN_CAP)
}

/// Open `builder`'s device as a bounded port.
pub(crate) fn open(
    builder: SerialPortBuilder,
    timeout: Duration,
) -> serialport::Result<Box<dyn SerialPort>> {
    Ok(Box::new(BoundedPort::new(open_inner(builder)?, timeout)))
}

#[cfg(unix)]
fn open_inner(builder: SerialPortBuilder) -> serialport::Result<Box<dyn SerialPort>> {
    use std::os::unix::io::AsRawFd;

    let port = builder.open_native()?;
    set_nonblocking(port.as_raw_fd())?;
    Ok(Box::new(port))
}

#[cfg(not(unix))]
fn open_inner(builder: SerialPortBuilder) -> serialport::Result<Box<dyn SerialPort>> {
    builder.open()
}

/// Turn `O_NONBLOCK` back on. The flag belongs to the open file description,
/// so clones made with `try_clone` (a `dup`) share it.
#[cfg(unix)]
fn set_nonblocking(fd: std::os::unix::io::RawFd) -> io::Result<()> {
    set_nonblocking_with(|command, argument| {
        // SAFETY: the two commands used below read and write only the status
        // flags of `fd`, which the caller's open port keeps alive. No
        // pointers; `F_GETFL` ignores the argument.
        unsafe { libc::fcntl(fd, command, argument) }
    })
}

/// The steps of [`set_nonblocking`], over an `fcntl` that is passed in, so
/// that each way it can fail is testable.
#[cfg(unix)]
fn set_nonblocking_with(
    mut fcntl: impl FnMut(libc::c_int, libc::c_int) -> libc::c_int,
) -> io::Result<()> {
    let flags = fcntl(libc::F_GETFL, 0);
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    if fcntl(libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

impl<P: TimedIo> Drop for BoundedPort<P> {
    /// Closing a tty can itself wait for queued output. The last handle gives
    /// the queue a while to empty, then throws it away so that `close` has as
    /// little as possible to wait for. Other handles touch nothing.
    fn drop(&mut self) {
        // `into_inner` answers `Some` to exactly one of the droppers, even if
        // several clones are dropped at the same moment on different threads.
        let mine = std::mem::replace(&mut self.handles, Arc::new(()));
        if Arc::into_inner(mine).is_none() {
            return;
        }
        if drain_within(&self.inner, drop_drain_time(self.timeout)).is_err() {
            // Best effort: the port is going away and there is nobody to tell.
            let _ = self.inner.discard_output();
        }
    }
}

impl<P: TimedIo> Read for BoundedPort<P> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        read_some(&mut self.inner, buf, &Deadline::after(self.timeout))
    }

    /// Overridden: one deadline for the whole buffer.
    fn read_exact(&mut self, buf: &mut [u8]) -> io::Result<()> {
        read_exact_within(&mut self.inner, buf, self.timeout)
    }
}

impl<P: TimedIo> Write for BoundedPort<P> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        write_some(&mut self.inner, buf, &Deadline::after(self.timeout))
    }

    /// Overridden: the standard one would restart the timeout on every
    /// partial write.
    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        write_all_within(&mut self.inner, buf, self.timeout)
    }

    /// Overridden for the same reason: the standard one calls `write_all`
    /// once per formatted fragment.
    fn write_fmt(&mut self, args: fmt::Arguments<'_>) -> io::Result<()> {
        let mut text = String::new();
        fmt::Write::write_fmt(&mut text, args).map_err(|_| io::Error::other("formatter error"))?;
        self.write_all(text.as_bytes())
    }

    fn flush(&mut self) -> io::Result<()> {
        drain_within(&self.inner, self.timeout)
    }
}

/// Everything that is not byte I/O passes straight through.
impl SerialPort for BoundedPort {
    fn name(&self) -> Option<String> {
        self.inner.name()
    }

    fn baud_rate(&self) -> serialport::Result<u32> {
        self.inner.baud_rate()
    }

    fn data_bits(&self) -> serialport::Result<DataBits> {
        self.inner.data_bits()
    }

    fn flow_control(&self) -> serialport::Result<FlowControl> {
        self.inner.flow_control()
    }

    fn parity(&self) -> serialport::Result<Parity> {
        self.inner.parity()
    }

    fn stop_bits(&self) -> serialport::Result<StopBits> {
        self.inner.stop_bits()
    }

    fn timeout(&self) -> Duration {
        self.timeout
    }

    fn set_baud_rate(&mut self, baud_rate: u32) -> serialport::Result<()> {
        self.inner.set_baud_rate(baud_rate)
    }

    fn set_data_bits(&mut self, data_bits: DataBits) -> serialport::Result<()> {
        self.inner.set_data_bits(data_bits)
    }

    fn set_flow_control(&mut self, flow_control: FlowControl) -> serialport::Result<()> {
        self.inner.set_flow_control(flow_control)
    }

    fn set_parity(&mut self, parity: Parity) -> serialport::Result<()> {
        self.inner.set_parity(parity)
    }

    fn set_stop_bits(&mut self, stop_bits: StopBits) -> serialport::Result<()> {
        self.inner.set_stop_bits(stop_bits)
    }

    fn set_timeout(&mut self, timeout: Duration) -> serialport::Result<()> {
        self.inner.set_timeout(timeout.max(MIN_DRIVER_TIMEOUT))?;
        self.timeout = timeout;
        Ok(())
    }

    fn write_request_to_send(&mut self, level: bool) -> serialport::Result<()> {
        self.inner.write_request_to_send(level)
    }

    fn write_data_terminal_ready(&mut self, level: bool) -> serialport::Result<()> {
        self.inner.write_data_terminal_ready(level)
    }

    fn read_clear_to_send(&mut self) -> serialport::Result<bool> {
        self.inner.read_clear_to_send()
    }

    fn read_data_set_ready(&mut self) -> serialport::Result<bool> {
        self.inner.read_data_set_ready()
    }

    fn read_ring_indicator(&mut self) -> serialport::Result<bool> {
        self.inner.read_ring_indicator()
    }

    fn read_carrier_detect(&mut self) -> serialport::Result<bool> {
        self.inner.read_carrier_detect()
    }

    fn bytes_to_read(&self) -> serialport::Result<u32> {
        self.inner.bytes_to_read()
    }

    fn bytes_to_write(&self) -> serialport::Result<u32> {
        self.inner.bytes_to_write()
    }

    fn clear(&self, buffer_to_clear: ClearBuffer) -> serialport::Result<()> {
        self.inner.clear(buffer_to_clear)
    }

    /// A clone must be bounded too, or it would be a way round the fix.
    fn try_clone(&self) -> serialport::Result<Box<dyn SerialPort>> {
        Ok(Box::new(self.sibling(self.inner.try_clone()?)))
    }

    /// Start a break once queued output has left, within the timeout.
    ///
    /// **Contract:** no other handle on this device (see `try_clone`) may
    /// write while this call is in progress. The check that the queue is
    /// empty and the start of the break are two separate steps, and nothing
    /// locks the other handles out between them. Bytes written in that gap
    /// make Linux wait, with no limit, for them to leave. One handle cannot
    /// race itself; only clones used from other threads can.
    fn set_break(&self) -> serialport::Result<()> {
        Ok(self.break_within()?)
    }

    fn clear_break(&self) -> serialport::Result<()> {
        self.inner.clear_break()
    }
}

#[cfg(test)]
mod tests;
