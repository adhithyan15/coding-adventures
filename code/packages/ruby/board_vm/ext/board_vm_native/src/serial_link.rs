//! The serial transport: `board_vm_session::link`, wrapped for Ruby.
//!
//! No serial behaviour is written here. Start-up synchronisation, the console
//! filter, the exchange deadline and the quiet close are the Rust library's
//! (BVM04h 2.3). This file converts values, and lets other Ruby threads run
//! while the board is being waited for.
//!
//! ```text
//!  Ruby value -> Rust value   (holding Ruby's global lock)
//!  talk to the board          (lock released: without_gvl)
//!  Rust value -> Ruby value   (lock held again; errors raised last)
//! ```
//!
//! ## Raising without leaking
//!
//! `rb_raise` is a `longjmp`, so nothing here raises: every method returns
//! `Result<VALUE, Stop>`, and `net` raises once everything is dropped.
//!
//! ## Panics
//!
//! A panic that unwinds into the C ABI aborts the process. Every method is
//! netted where it is defined (`net`), and work on a link also inside
//! [`board_vm_session::shared`]: the panic is raised as
//! `RuntimeError("native_panic: ...")`, and the link it was working on is
//! thrown away, so that it reads as closed.

use std::ffi::{c_int, c_void};
use std::time::Duration;

use board_vm_session::assembly::assemble_declaring;
use board_vm_session::link::{OsSerialLink, SerialOptions, WireLink};
use board_vm_session::shared::{contain, probe, Held, Shared};
use ruby_bridge::VALUE;

use crate::net::{arg_error, bytes, runtime_error, string, text, Stop};
use crate::{rb_nonnegative_integer, rb_u32};

extern "C" {
    fn rb_thread_call_without_gvl(
        func: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
        data: *mut c_void,
        unblock: *const c_void,
        unblock_data: *mut c_void,
    ) -> *mut c_void;
    fn rb_protect(
        func: unsafe extern "C" fn(VALUE) -> VALUE,
        data: VALUE,
        state: *mut c_int,
    ) -> VALUE;
}

/// Run `work` with Ruby's global lock released. `work` must not touch Ruby.
///
/// There is no unblock function, so an interrupt is served only when `work`
/// ends. It does end: a request's send is bounded by the exchange timeout and
/// its answer by the exchange deadline (the timeout plus the time 64 KiB of
/// console text takes on the line); a quiet close waits at most 1 s for quiet
/// and, if output is still queued, at most 5 s for it to leave; opening adds
/// the settle time and the start-up HELLOs. (On Linux the kernel's own
/// `close` can additionally wait for the port's `closing_wait`.)
///
/// Ruby raises pending interrupts on the way out of the wait; `rb_protect`
/// catches that jump so the caller can drop its values first.
pub(crate) fn without_gvl<T>(work: impl FnOnce() -> T) -> Result<T, Stop> {
    struct Job<F, T> {
        work: Option<F>,
        result: Option<std::thread::Result<T>>,
    }
    unsafe extern "C" fn run<F: FnOnce() -> T, T>(data: *mut c_void) -> *mut c_void {
        let job = &mut *data.cast::<Job<F, T>>();
        // A panic must not unwind into Ruby's C frames. Keep it, and let it
        // go on once they have been left (below), to the method's net.
        job.result = job.work.take().map(|work| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                probe::trip("without_gvl");
                let result = work();
                probe::trip("after_without_gvl");
                result
            }))
        });
        std::ptr::null_mut()
    }
    unsafe extern "C" fn released<F: FnOnce() -> T, T>(data: VALUE) -> VALUE {
        rb_thread_call_without_gvl(
            run::<F, T>,
            data as *mut c_void,
            std::ptr::null(),
            std::ptr::null_mut(),
        );
        0
    }
    fn call<F: FnOnce() -> T, T>(work: F) -> Result<T, Stop> {
        let mut job = Job {
            work: Some(work),
            result: None,
        };
        let mut state = 0;
        // SAFETY: `job` outlives the call, which runs `run` at most once on
        // this thread before returning.
        unsafe {
            rb_protect(
                released::<F, T>,
                (&mut job as *mut Job<F, T>) as VALUE,
                &mut state,
            );
        }
        match job.result {
            // An interrupt wins: the caller resumes it.
            Some(Ok(result)) if state == 0 => Ok(result),
            Some(Err(panic)) if state == 0 => std::panic::resume_unwind(panic),
            Some(Err(panic)) => {
                unraised(panic);
                Err(Stop::Jump(state))
            }
            _ => Err(Stop::Jump(state)),
        }
    }
    call(work)
}

