//! The net: the one place the extension's functions are made.
//!
//! A panic that unwinds out of an `extern "C"` function does not raise in
//! Python, it aborts the interpreter. So no function is handed to Python
//! directly. Every body is an ordinary Rust `unsafe fn`, and [`method!`] is
//! what turns it into a method-table entry, wrapped in a trampoline:
//!
//! ```text
//!  Python ──> trampoline (extern "C") ──> net::run(name) ──> body
//!    RuntimeError("native_panic: name panicked: ...") <──── a panic
//! ```
//!
//! Two things keep a new entry from going without it:
//!
//! - `PyMethodDef::ml_meth` takes only an `extern "C"` function, and a body
//!   is not one, so writing `Some(py_body)` in a table does not compile;
//! - `tests/test_net.py` refuses an `extern "C" fn` or a `PyMethodDef`
//!   literal anywhere else, and makes every exported function panic.

use std::ffi::c_char;
use std::ptr;

use board_vm_session::shared::enter;
use python_bridge::*;

/// Run an entry's body, raising `RuntimeError` if it panics.
pub(crate) unsafe fn run(name: &str, body: impl FnOnce() -> PyObjectPtr) -> PyObjectPtr {
    match enter(name, body) {
        Ok(object) => object,
        Err(message) => {
            set_error(runtime_error_class(), &message);
            ptr::null_mut()
        }
    }
}

/// A method-table entry for a function already wrapped. Use [`method!`].
pub(crate) fn definition(
    name: &'static str,
    function: unsafe extern "C" fn(PyObjectPtr, PyObjectPtr) -> PyObjectPtr,
    doc: &'static str,
) -> PyMethodDef {
    PyMethodDef {
        ml_name: name.as_ptr() as *const c_char,
        ml_meth: Some(function),
        ml_flags: METH_VARARGS,
        ml_doc: if doc == "\0" {
            ptr::null()
        } else {
            doc.as_ptr() as *const c_char
        },
    }
}

/// `method!("name", body)` or `method!("name", body, "doc")`: the entry
/// Python calls `board_vm_native.name`, running `body` inside the net.
macro_rules! method {
    ($name:literal, $body:path $(, $doc:literal)?) => {{
        unsafe extern "C" fn netted(
            module: python_bridge::PyObjectPtr,
            args: python_bridge::PyObjectPtr,
        ) -> python_bridge::PyObjectPtr {
            // SAFETY: Python's arguments, handed on unchanged.
            unsafe { $crate::net::run($name, || $body(module, args)) }
        }
        $crate::net::definition(concat!($name, "\0"), netted, concat!($($doc,)? "\0"))
    }};
}
