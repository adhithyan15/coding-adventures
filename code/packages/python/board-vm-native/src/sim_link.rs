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

use board_vm_session::sim::SimSession;
use board_vm_session::transport::EventSource;
use python_bridge::*;

use crate::serial_link::{fail, lock, parse_handle, parse_text, without_gil};
use crate::{parse_arg_bytes, parse_arg_u8};

type Table = Mutex<HashMap<u64, Arc<Mutex<SimSession>>>>;

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(Table::default)
}

/// Run `work` on the board behind `handle`, with the interpreter lock
/// released. A run is bounded by the virtual board's budget ceiling.
unsafe fn with_board<T>(
    handle: u64,
    work: impl FnOnce(&mut SimSession) -> Result<T, String>,
) -> Result<T, String> {
    without_gil(|| {
        // The table lock is let go before the board is used.
        let entry = lock(table()).get(&handle).cloned();
        match entry {
            Some(entry) => work(&mut lock(&entry)),
            None => Err("the simulated board is closed".to_owned()),
        }
    })
}

/// `sim_open(endpoint)`: a new virtual board and its handle.
unsafe extern "C" fn py_sim_open(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let Some(endpoint) = parse_text(args, 0, "endpoint") else {
        return ptr::null_mut();
    };
    match without_gil(|| SimSession::open(&endpoint)) {
        Ok(board) => {
            let handle = NEXT.fetch_add(1, Ordering::Relaxed);
            lock(table()).insert(handle, Arc::new(Mutex::new(board)));
            usize_to_py(handle as usize)
        }
        Err(message) => fail(&message),
    }
}

/// `sim_describe(handle)`: `(profile, label)`.
unsafe extern "C" fn py_sim_describe(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    match with_board(handle, |board| Ok((board.profile(), board.label()))) {
        Ok((profile, label)) => {
            let tuple = PyTuple_New(2);
            PyTuple_SetItem(tuple, 0, str_to_py(profile));
            PyTuple_SetItem(tuple, 1, str_to_py(&label));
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

/// `sim_read_bme280(handle, bus, address)`: a list of
/// `(channel, unit, scale, value)`, read by the Rust driver.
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
    let reading = with_board(handle, |board| {
        board
            .read_bme280(bus, address)
            .map_err(|error| error.to_string())
    });
    match reading {
        Ok(reading) => {
            let channels = reading.channels();
            let list = PyList_New(channels.len() as isize);
            for (index, channel) in channels.iter().enumerate() {
                let tuple = PyTuple_New(4);
                PyTuple_SetItem(tuple, 0, str_to_py(channel.name));
                PyTuple_SetItem(tuple, 1, str_to_py(channel.unit));
                PyTuple_SetItem(tuple, 2, PyLong_FromLong(channel.scale.into()));
                PyTuple_SetItem(tuple, 3, PyLong_FromLong(channel.value.into()));
                PyList_SetItem(list, index as isize, tuple);
            }
            list
        }
        Err(message) => fail(&message),
    }
}

/// `sim_close(handle)`: forget the board. Safe to call twice.
unsafe extern "C" fn py_sim_close(_module: PyObjectPtr, args: PyObjectPtr) -> PyObjectPtr {
    let Some(handle) = parse_handle(args) else {
        return ptr::null_mut();
    };
    without_gil(|| lock(table()).remove(&handle));
    py_none()
}

type Function = unsafe extern "C" fn(PyObjectPtr, PyObjectPtr) -> PyObjectPtr;

/// The entries this module adds to the extension's method table.
pub(crate) fn methods() -> [PyMethodDef; 6] {
    let table: [(&'static [u8], Function); 6] = [
        (b"sim_open\0", py_sim_open),
        (b"sim_describe\0", py_sim_describe),
        (b"sim_transact\0", py_sim_transact),
        (b"sim_events\0", py_sim_events),
        (b"sim_read_bme280\0", py_sim_read_bme280),
        (b"sim_close\0", py_sim_close),
    ];
    table.map(|(name, function)| PyMethodDef {
        ml_name: name.as_ptr() as *const c_char,
        ml_meth: Some(function),
        ml_flags: METH_VARARGS,
        ml_doc: ptr::null(),
    })
}