/// A panic that cannot be raised, because an interrupt is being served
/// instead. It is said on standard error, escaped and cut short, so that it
/// is not lost in the interrupt. (Raising a Ruby warning here could itself
/// jump.)
fn unraised(panic: Box<dyn std::any::Any + Send>) {
    use std::io::Write;

    let why =
        contain("", || board_vm_session::shared::panic_text(panic.as_ref())).unwrap_or_default();
    // Forgotten: its own `Drop` could panic too.
    std::mem::forget(panic);
    // A closed standard error is not a reason to panic again.
    let _ = writeln!(
        std::io::stderr(),
        "board-vm: native_panic while an interrupt was served, not raised: {why}"
    );
}

/// The Rust data behind one `Native::SerialLink`.
pub(crate) struct Handle {
    link: Shared<WireLink<OsSerialLink>>,
}

impl Handle {
    /// Run `work` on the open link with the global lock released, as the
    /// entry point `name`. The handle's own lock is taken only after that, so
    /// two threads cannot deadlock.
    fn with_link<T>(
        &self,
        name: &str,
        work: impl FnOnce(&mut WireLink<OsSerialLink>) -> Result<T, String>,
    ) -> Result<T, Stop> {
        without_gvl(|| {
            self.link.with(|link| {
                probe::trip(name);
                work(link)
            })
        })?
        .map_err(|message| runtime_error(&message))
    }
}

/// The collector runs this with the global lock held, so it must not wait for
/// the line to go quiet: unsent output is thrown away and the port closed at
/// once. Call `close` for a quiet close.
impl Drop for Handle {
    fn drop(&mut self) {
        if let Some(mut link) = self.link.take() {
            // The finaliser is a C entry point too.
            let _ = contain(WireLink::<OsSerialLink>::PANICKED, || link.close_now());
        }
    }
}

unsafe fn link_alloc(klass: VALUE) -> VALUE {
    ruby_bridge::wrap_data(
        klass,
        Handle {
            link: Shared::default(),
        },
    )
}

fn handle<'a>(value: VALUE) -> &'a Handle {
    // SAFETY: the methods below are defined only on the class whose
    // allocator wraps a `Handle`.
    unsafe { ruby_bridge::unwrap_data::<Handle>(value) }
}

fn timeout(value: VALUE) -> Result<Duration, Stop> {
    rb_nonnegative_integer(value, "timeout_ms").map(Duration::from_millis)
}

/// `open(path, baud_rate, timeout_ms, console_prefix, settle_ms, pty)`:
/// open the port and bring it into step.
fn link_open(
    self_val: VALUE,
    path: VALUE,
    baud_rate: VALUE,
    timeout_ms: VALUE,
    prefix: VALUE,
    settle_ms: VALUE,
    pseudo_terminal: VALUE,
) -> Result<VALUE, Stop> {
    let baud_rate = rb_u32(baud_rate, "baud_rate")?;
    let timeout = timeout(timeout_ms)?;
    let settle = Duration::from_millis(rb_nonnegative_integer(settle_ms, "settle_ms")?);
    let (path, prefix) = (string(path, true)?, string(prefix, true)?);
    let link = handle(self_val);

    let mut options = SerialOptions::new(text(path, "path must be UTF-8")?);
    options.console_prefix = text(prefix, "console_prefix must be UTF-8")?;
    options.baud_rate = baud_rate;
    options.timeout = timeout;
    options.settle = settle;
    options.pseudo_terminal = pseudo_terminal == ruby_bridge::true_value();
    without_gvl(move || {
        link.link.replace_with(|| {
            let mut opened = WireLink::serial(options).map_err(|error| error.to_string())?;
            opened.open().map_err(|error| error.to_string())?;
            probe::trip("open");
            Ok(opened)
        })
    })?
    .map_err(|message| runtime_error(&message))?;
    Ok(ruby_bridge::nil_value())
}

