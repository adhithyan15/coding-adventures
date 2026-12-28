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

use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use board_vm_session::assembly::assemble_declaring;
use board_vm_session::link::{OsSerialLink, SerialOptions, WireLink};
use ruby_bridge::VALUE;

use crate::{rb_nonnegative_integer, rb_u32};

extern "C" {
    fn rb_thread_call_without_gvl(
        func: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
        data: *mut c_void,
        unblock: *const c_void,
        unblock_data: *mut c_void,
    ) -> *mut c_void;
}

/// Run `work` with Ruby's global lock released. `work` must not touch Ruby.
///
/// There is no unblock function: every wait in the link is bounded by the
/// exchange deadline, so an interrupt is served when that wait ends.
fn without_gvl<T>(work: impl FnOnce() -> T) -> T {
    struct Job<F, T> {
        work: Option<F>,
        result: Option<T>,
    }
    unsafe extern "C" fn run<F: FnOnce() -> T, T>(data: *mut c_void) -> *mut c_void {
        let job = &mut *data.cast::<Job<F, T>>();
        job.result = job.work.take().map(|work| work());
        std::ptr::null_mut()
    }
    fn call<F: FnOnce() -> T, T>(work: F) -> T {
        let mut job = Job {
            work: Some(work),
            result: None,
        };
        // SAFETY: `job` outlives the call, which runs `run` exactly once on
        // this thread before returning.
        unsafe {
            rb_thread_call_without_gvl(
                run::<F, T>,
                (&mut job as *mut Job<F, T>).cast(),
                std::ptr::null(),
                std::ptr::null_mut(),
            );
        }
        job.result.expect("the job ran")
    }
    call(work)
}

/// The Rust data behind one `Native::SerialLink`.
pub(crate) struct Handle {
    link: Mutex<Option<WireLink<OsSerialLink>>>,
}

impl Handle {
    fn lock(&self) -> MutexGuard<'_, Option<WireLink<OsSerialLink>>> {
        // A panic in another call leaves a link that closes on its own next
        // failure; refusing to use it would only hide that error.
        self.link.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `work` on the open link with the global lock released. The handle's
    /// own lock is taken only after that, so two threads cannot deadlock.
    fn with_link<T>(
        &self,
        work: impl FnOnce(&mut WireLink<OsSerialLink>) -> Result<T, String>,
    ) -> Result<T, String> {
        without_gvl(|| match self.lock().as_mut() {
            Some(link) => work(link),
            None => Err("the serial link is closed".to_owned()),
        })
    }
}

unsafe extern "C" fn link_alloc(klass: VALUE) -> VALUE {
    ruby_bridge::wrap_data(
        klass,
        Handle {
            link: Mutex::new(None),
        },
    )
}

fn handle<'a>(value: VALUE) -> &'a Handle {
    // SAFETY: the methods below are defined only on the class whose
    // allocator wraps a `Handle`.
    unsafe { ruby_bridge::unwrap_data::<Handle>(value) }
}

/// A Rust error becomes a `RuntimeError`, raised after everything that needs
/// dropping has been dropped.
fn raise_or<T>(result: Result<T, String>) -> T {
    match result {
        Ok(value) => value,
        Err(message) => ruby_bridge::raise_runtime_error(&message),
    }
}

fn timeout(value: VALUE) -> Duration {
    Duration::from_millis(rb_nonnegative_integer(value, "timeout_ms"))
}

fn text(value: VALUE, name: &str) -> String {
    ruby_bridge::str_from_rb(value)
        .unwrap_or_else(|| ruby_bridge::raise_arg_error(&format!("{name} must be a String")))
}

