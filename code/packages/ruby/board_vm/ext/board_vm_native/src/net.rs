//! The net: the one place the extension's methods are defined.
//!
//! A panic that unwinds out of an `extern "C"` function does not raise in
//! Ruby, it aborts the process. So no function is handed to Ruby directly.
//! Every body is an ordinary Rust `fn`, and the macros here are what define
//! it as a method, behind a trampoline:
//!
//! ```text
//!  Ruby ──> trampoline (extern "C") ──> net::run(label) ──> body
//!    RuntimeError("native_panic: label panicked: ...") <──── a panic
//! ```
//!
//! The label is how Ruby names the method (`Native.assemble`,
//! `Session#hello_wire`, `Session.allocate`). `test/test_net.rb` refuses a
//! definition made anywhere else, and makes every defined method panic.
//!
//! ## Exceptions: raised here, and nowhere else
//!
//! `rb_raise` and its kin are `longjmp`s: they leave a Rust function without
//! running a destructor, so a `Vec` or `String` alive at that moment is
//! lost, and the jump is undefined behaviour in Rust's terms. A caller
//! chooses the size of those values, so each rejected call would leak as much
//! as it liked. So no body raises. A body returns [`Stop`]; its values are
//! dropped as it returns; and [`run`], with nothing left alive, raises.
//!
//! ```text
//!  body -> Err(Stop) -> (values dropped) -> run -> rb_exc_raise
//! ```
//!
//! Some of Ruby's conversions raise from inside (`to_str`, `to_s`, `[]`,
//! `length`): they are only made through [`protect`], which catches the jump
//! and turns it into a [`Stop`] too. That is why they all live in this file,
//! and `test/test_net.rb` refuses them elsewhere.
//!
//! What is left: building a result can raise `NoMemoryError` when Ruby cannot
//! allocate, which no caller's argument brings about short of exhausting the
//! machine.

use std::ffi::{c_char, c_int, c_long, c_void};

use board_vm_session::shared::enter;
use ruby_bridge::VALUE;

extern "C" {
    fn rb_protect(
        func: unsafe extern "C" fn(VALUE) -> VALUE,
        data: VALUE,
        state: *mut c_int,
    ) -> VALUE;
    fn rb_jump_tag(state: c_int) -> !;
    fn rb_exc_new(class: VALUE, message: *const c_char, length: c_long) -> VALUE;
    fn rb_exc_raise(exception: VALUE) -> !;
    fn rb_string_value_cstr(value: *mut VALUE) -> *const c_char;
    fn rb_string_value_ptr(value: *mut VALUE) -> *const c_char;
    fn rb_check_array_type(value: VALUE) -> VALUE;
    fn rb_ary_dup(array: VALUE) -> VALUE;
}

/// Why a call gives no value. Holding one is safe: only [`run`] acts on it.
pub(crate) enum Stop {
    /// An exception built but not yet raised. The VALUE stays on the stack
    /// until it is, which is what keeps Ruby's collector off it.
    Raise(VALUE),
    /// A jump caught by `rb_protect` (an exception, an interrupt, a signal
    /// handler), to be resumed.
    Jump(c_int),
}

/// What a body may return: a value, or a value or a reason to stop.
pub(crate) trait Outcome {
    fn outcome(self) -> Result<VALUE, Stop>;
}

impl Outcome for VALUE {
    fn outcome(self) -> Result<VALUE, Stop> {
        Ok(self)
    }
}

impl Outcome for Result<VALUE, Stop> {
    fn outcome(self) -> Result<VALUE, Stop> {
        self
    }
}

/// Build, without raising, an exception of `class`.
fn exception(class: VALUE, message: &str) -> Stop {
    // SAFETY: the bytes are copied by Ruby before the call returns.
    Stop::Raise(unsafe {
        rb_exc_new(
            class,
            message.as_ptr().cast(),
            message.len().try_into().unwrap_or(c_long::MAX),
        )
    })
}

pub(crate) fn runtime_error(message: &str) -> Stop {
    exception(ruby_bridge::runtime_error_class(), message)
}

pub(crate) fn arg_error(message: &str) -> Stop {
    exception(ruby_bridge::arg_error_class(), message)
}

