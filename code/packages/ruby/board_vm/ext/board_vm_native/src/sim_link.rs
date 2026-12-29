//! `sim://`: `board_vm_session::sim`, wrapped for Ruby.
//!
//! No simulator is written here. The board, the frames it accepts and the
//! sensor driver that reads it are all Rust libraries (BVM26 sections 1 and
//! 6); this file converts values.
//!
//! The only input that names anything is the endpoint, which the library
//! bounds and reads as text: nothing here opens a file, a port or a socket.
//! Every method keeps to the shape `serial_link` explains: arguments are
//! checked first, and an exception is raised only after everything owned has
//! been dropped.

use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, PoisonError};

use board_vm_session::sim::{contain_panic, SimSession};
use board_vm_session::transport::EventSource;
use ruby_bridge::VALUE;

use crate::rb_u8;
use crate::serial_link::{finish, runtime_error, string, text, without_gvl, Stop};

/// The Rust data behind one `Native::SimLink`.
struct Handle {
    board: Mutex<Option<SimSession>>,
}

impl Handle {
    fn lock(&self) -> MutexGuard<'_, Option<SimSession>> {
        self.board.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `work` on the open board with the global lock released. A run is
    /// bounded by the virtual board's budget ceiling.
    ///
    /// A panic must not cross the C ABI, where it would abort the process: it
    /// becomes an error, and the board, which may be half changed, is
    /// forgotten.
    fn with_board<T>(
        &self,
        work: impl FnOnce(&mut SimSession) -> Result<T, String>,
    ) -> Result<T, Stop> {
        without_gvl(|| {
            let mut slot = self.lock();
            let Some(board) = slot.as_mut() else {
                return Err("the simulated board is closed".to_owned());
            };
            let outcome = contain_panic(|| work(board));
            outcome.unwrap_or_else(|panic| {
                *slot = None;
                Err(panic)
            })
        })?
        .map_err(|message| runtime_error(&message))
    }
}

unsafe extern "C" fn link_alloc(klass: VALUE) -> VALUE {
    ruby_bridge::wrap_data(
        klass,
        Handle {
            board: Mutex::new(None),
        },
    )
}

fn handle<'a>(value: VALUE) -> &'a Handle {
    // SAFETY: the methods below are defined only on the class whose
    // allocator wraps a `Handle`.
    unsafe { ruby_bridge::unwrap_data::<Handle>(value) }
}

/// `open(endpoint)`: a new virtual board.
extern "C" fn link_open(self_val: VALUE, endpoint: VALUE) -> VALUE {
    let endpoint = string(endpoint, false);
    let link = handle(self_val);
    let outcome = (|| {
        let endpoint = text(endpoint, "endpoint")?;
        without_gvl(move || {
            let mut slot = link.lock();
            *slot = None;
            *slot = Some(contain_panic(|| SimSession::open(&endpoint))??);
            Ok::<(), String>(())
        })?
        .map_err(|message| runtime_error(&message))?;
        Ok(ruby_bridge::nil_value())
    })();
    finish(outcome)
}

/// `describe`: `[profile, label, board_id]`.
extern "C" fn link_describe(self_val: VALUE) -> VALUE {
    let outcome = handle(self_val)
        .with_board(|board| Ok((board.profile(), board.label(), board.board_id())))
        .map(|(profile, label, board_id)| {
            let pair = ruby_bridge::array_new();
            ruby_bridge::array_push(pair, ruby_bridge::str_to_rb(profile));
            ruby_bridge::array_push(pair, ruby_bridge::str_to_rb(&label));
            ruby_bridge::array_push(pair, ruby_bridge::str_to_rb(board_id));
            pair
        });
    finish(outcome)
}

/// `transact(request_frame)`: the response frame.
extern "C" fn link_transact(self_val: VALUE, frame: VALUE) -> VALUE {
    let frame = string(frame, false);
    let link = handle(self_val);
    let outcome = (|| {
        let wire = ruby_bridge::bytes_from_rb(frame)
            .ok_or_else(|| runtime_error("the frame cannot be read"))?;
        let response = link.with_board(|board| board.exchange(&wire))?;
        Ok(ruby_bridge::bytes_to_rb(&response))
    })();
    finish(outcome)
}

