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
//! ## Exceptions the body raises itself
//!
//! `rb_raise` is a `longjmp`, and a body may use it to leave through the
//! trampoline. That is sound only because no frame it jumps over, here or in
//! `shared::enter`, holds anything that needs dropping. Keep it so.

use std::ffi::c_void;

use board_vm_session::shared::enter;
use ruby_bridge::VALUE;

use crate::serial_link::{finish, runtime_error};

/// Run a method's body, raising `RuntimeError` if it panics.
pub(crate) fn run(label: &str, body: impl FnOnce() -> VALUE) -> VALUE {
    match enter(label, body) {
        Ok(value) => value,
        Err(message) => {
            let raise = runtime_error(&message);
            // Raising does not return, so drop the String first.
            drop(message);
            finish(Err(raise))
        }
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