/// `open(path, baud_rate, timeout_ms, console_prefix, settle_ms, pty)`:
/// open the port and bring it into step.
extern "C" fn link_open(
    self_val: VALUE,
    path: VALUE,
    baud_rate: VALUE,
    timeout_ms: VALUE,
    prefix: VALUE,
    settle_ms: VALUE,
    pseudo_terminal: VALUE,
) -> VALUE {
    let mut options = SerialOptions::new(text(path, "path"));
    options.baud_rate = rb_u32(baud_rate, "baud_rate");
    options.timeout = timeout(timeout_ms);
    options.console_prefix = text(prefix, "console_prefix");
    options.settle = Duration::from_millis(rb_nonnegative_integer(settle_ms, "settle_ms"));
    options.pseudo_terminal = pseudo_terminal == ruby_bridge::true_value();
    let link = handle(self_val);
    let result = without_gvl(move || {
        let mut slot = link.lock();
        *slot = None;
        let mut opened = WireLink::serial(options).map_err(|error| error.to_string())?;
        opened.open().map_err(|error| error.to_string())?;
        *slot = Some(opened);
        Ok(())
    });
    raise_or(result);
    ruby_bridge::nil_value()
}

/// `transact(request_frame, timeout_ms)`: the response frame.
extern "C" fn link_transact(self_val: VALUE, frame: VALUE, timeout_ms: VALUE) -> VALUE {
    let wire = ruby_bridge::bytes_from_rb(frame)
        .unwrap_or_else(|| ruby_bridge::raise_arg_error("frame must be a String"));
    let timeout = timeout(timeout_ms);
    let response = handle(self_val).with_link(|link| {
        link.exchange(&wire, Some(timeout))
            .map_err(|error| error.to_string())
    });
    ruby_bridge::bytes_to_rb(&raise_or(response))
}

/// `ping(timeout_ms)`: true once the board has answered.
extern "C" fn link_ping(self_val: VALUE, timeout_ms: VALUE) -> VALUE {
    let timeout = timeout(timeout_ms);
    let result = handle(self_val)
        .with_link(|link| link.ping(Some(timeout)).map_err(|error| error.to_string()));
    raise_or(result);
    ruby_bridge::true_value()
}

/// `open?`: whether the port is open now (a failure closes it).
extern "C" fn link_is_open(self_val: VALUE) -> VALUE {
    let link = handle(self_val);
    let open = without_gvl(|| link.lock().as_ref().is_some_and(WireLink::is_open));
    ruby_bridge::bool_to_rb(open)
}

/// `close`: close the port once the line is quiet.
extern "C" fn link_close(self_val: VALUE) -> VALUE {
    let link = handle(self_val);
    without_gvl(|| drop(link.lock().take()));
    ruby_bridge::nil_value()
}

/// `Native.assemble(words, max_stack)`: a module from assembly words
/// separated by spaces; `max_stack` 0 declares what the program needs.
extern "C" fn native_assemble(_module: VALUE, words: VALUE, max_stack: VALUE) -> VALUE {
    let words = text(words, "words");
    let stack = match rb_nonnegative_integer(max_stack, "max_stack") {
        0 => None,
        value => Some(
            u8::try_from(value)
                .unwrap_or_else(|_| ruby_bridge::raise_arg_error("max_stack must fit in u8")),
        ),
    };
    let module = assemble_declaring(&words.split_whitespace().collect::<Vec<_>>(), stack)
        .map_err(|failure| failure.render(&[]));
    ruby_bridge::bytes_to_rb(&raise_or(module))
}

pub(crate) fn define(native: VALUE) {
    let class = ruby_bridge::define_class_under(native, "SerialLink", ruby_bridge::object_class());
    ruby_bridge::define_alloc_func(class, link_alloc);
    let methods: [(&str, *const c_void, i32); 5] = [
        ("open", link_open as *const c_void, 6),
        ("transact", link_transact as *const c_void, 2),
        ("ping", link_ping as *const c_void, 1),
        ("open?", link_is_open as *const c_void, 0),
        ("close", link_close as *const c_void, 0),
    ];
    for (name, function, arity) in methods {
        ruby_bridge::define_method_raw(class, name, function, arity);
    }
    ruby_bridge::define_module_function_raw(
        native,
        "assemble",
        native_assemble as *const c_void,
        2,
    );
}
