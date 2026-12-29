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

use board_vm_session::sim::{SharedSim, SimSession};
use board_vm_session::transport::EventSource;
use ruby_bridge::VALUE;

use crate::rb_u8;
use crate::serial_link::{finish, runtime_error, string, text, without_gvl, Stop};

/// The Rust data behind one `Native::SimLink`.
struct Handle {
    board: SharedSim,
}

impl Handle {
    /// Run `work` on the open board with the global lock released. A run is
    /// bounded by the virtual board's budget ceiling.
    ///
    /// A panic must not cross the C ABI, where it would abort the process:
    /// [`SharedSim`] makes it an error and closes the board, which may be half
    /// changed, before any other thread can reach it.
    fn with_board<T>(
        &self,
        work: impl FnOnce(&mut SimSession) -> Result<T, String>,
    ) -> Result<T, Stop> {
        without_gvl(|| self.board.with(work))?.map_err(|message| runtime_error(&message))
    }
}

/// The collector runs this, from C: a panic while the board is dropped must
/// not leave it. Closing drops the board inside the net.
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.board.close();
    }
}

unsafe fn link_alloc(klass: VALUE) -> VALUE {
    ruby_bridge::wrap_data(
        klass,
        Handle {
            board: SharedSim::default(),
        },
    )
}

fn handle<'a>(value: VALUE) -> &'a Handle {
    // SAFETY: the methods below are defined only on the class whose
    // allocator wraps a `Handle`.
    unsafe { ruby_bridge::unwrap_data::<Handle>(value) }
}

/// `open(endpoint)`: a new virtual board.
fn link_open(self_val: VALUE, endpoint: VALUE) -> VALUE {
    let endpoint = string(endpoint, false);
    let link = handle(self_val);
    let outcome = (|| {
        let endpoint = text(endpoint, "endpoint")?;
        without_gvl(move || link.board.open(&endpoint))?
            .map_err(|message| runtime_error(&message))?;
        Ok(ruby_bridge::nil_value())
    })();
    finish(outcome)
}

/// `describe`: `[profile, label, board_id]`.
fn link_describe(self_val: VALUE) -> VALUE {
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
fn link_transact(self_val: VALUE, frame: VALUE) -> VALUE {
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
fn link_events(self_val: VALUE) -> VALUE {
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
fn link_read_bme280(self_val: VALUE, bus: VALUE, address: VALUE) -> VALUE {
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
/// can prove the net: it must raise, and the process must live. Built only
/// for tests (the `panic-probe` feature).
#[cfg(feature = "panic-probe")]
fn link_panic_probe(self_val: VALUE) -> VALUE {
    let outcome = handle(self_val)
        .with_board(|_| -> Result<(), String> { panic!("sim panic_probe: a deliberate panic") })
        .map(|()| ruby_bridge::nil_value());
    finish(outcome)
}

/// `close`: forget the board. Safe to call twice.
fn link_close(self_val: VALUE) -> VALUE {
    let link = handle(self_val);
    let outcome = (|| {
        without_gvl(|| link.board.close())?.map_err(|message| runtime_error(&message))?;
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
    allocator!(class, "SimLink", link_alloc);
    method!(class, "SimLink", "open", link_open, (endpoint));
    method!(class, "SimLink", "describe", link_describe, ());
    method!(class, "SimLink", "transact", link_transact, (frame));
    method!(class, "SimLink", "events", link_events, ());
    method!(class, "SimLink", "read_bme280", link_read_bme280, (bus, address));
    method!(class, "SimLink", "close", link_close, ());
    #[cfg(feature = "panic-probe")]
    method!(class, "SimLink", "panic_probe", link_panic_probe, ());
}