/// Run `work`, which calls into Ruby, catching whatever jumps out of it.
///
/// A jump skips `work`'s own frames, so it may hold nothing that needs
/// dropping while it calls something that can raise. `Copy` keeps owned
/// values out of what it captures.
pub(crate) fn protect<T>(work: impl FnOnce() -> T + Copy) -> Result<T, Stop> {
    let mut job = Job { work, result: None };
    let mut state = 0;
    // SAFETY: `job` outlives the call, which runs `call` once, on this thread.
    unsafe {
        rb_protect(
            instance(&job),
            std::ptr::addr_of_mut!(job) as VALUE,
            &mut state,
        );
    }
    match job.result {
        Some(Ok(result)) if state == 0 => Ok(result),
        Some(Err(panic)) if state == 0 => std::panic::resume_unwind(panic),
        _ => Err(Stop::Jump(state)),
    }
}

/// The callback for a job's closure type, which has no name to write.
fn instance<F: FnOnce() -> T + Copy, T>(_job: &Job<F, T>) -> unsafe extern "C" fn(VALUE) -> VALUE {
    call_job::<F, T>
}

struct Job<F, T> {
    work: F,
    result: Option<std::thread::Result<T>>,
}

unsafe extern "C" fn call_job<F: FnOnce() -> T + Copy, T>(data: VALUE) -> VALUE {
    let job = &mut *(data as *mut Job<F, T>);
    let work = job.work;
    // A panic must not unwind into `rb_protect`'s C frame.
    job.result = Some(std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)));
    0
}

/// `value.name(*args)`.
pub(crate) fn call(value: VALUE, name: &std::ffi::CStr, args: &[VALUE]) -> Result<VALUE, Stop> {
    // SAFETY: `args` is an array of VALUEs of the length given.
    protect(|| unsafe {
        let method = ruby_bridge::rb_intern(name.as_ptr());
        ruby_bridge::rb_funcallv(value, method, args.len() as c_int, args.as_ptr())
    })
}

/// `value` as a Ruby String (calling `to_str`), or TypeError. With `no_nul`,
/// also ArgumentError for a NUL byte, so that it can be a path.
pub(crate) fn string(value: VALUE, no_nul: bool) -> Result<VALUE, Stop> {
    protect(move || {
        let mut value = value;
        // SAFETY: Ruby either returns, leaving a String in `value`, or raises.
        unsafe {
            if no_nul {
                rb_string_value_cstr(&mut value);
            } else {
                rb_string_value_ptr(&mut value);
            }
        }
        value
    })
}

/// The text of a String, or `None` if it is not UTF-8. TypeError for what is
/// no String, ArgumentError for a NUL byte.
pub(crate) fn optional_text(value: VALUE) -> Result<Option<String>, Stop> {
    // The bridge makes its `String` after the last call that can raise.
    protect(|| ruby_bridge::str_from_rb(value))
}

/// As [`optional_text`], raising ArgumentError with `message` for `None`.
pub(crate) fn text(value: VALUE, message: &str) -> Result<String, Stop> {
    optional_text(value)?.ok_or_else(|| arg_error(message))
}

/// A copy of a String's bytes.
pub(crate) fn bytes(value: VALUE, message: &str) -> Result<Vec<u8>, Stop> {
    // The bridge makes its `Vec` after the last call that can raise.
    protect(|| ruby_bridge::bytes_from_rb(value))?.ok_or_else(|| arg_error(message))
}

/// A private copy of an Array, read one element at a time.
///
/// Reading an element runs Ruby (`to_str`, `[]`), which can change the
/// caller's Array and collect what was taken out. Ruby's collector does not
/// see a Rust `Vec`, so the elements are not copied into one: they stay in
/// this copy, which no Ruby code holds, and the copy stays on the stack, where
/// the collector looks, until this is dropped.
pub(crate) struct Elements {
    array: VALUE,
    len: usize,
}

impl Elements {
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = VALUE> + '_ {
        (0..self.len).map(|index| ruby_bridge::array_entry(self.array, index))
    }
}

impl Drop for Elements {
    fn drop(&mut self) {
        // As C's `RB_GC_GUARD`: a volatile read, so that the compiler cannot
        // let go of the VALUE before this point.
        // SAFETY: a reference to a field is valid for a read.
        unsafe {
            std::ptr::read_volatile(&self.array);
        }
    }
}

