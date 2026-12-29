//! The serial transport: `board_vm_session::link`, wrapped for Python.
//!
//! No serial behaviour is written here. Start-up synchronisation, the console
//! filter, the exchange deadline and the quiet close are the Rust library's
//! (BVM04h 2.3). This file converts values, and releases the interpreter lock
//! while the board is being waited for.
//!
//! `python-bridge` has no object types, so an open link is an integer handle
//! into a table kept here; `board_vm_native.serial_link` wraps it in a class.

use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use board_vm_session::assembly::assemble_declaring;
use board_vm_session::link::{OsSerialLink, SerialOptions, WireLink};
use python_bridge::*;

use crate::{parse_arg_bytes, parse_arg_u32, parse_arg_u8, parse_arg_unsigned};

extern "C" {
    fn PyEval_SaveThread() -> *mut c_void;
    fn PyEval_RestoreThread(state: *mut c_void);
}

/// Run `work` with the interpreter lock released. `work` must not touch
/// Python. Every wait in the link is bounded by the exchange deadline.
pub(crate) unsafe fn without_gil<T>(work: impl FnOnce() -> T) -> T {
    let state = PyEval_SaveThread();
    let result = work();
    PyEval_RestoreThread(state);
    result
}

struct Entry(WireLink<OsSerialLink>);

// SAFETY: a `WireLink` is not `Send` because its clock is an `Rc` shared by
// the link's own parts. All of those parts are inside this one value, nothing
// outside holds a clone, and every use goes through the entry's mutex, so
// moving the whole value between threads moves every clone with it.
unsafe impl Send for Entry {}

type Table = Mutex<HashMap<u64, Arc<Mutex<Entry>>>>;

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(Table::default)
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic in another call leaves a link that closes on its own next
    // failure; refusing to use it would only hide that error.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Run `work` on the link behind `handle`. Call with the lock released.
fn with_link<T>(
    handle: u64,
    work: impl FnOnce(&mut WireLink<OsSerialLink>) -> Result<T, String>,
) -> Result<T, String> {
    // The table lock is let go before the board is waited for.
    let entry = lock(table()).get(&handle).cloned();
    match entry {
        Some(entry) => work(&mut lock(&entry).0),
        None => Err("the serial link is closed".to_owned()),
    }
}

pub(crate) unsafe fn fail(message: &str) -> PyObjectPtr {
    set_error(runtime_error_class(), message);
    ptr::null_mut()
}

pub(crate) unsafe fn parse_handle(args: PyObjectPtr) -> Option<u64> {
    parse_arg_unsigned(args, 0, "handle", i64::MAX as u64)
}

unsafe fn parse_millis(args: PyObjectPtr, index: isize, name: &str) -> Option<Duration> {
    parse_arg_u32(args, index, name).map(|ms| Duration::from_millis(u64::from(ms)))
}

pub(crate) unsafe fn parse_text(args: PyObjectPtr, index: isize, name: &str) -> Option<String> {
    let text = parse_arg_str(args, index);
    if text.is_none() {
        set_error(type_error_class(), &format!("{name} must be str"));
    }
    text
}

/// `serial_open(path, baud_rate, timeout_ms, console_prefix, settle_ms, pty)`
/// opens the port, brings it into step and returns a handle.
unsafe extern "C" fn py_serial_open(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let Some(path) = parse_text(args, 0, "path") else {
        return ptr::null_mut();
    };
    let mut options = SerialOptions::new(path);
    let Some(baud_rate) = parse_arg_u32(args, 1, "baud_rate") else {
        return ptr::null_mut();
    };
    options.baud_rate = baud_rate;
    let Some(timeout) = parse_millis(args, 2, "timeout_ms") else {
        return ptr::null_mut();
    };
    options.timeout = timeout;
    let Some(prefix) = parse_text(args, 3, "console_prefix") else {
        return ptr::null_mut();
    };
    options.console_prefix = prefix;
    let Some(settle) = parse_millis(args, 4, "settle_ms") else {
        return ptr::null_mut();
    };
    options.settle = settle;
    let Some(pseudo_terminal) = parse_arg_u8(args, 5, "pseudo_terminal") else {
        return ptr::null_mut();
    };
    options.pseudo_terminal = pseudo_terminal != 0;

    let opened = without_gil(move || {
        let mut link = WireLink::serial(options).map_err(|error| error.to_string())?;
        link.open().map_err(|error| error.to_string())?;
        let handle = NEXT.fetch_add(1, Ordering::Relaxed);
        lock(table()).insert(handle, Arc::new(Mutex::new(Entry(link))));
        Ok::<u64, String>(handle)
    });
    match opened {
        Ok(handle) => usize_to_py(handle as usize),
        Err(message) => fail(&message),
    }
}

