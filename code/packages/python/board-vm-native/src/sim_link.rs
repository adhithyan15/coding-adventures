//! `sim://`: `board_vm_session::sim`, wrapped for Python.
//!
//! No simulator is written here. The board, the frames it accepts and the
//! sensor driver that reads it are all Rust libraries (BVM26 sections 1 and
//! 6); this file converts values.
//!
//! As with the serial link, an open board is an integer handle into a table,
//! and `board_vm_native.sim_link` wraps it in a class. The only input that
//! names anything is the endpoint, which the library bounds and reads as text:
//! nothing here opens a file, a port or a socket.

use std::collections::HashMap;
use std::ffi::c_char;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use board_vm_session::sim::{contain_panic, SharedSim, SimSession};
use board_vm_session::transport::EventSource;
use python_bridge::*;

use crate::serial_link::{fail, lock, parse_handle, parse_text, without_gil};
use crate::{parse_arg_bytes, parse_arg_u8};

type Table = Mutex<HashMap<u64, Arc<SharedSim>>>;

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(Table::default)
}

/// Run `work` on the board behind `handle`, with the interpreter lock
/// released. A run is bounded by the virtual board's budget ceiling.
///
/// A panic must not cross the C ABI, where it would abort the interpreter:
/// [`SharedSim`] makes it an error and closes the board, which may be half
/// changed, before any other thread can reach it. Its handle is then dropped.
unsafe fn with_board<T>(
    handle: u64,
    work: impl FnOnce(&mut SimSession) -> Result<T, String>,
) -> Result<T, String> {
    without_gil(|| {
        // The table lock is let go before the board is used.
        let entry = lock(table()).get(&handle).cloned();
        let Some(entry) = entry else {
            return Err("the simulated board is closed".to_owned());
        };
        let outcome = entry.with(work);
        if !entry.is_open() {
            lock(table()).remove(&handle);
        }
        outcome
    })
}

/// `sim_open(endpoint)`: a new virtual board and its handle.
unsafe extern "C" fn py_sim_open(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let Some(endpoint) = parse_text(args, 0, "endpoint") else {
        return ptr::null_mut();
    };
    match without_gil(|| contain_panic(|| SimSession::open(&endpoint)).and_then(|board| board)) {
        Ok(board) => {
            let handle = NEXT.fetch_add(1, Ordering::Relaxed);
            lock(table()).insert(handle, Arc::new(SharedSim::new(board)));
            usize_to_py(handle as usize)
        }
        Err(message) => fail(&message),
    }
}

/// `sim_describe(handle)`: `(profile, label, board_id)`.
unsafe extern "C" fn py_sim_describe(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    let described = with_board(handle, |board| {
        Ok((board.profile(), board.label(), board.board_id()))
    });
    match described {
        Ok((profile, label, board_id)) => {
            let tuple = PyTuple_New(3);
            PyTuple_SetItem(tuple, 0, str_to_py(profile));
            PyTuple_SetItem(tuple, 1, str_to_py(&label));
            PyTuple_SetItem(tuple, 2, str_to_py(board_id));
            tuple
        }
        Err(message) => fail(&message),
    }
}

/// `sim_transact(handle, request_frame)`: the response frame.
unsafe extern "C" fn py_sim_transact(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    let Some(wire) = parse_arg_bytes(args, 1, "frame") else {
        return ptr::null_mut();
    };
    match with_board(handle, |board| board.exchange(&wire)) {
        Ok(bytes) => bytes_to_py(&bytes),
        Err(message) => fail(&message),
    }
}

/// `sim_events(handle)`: `(words, dropped)`, the pin activity since the last
/// call.
unsafe extern "C" fn py_sim_events(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    match with_board(handle, |board| Ok(board.take_events())) {
        Ok(events) => {
            let tuple = PyTuple_New(2);
            PyTuple_SetItem(tuple, 0, vec_str_to_py(&events.listed));
            PyTuple_SetItem(tuple, 1, usize_to_py(events.dropped as usize));
            tuple
        }
        Err(message) => fail(&message),
    }
}