/// The elements of an Array, or of what converts to one with `to_ary`.
pub(crate) fn elements(value: VALUE, message: &str) -> Result<Elements, Stop> {
    // SAFETY: returns the Array, or nil for what is none; may raise.
    let array = protect(|| unsafe { rb_check_array_type(value) })?;
    if array == ruby_bridge::nil_value() {
        return Err(arg_error(message));
    }
    // SAFETY: an Array; allocating the copy may raise.
    let array = protect(|| unsafe { rb_ary_dup(array) })?;
    // The copy's own length: nothing is asked of a method that could lie.
    let len = protect(|| ruby_bridge::array_len(array))?;
    Ok(Elements { array, len })
}

/// Resume a jump, or raise. Nothing that needs dropping may be alive.
fn raise(stop: Stop) -> ! {
    // SAFETY: both leave through Ruby's own unwinding.
    match stop {
        Stop::Raise(exception) => unsafe { rb_exc_raise(exception) },
        Stop::Jump(state) => unsafe { rb_jump_tag(state) },
    }
}

/// Run a method's body, then raise what it stopped with, or `RuntimeError`
/// if it panicked. This is the one place the extension raises.
pub(crate) fn run<T: Outcome>(label: &str, body: impl FnOnce() -> T) -> VALUE {
    let outcome = match enter(label, || body().outcome()) {
        Ok(outcome) => outcome,
        // `message` is dropped here, before anything is raised.
        Err(message) => Err(runtime_error(&message)),
    };
    match outcome {
        Ok(value) => value,
        Err(stop) => raise(stop),
    }
}

pub(crate) fn define_module_function(
    module: VALUE,
    name: &str,
    function: *const c_void,
    argc: i32,
) {
    ruby_bridge::define_module_function_raw(module, name, function, argc);
}

pub(crate) fn define_method(class: VALUE, name: &str, function: *const c_void, argc: i32) {
    ruby_bridge::define_method_raw(class, name, function, argc);
}

pub(crate) fn define_allocator(class: VALUE, function: unsafe extern "C" fn(VALUE) -> VALUE) {
    ruby_bridge::define_alloc_func(class, function);
}

/// A trampoline with the receiver and the named arguments, and its arity.
macro_rules! netted {
    ($label:expr, $body:path, ($($arg:ident),*)) => {{
        extern "C" fn netted(
            receiver: ruby_bridge::VALUE
            $(, $arg: ruby_bridge::VALUE)*
        ) -> ruby_bridge::VALUE {
            $crate::net::run($label, || $body(receiver $(, $arg)*))
        }
        let arity = <[&str]>::len(&[$(stringify!($arg)),*]) as i32;
        (netted as *const std::ffi::c_void, arity)
    }};
}

/// `module_function!(native, "name", body, (a, b))`: `Native.name(a, b)`.
macro_rules! module_function {
    ($module:expr, $name:literal, $body:path, ($($arg:ident),*)) => {{
        let (function, arity) = netted!(concat!("Native.", $name), $body, ($($arg),*));
        $crate::net::define_module_function($module, $name, function, arity);
    }};
}

/// `method!(class, "Class", "name", body, (a))`: `Class#name(a)`.
macro_rules! method {
    ($class:expr, $owner:literal, $name:literal, $body:path, ($($arg:ident),*)) => {{
        let (function, arity) = netted!(concat!($owner, "#", $name), $body, ($($arg),*));
        $crate::net::define_method($class, $name, function, arity);
    }};
}

/// As [`method!`], for a body that takes any number of arguments.
macro_rules! variadic_method {
    ($class:expr, $owner:literal, $name:literal, $body:path) => {{
        extern "C" fn netted(
            argc: std::ffi::c_int,
            argv: *const ruby_bridge::VALUE,
            receiver: ruby_bridge::VALUE,
        ) -> ruby_bridge::VALUE {
            $crate::net::run(concat!($owner, "#", $name), || $body(argc, argv, receiver))
        }
        $crate::net::define_method($class, $name, netted as *const std::ffi::c_void, -1);
    }};
}

/// `allocator!(class, "Class", body)`: what `Class.allocate` and `new` run.
macro_rules! allocator {
    ($class:expr, $owner:literal, $body:path) => {{
        unsafe extern "C" fn netted(klass: ruby_bridge::VALUE) -> ruby_bridge::VALUE {
            // SAFETY: the class Ruby passes, handed on unchanged.
            $crate::net::run(concat!($owner, ".allocate"), || unsafe { $body(klass) })
        }
        $crate::net::define_allocator($class, netted);
    }};
}