/// `events`: `[words, dropped]`, the pin activity since the last call.
extern "C" fn link_events(self_val: VALUE) -> VALUE {
    let outcome = handle(self_val)
        .with_board(|board| Ok(board.take_events()))
        .map(|events| {
            let pair = ruby_bridge::array_new();
            ruby_bridge::array_push(pair, ruby_bridge::vec_str_to_rb(&events.listed));
            ruby_bridge::array_push(pair, integer(events.dropped as isize));
            pair
        });
    finish(outcome)
}

/// `read_bme280(bus, address)`, read by the Rust driver:
/// `[nil, [[channel, unit, scale, value], ...]]`, or `[kind, message]` when
/// the driver refuses, with its stable error name as its own value.
extern "C" fn link_read_bme280(self_val: VALUE, bus: VALUE, address: VALUE) -> VALUE {
    let bus = rb_u8(bus, "bus");
    let address = rb_u8(address, "address");
    let outcome = handle(self_val)
        .with_board(|board| Ok(board.read_bme280(bus, address)))
        .map(|reading| {
            let pair = ruby_bridge::array_new();
            match reading {
                Ok(reading) => {
                    let list = ruby_bridge::array_new();
                    for channel in reading.channels() {
                        let entry = ruby_bridge::array_new();
                        ruby_bridge::array_push(entry, ruby_bridge::str_to_rb(channel.name));
                        ruby_bridge::array_push(entry, ruby_bridge::str_to_rb(channel.unit));
                        ruby_bridge::array_push(entry, integer(channel.scale as isize));
                        ruby_bridge::array_push(entry, integer(channel.value as isize));
                        ruby_bridge::array_push(list, entry);
                    }
                    ruby_bridge::array_push(pair, ruby_bridge::nil_value());
                    ruby_bridge::array_push(pair, list);
                }
                Err(error) => {
                    ruby_bridge::array_push(pair, ruby_bridge::str_to_rb(error.kind.name()));
                    ruby_bridge::array_push(pair, ruby_bridge::str_to_rb(&error.to_string()));
                }
            }
            pair
        });
    finish(outcome)
}

/// `panic_probe`: a deliberate panic while the board is held, so the tests
/// can prove the net: it must raise, and the process must live.
extern "C" fn link_panic_probe(self_val: VALUE) -> VALUE {
    let outcome = handle(self_val)
        .with_board(|_| -> Result<(), String> { panic!("sim panic_probe: a deliberate panic") })
        .map(|()| ruby_bridge::nil_value());
    finish(outcome)
}

/// `close`: forget the board. Safe to call twice.
extern "C" fn link_close(self_val: VALUE) -> VALUE {
    let link = handle(self_val);
    let outcome = (|| {
        without_gvl(|| contain_panic(|| drop(link.lock().take())))?
            .map_err(|message| runtime_error(&message))?;
        Ok(ruby_bridge::nil_value())
    })();
    finish(outcome)
}

fn integer(value: isize) -> VALUE {
    // SAFETY: any integer converts.
    unsafe { ruby_bridge::rb_int2inum(value) }
}

pub(crate) fn define(native: VALUE) {
    let class = ruby_bridge::define_class_under(native, "SimLink", ruby_bridge::object_class());
    ruby_bridge::define_alloc_func(class, link_alloc);
    let methods: [(&str, *const c_void, i32); 7] = [
        ("open", link_open as *const c_void, 1),
        ("describe", link_describe as *const c_void, 0),
        ("transact", link_transact as *const c_void, 1),
        ("events", link_events as *const c_void, 0),
        ("read_bme280", link_read_bme280 as *const c_void, 2),
        ("close", link_close as *const c_void, 0),
        ("panic_probe", link_panic_probe as *const c_void, 0),
    ];
    for (name, function, arity) in methods {
        ruby_bridge::define_method_raw(class, name, function, arity);
    }
}