/// `serial_transact(handle, request_frame, timeout_ms)`: the response frame.
unsafe extern "C" fn py_serial_transact(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    let Some(wire) = parse_arg_bytes(args, 1, "frame") else {
        return ptr::null_mut();
    };
    let Some(timeout) = parse_millis(args, 2, "timeout_ms") else {
        return ptr::null_mut();
    };
    let response = without_gil(|| {
        with_link(handle, |link| {
            link.exchange(&wire, Some(timeout))
                .map_err(|error| error.to_string())
        })
    });
    match response {
        Ok(bytes) => bytes_to_py(&bytes),
        Err(message) => fail(&message),
    }
}

/// `serial_ping(handle, timeout_ms)`: returns once the board has answered.
unsafe extern "C" fn py_serial_ping(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    let Some(timeout) = parse_millis(args, 1, "timeout_ms") else {
        return ptr::null_mut();
    };
    let result = without_gil(|| {
        with_link(handle, |link| {
            link.ping(Some(timeout)).map_err(|error| error.to_string())
        })
    });
    match result {
        Ok(()) => py_true(),
        Err(message) => fail(&message),
    }
}

/// `serial_is_open(handle)`: whether the port is open (a failure closes it).
unsafe extern "C" fn py_serial_is_open(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    let open = without_gil(|| with_link(handle, |link| Ok(link.is_open())));
    bool_to_py(open.unwrap_or(false))
}

/// `serial_close(handle)`: close the port once the line is quiet.
unsafe extern "C" fn py_serial_close(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    without_gil(|| {
        let entry = lock(table()).remove(&handle);
        if let Some(entry) = entry {
            lock(&entry).0.close();
        }
    });
    py_none()
}

/// `assemble(words, max_stack)`: a module from assembly words separated by
/// spaces; `max_stack` 0 declares what the program needs.
unsafe extern "C" fn py_assemble(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(words) = parse_text(args, 0, "words") else {
        return ptr::null_mut();
    };
    let Some(stack) = parse_arg_u8(args, 1, "max_stack") else {
        return ptr::null_mut();
    };
    let words: Vec<&str> = words.split_whitespace().collect();
    match assemble_declaring(&words, (stack > 0).then_some(stack)) {
        Ok(module) => bytes_to_py(&module),
        Err(failure) => fail(&failure.render(&[])),
    }
}

type Function = unsafe extern "C" fn(PyObjectPtr, PyObjectPtr) -> PyObjectPtr;

/// The entries this module adds to the extension's method table.
pub(crate) fn methods() -> [PyMethodDef; 6] {
    let table: [(&'static [u8], Function); 6] = [
        (b"serial_open\0", py_serial_open),
        (b"serial_transact\0", py_serial_transact),
        (b"serial_ping\0", py_serial_ping),
        (b"serial_is_open\0", py_serial_is_open),
        (b"serial_close\0", py_serial_close),
        (b"assemble\0", py_assemble),
    ];
    table.map(|(name, function)| PyMethodDef {
        ml_name: name.as_ptr() as *const c_char,
        ml_meth: Some(function),
        ml_flags: METH_VARARGS,
        ml_doc: ptr::null(),
    })
}