/// `transact(request_frame, timeout_ms)`: the response frame.
fn link_transact(self_val: VALUE, frame: VALUE, timeout_ms: VALUE) -> Result<VALUE, Stop> {
    let timeout = timeout(timeout_ms)?;
    let frame = string(frame, false)?;
    let link = handle(self_val);

    let wire = bytes(frame, "the frame cannot be read")?;
    let response = link.with_link("transact", |link| {
        link.exchange(&wire, Some(timeout))
            .map_err(|error| error.to_string())
    })?;
    Ok(ruby_bridge::bytes_to_rb(&response))
}

/// `ping(timeout_ms)`: true once the board has answered.
fn link_ping(self_val: VALUE, timeout_ms: VALUE) -> Result<VALUE, Stop> {
    let timeout = timeout(timeout_ms)?;
    handle(self_val)
        .with_link("ping", |link| {
            link.ping(Some(timeout)).map_err(|error| error.to_string())
        })
        .map(|()| ruby_bridge::true_value())
}

/// `open?`: whether the port is open now (a failure closes it).
fn link_is_open(self_val: VALUE) -> Result<VALUE, Stop> {
    let link = handle(self_val);

    let open = without_gvl(|| {
        link.link.inspect(|link| {
            probe::trip("is_open");
            link.is_open()
        })
    })?
    .map_err(|message| runtime_error(&message))?;
    Ok(ruby_bridge::bool_to_rb(open.unwrap_or(false)))
}

/// `close`: close the port once the line is quiet.
fn link_close(self_val: VALUE) -> Result<VALUE, Stop> {
    let link = handle(self_val);

    without_gvl(|| {
        link.link.close_with(|link| {
            probe::trip("close");
            drop(link);
        })
    })?
    .map_err(|message| runtime_error(&message))?;
    Ok(ruby_bridge::nil_value())
}

/// `Native.assemble(words, max_stack)`: a module from assembly words
/// separated by spaces; `max_stack` 0 declares what the program needs.
fn native_assemble(_module: VALUE, words: VALUE, max_stack: VALUE) -> Result<VALUE, Stop> {
    let max_stack = rb_nonnegative_integer(max_stack, "max_stack")?;
    let words = string(words, true)?;

    let words = text(words, "words must be UTF-8")?;
    let stack = match max_stack {
        0 => None,
        value => Some(u8::try_from(value).map_err(|_| arg_error("max_stack must fit in u8"))?),
    };
    let module = contain("native_panic: the assembler failed", || {
        probe::trip("assemble");
        assemble_declaring(&words.split_whitespace().collect::<Vec<_>>(), stack)
            .map_err(|failure| failure.render(&[]))
    })
    .and_then(|module| module)
    .map_err(|message| runtime_error(&message))?;
    Ok(ruby_bridge::bytes_to_rb(&module))
}

/// `Native.serial_panic_arm(name)`: make the next probe of `name` panic, so the
/// tests can prove the nets: `open`, `transact`, `ping`, `is_open`, `close`
/// and `assemble` inside the serial work, `without_gvl`, or a method's label
/// (`Session#hello_wire`, the outer net). Built only for tests (the
/// `panic-probe` feature).
#[cfg(feature = "panic-probe")]
fn native_serial_panic_arm(_module: VALUE, entry: VALUE) -> Result<VALUE, Stop> {
    let entry = string(entry, false)?;
    text(entry, "entry must be UTF-8").map(|entry| {
        probe::arm(&entry);
        ruby_bridge::nil_value()
    })
}

pub(crate) fn define(native: VALUE) {
    #[cfg(feature = "panic-probe")]
    module_function!(native, "serial_panic_arm", native_serial_panic_arm, (entry));
    let class = ruby_bridge::define_class_under(native, "SerialLink", ruby_bridge::object_class());
    allocator!(class, "SerialLink", link_alloc);
    method!(
        class,
        "SerialLink",
        "open",
        link_open,
        (
            path,
            baud_rate,
            timeout_ms,
            prefix,
            settle_ms,
            pseudo_terminal
        )
    );
    method!(
        class,
        "SerialLink",
        "transact",
        link_transact,
        (frame, timeout_ms)
    );
    method!(class, "SerialLink", "ping", link_ping, (timeout_ms));
    method!(class, "SerialLink", "open?", link_is_open, ());
    method!(class, "SerialLink", "close", link_close, ());
    module_function!(native, "assemble", native_assemble, (words, max_stack));
}