/// `sim_read_bme280(handle, bus, address)`, read by the Rust driver:
/// `(None, [(channel, unit, scale, value), ...])`, or `(kind, message)` when
/// the driver refuses, with its stable error name as its own value.
unsafe extern "C" fn py_sim_read_bme280(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    let Some(bus) = parse_arg_u8(args, 1, "bus") else {
        return ptr::null_mut();
    };
    let Some(address) = parse_arg_u8(args, 2, "address") else {
        return ptr::null_mut();
    };
    let reading = match with_board(handle, |board| Ok(board.read_bme280(bus, address))) {
        Ok(reading) => reading,
        Err(message) => return fail(&message),
    };
    let tuple = PyTuple_New(2);
    match reading {
        Ok(reading) => {
            let channels = reading.channels();
            let list = PyList_New(channels.len() as isize);
            for (index, channel) in channels.iter().enumerate() {
                let entry = PyTuple_New(4);
                PyTuple_SetItem(entry, 0, str_to_py(channel.name));
                PyTuple_SetItem(entry, 1, str_to_py(channel.unit));
                PyTuple_SetItem(entry, 2, PyLong_FromLong(channel.scale.into()));
                PyTuple_SetItem(entry, 3, PyLong_FromLong(channel.value.into()));
                PyList_SetItem(list, index as isize, entry);
            }
            PyTuple_SetItem(tuple, 0, py_none());
            PyTuple_SetItem(tuple, 1, list);
        }
        Err(error) => {
            PyTuple_SetItem(tuple, 0, str_to_py(error.kind.name()));
            PyTuple_SetItem(tuple, 1, str_to_py(&error.to_string()));
        }
    }
    tuple
}

/// `sim_panic_probe(handle)`: a deliberate panic while the board is held, so
/// the tests can prove the net: it must raise, and the process must live.
/// Built only for tests (the `panic-probe` feature).
#[cfg(feature = "panic-probe")]
unsafe extern "C" fn py_sim_panic_probe(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    match with_board(handle, |_| -> Result<(), String> {
        panic!("sim_panic_probe: a deliberate panic")
    }) {
        Ok(()) => py_none(),
        Err(message) => fail(&message),
    }
}

/// `sim_close(handle)`: forget the board. Safe to call twice.
unsafe extern "C" fn py_sim_close(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    // The table lock is let go before the board is waited for.
    let dropped = without_gil(|| {
        let entry = lock(table()).remove(&handle);
        entry.map_or(Ok(()), |board| board.close())
    });
    match dropped {
        Ok(()) => py_none(),
        Err(message) => fail(&message),
    }
}

type Function = unsafe extern "C" fn(PyObjectPtr, PyObjectPtr) -> PyObjectPtr;

/// The entries this module adds to the extension's method table.
pub(crate) fn methods() -> Vec<PyMethodDef> {
    #[cfg_attr(not(feature = "panic-probe"), allow(unused_mut))]
    let mut table: Vec<(&'static [u8], Function)> = vec![
        (b"sim_open\0", py_sim_open),
        (b"sim_describe\0", py_sim_describe),
        (b"sim_transact\0", py_sim_transact),
        (b"sim_events\0", py_sim_events),
        (b"sim_read_bme280\0", py_sim_read_bme280),
        (b"sim_close\0", py_sim_close),
    ];
    #[cfg(feature = "panic-probe")]
    table.push((b"sim_panic_probe\0", py_sim_panic_probe));
    table
        .into_iter()
        .map(|(name, function)| PyMethodDef {
            ml_name: name.as_ptr() as *const c_char,
            ml_meth: Some(function),
            ml_flags: METH_VARARGS,
            ml_doc: ptr::null(),
        })
        .collect()
}
