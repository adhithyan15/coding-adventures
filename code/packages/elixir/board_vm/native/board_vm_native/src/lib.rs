//! # board_vm_native — the BEAM's door into the one Board VM
//!
//! This library is loaded by `CodingAdventures.BoardVm.Native` with
//! `:erlang.load_nif/2`. It exports thin NIFs over the shared Rust Board VM
//! crates, so that Elixir and Erlang programs encode, validate, frame and run
//! Board VM programs with *the* implementation rather than a second one:
//!
//! ```text
//!   Elixir DSL / Asm / Board  ──terms──▶  this crate  ──Rust values──▶  board-vm-asm
//!                                                                       board-vm-ir
//!                                                                       board-vm-language-core
//!                                                                       board-vm-host
//!                                                                       board-vm-device + runtime
//! ```
//!
//! It is built on `erl-nif-bridge`, the repository's zero-dependency
//! declaration of the `erl_nif` C API: no Rustler and no OTP headers.
//!
//! ## The rule this file enforces: a NIF never takes the BEAM down
//!
//! A NIF runs inside the BEAM's own process. If it reads out of bounds,
//! unwinds a panic into C, or spins for a minute on a normal scheduler, the
//! whole virtual machine (every process, every supervisor) is at risk. So
//! every export goes through `guarded`:
//!
//! 1. the body reads its arguments through `terms`, which checks the shape
//!    and bounds of every term; a bad term is `Badarg` → `ArgumentError`;
//! 2. the body runs inside `catch_unwind`; a panic (which would be a bug in
//!    this crate or a dependency) becomes `{:error, :native_panic}`;
//! 3. functions whose work grows with their input, and every function that
//!    runs bytecode, are registered on the dirty CPU scheduler; the serial
//!    port functions (`serial`), which block on a device, on the dirty I/O
//!    scheduler.

#![allow(clippy::missing_safety_doc)]

mod bytecode;
mod serial;
mod sim;
mod terms;
mod wire;

use std::ffi::{c_char, c_int, c_uint, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Mutex;

#[cfg(windows)]
use erl_nif_bridge::win_dyn;
use erl_nif_bridge::{
    badarg, enif_open_resource_type, unwrap_resource, wrap_resource, ErlNifEntry, ErlNifEnv,
    ErlNifFunc, ErlNifResourceFlags, ErlNifResourceType, ERL_NIF_DIRTY_JOB_CPU_BOUND,
    ERL_NIF_DIRTY_JOB_IO_BOUND, ERL_NIF_MAJOR_VERSION, ERL_NIF_MINOR_VERSION, ERL_NIF_RT_CREATE,
    ERL_NIF_TERM,
};

use board_vm_virtual::VirtualBoard;
use serial::SerialResource;
use sim::SimResource;
use terms::*;

/// The resource type for virtual boards, opened once in `load`.
static SIM_TYPE: AtomicPtr<ErlNifResourceType> = AtomicPtr::new(ptr::null_mut());

/// The resource type for open serial ports, opened once in `load`.
static SERIAL_TYPE: AtomicPtr<ErlNifResourceType> = AtomicPtr::new(ptr::null_mut());

/// Run a NIF body with the safety net described in the module docs.
unsafe fn guarded(
    env: ErlNifEnv,
    argc: c_int,
    argv: *const ERL_NIF_TERM,
    arity: usize,
    body: unsafe fn(ErlNifEnv, &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM>,
) -> ERL_NIF_TERM {
    if argc < 0 || argc as usize != arity || (arity > 0 && argv.is_null()) {
        return badarg(env);
    }
    let args: &[ERL_NIF_TERM] = if arity == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(argv, arity)
    };
    match catch_unwind(AssertUnwindSafe(|| body(env, args))) {
        Ok(Ok(term)) => term,
        Ok(Err(Badarg)) => badarg(env),
        Err(panic) => {
            // Forgotten, not dropped: a payload's own `Drop` could panic too,
            // on the way into the BEAM.
            std::mem::forget(panic);
            error(env, make_atom(env, "native_panic"))
        }
    }
}

/// Declare an exported NIF: `extern "C"` wrapper → `guarded` → body.
macro_rules! nif {
    ($wrapper:ident, $arity:expr, $body:path) => {
        unsafe extern "C" fn $wrapper(
            env: ErlNifEnv,
            argc: c_int,
            argv: *const ERL_NIF_TERM,
        ) -> ERL_NIF_TERM {
            guarded(env, argc, argv, $arity, $body)
        }
    };
}

nif!(nif_assemble, 6, bytecode::assemble);
nif!(nif_validate, 3, bytecode::validate_nif);
nif!(nif_decode_module, 1, bytecode::decode_module);
nif!(nif_stack_effect, 1, bytecode::stack_effect_nif);
nif!(nif_encode_request, 2, wire::encode_request);
nif!(nif_decode_response, 1, wire::decode_response);
nif!(nif_encode_frame, 4, wire::encode_frame);
nif!(nif_sim_new, 1, sim_new);
nif!(nif_sim_exchange, 2, sim_exchange);
nif!(nif_sim_poll, 2, sim_poll);
nif!(nif_sim_link_time, 1, sim_link_time);
nif!(nif_sim_set_input, 3, sim_set_input);
nif!(nif_sim_hung, 1, sim_hung);
nif!(nif_sim_restart, 1, sim_restart);
nif!(nif_serial_open, 2, serial_open);
nif!(nif_serial_clear_input, 1, serial_clear_input);
nif!(nif_serial_write, 3, serial_write);
nif!(nif_serial_read, 3, serial_read);
nif!(nif_serial_close, 1, serial_close);
#[cfg(feature = "panic-probe")]
nif!(nif_panic_probe, 0, panic_probe);
#[cfg(feature = "panic-probe")]
nif!(nif_sim_poison_probe, 1, sim_poison_probe);
#[cfg(feature = "panic-probe")]
nif!(nif_serial_panic_arm, 1, serial_panic_arm);

// -- virtual-board NIFs ----------------------------------------------------------

unsafe fn sim_type() -> *mut ErlNifResourceType {
    SIM_TYPE.load(Ordering::SeqCst)
}

/// Borrow the board a resource term names, or `Badarg` for any other term.
unsafe fn sim_arg<'a>(env: ErlNifEnv, term: ERL_NIF_TERM) -> TermResult<&'a SimResource> {
    let rtype = sim_type();
    if rtype.is_null() {
        return Err(Badarg);
    }
    match unwrap_resource::<SimResource>(env, term, rtype) {
        Some(ptr) => Ok(&*ptr),
        None => Err(Badarg),
    }
}

/// Lock a board. A lock poisoned by an earlier panic stays refused: the
/// board's state may be half-updated, so it must not be used again.
unsafe fn with_board(
    env: ErlNifEnv,
    resource: &SimResource,
    f: impl FnOnce(&mut VirtualBoard) -> ERL_NIF_TERM,
) -> ERL_NIF_TERM {
    match resource.lock() {
        Ok(mut board) => f(&mut board),
        Err(_) => error(env, make_atom(env, "sim_poisoned")),
    }
}

unsafe fn sim_new(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let board = match sim::build(env, argv[0])? {
        Ok(board) => board,
        Err(reason) => return Ok(error(env, reason)),
    };
    let rtype = sim_type();
    if rtype.is_null() {
        return Ok(error(env, make_atom(env, "not_loaded")));
    }
    let board: SimResource = Mutex::new(board);
    Ok(ok(env, wrap_resource(env, rtype, board)))
}

unsafe fn sim_exchange(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let resource = sim_arg(env, argv[0])?;
    let bytes = get_binary(env, argv[1], sim::exchange_limit())?;
    Ok(with_board(env, resource, |board| {
        match board.exchange(bytes) {
            Ok(outcome) => ok(env, sim::outcome_term(env, &outcome)),
            Err(reason) => error(env, sim::refusal(env, reason, 0)),
        }
    }))
}

unsafe fn sim_link_time(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let resource = sim_arg(env, argv[0])?;
    Ok(with_board(env, resource, |board| {
        ok(env, sim::link_time(env, board))
    }))
}

unsafe fn sim_poll(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let resource = sim_arg(env, argv[0])?;
    let budget = get_u32(env, argv[1])?;
    Ok(with_board(env, resource, |board| {
        match sim::poll(env, board, budget) {
            Ok(slice) => ok(env, slice),
            Err(reason) => error(env, sim::refusal(env, reason, budget)),
        }
    }))
}

unsafe fn sim_set_input(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let resource = sim_arg(env, argv[0])?;
    let pin = get_u16(env, argv[1])?;
    let high = get_bool(env, argv[2])?;
    Ok(with_board(env, resource, |board| {
        match board.set_input(pin, high) {
            Ok(()) => make_atom(env, "ok"),
            Err(reason) => error(env, sim::set_input_error(env, reason)),
        }
    }))
}

/// Has a stuck bus hung the board? It then answers nothing until restarted.
unsafe fn sim_hung(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let resource = sim_arg(env, argv[0])?;
    Ok(with_board(env, resource, |board| {
        ok(env, make_bool(env, board.is_hung()))
    }))
}

/// The board's reset button: see `VirtualBoard::restart`.
unsafe fn sim_restart(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let resource = sim_arg(env, argv[0])?;
    Ok(with_board(env, resource, |board| {
        board.restart();
        make_atom(env, "ok")
    }))
}

/// A deliberate panic, exported so the tests can prove the safety net holds:
/// calling it must return `{:error, :native_panic}` and leave the BEAM up.
/// Built only for tests, as are the two probes below (the `panic-probe`
/// feature): a release NIF has no deliberate-panic entry point.
#[cfg(feature = "panic-probe")]
unsafe fn panic_probe(_env: ErlNifEnv, _argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    panic!("panic_probe: a deliberate panic to test catch_unwind")
}

/// A deliberate panic *while holding a board's lock*, so the tests can
/// prove the second line of defence: the panic is caught, and the board,
/// whose state a real panic could have left half-updated, is refused from
/// then on (`{:error, :sim_poisoned}`) instead of being used again.
#[cfg(feature = "panic-probe")]
unsafe fn sim_poison_probe(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let resource = sim_arg(env, argv[0])?;
    Ok(with_board(env, resource, |_board| {
        panic!("sim_poison_probe: a deliberate panic while the board is locked")
    }))
}

/// Make the named serial NIF (`"serial_open"`, `"serial_read"`, ...) panic
/// once.
#[cfg(feature = "panic-probe")]
unsafe fn serial_panic_arm(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
    let pending = serial::probe::arm(get_binary(env, argv[0], 32)?);
    Ok(make_atom(env, if pending { "pending" } else { "ok" }))
}

// -- serial-port NIFs ------------------------------------------------------------
//
// The bodies are in `serial`; these only supply the port resource type.

macro_rules! serial_body {
    ($name:ident) => {
        unsafe fn $name(env: ErlNifEnv, argv: &[ERL_NIF_TERM]) -> TermResult<ERL_NIF_TERM> {
            serial::$name(env, argv, SERIAL_TYPE.load(Ordering::SeqCst))
        }
    };
}

serial_body!(serial_open);
serial_body!(serial_clear_input);
serial_body!(serial_write);
serial_body!(serial_read);
serial_body!(serial_close);

// -- loading ------------------------------------------------------------------------

/// Drop a resource for its destructor, which the BEAM calls from C: a panic
/// that unwound out of it would take the whole VM down. There is no one to
/// answer to (the panic hook has printed it). The fields not yet dropped are
/// dropped while unwinding, so a port is still closed.
///
/// `name` is where the tests make the destructor panic.
unsafe fn drop_netted<T>(obj: *mut c_void, name: &str) {
    let dropped = catch_unwind(AssertUnwindSafe(|| {
        // The resource memory holds a `T` written by `wrap_resource`; drop it
        // in place (the BEAM frees the memory itself).
        ptr::drop_in_place(obj as *mut T);
        serial::probe::trip(name);
    }));
    if let Err(panic) = dropped {
        // Forgotten: its own `Drop` could panic too.
        std::mem::forget(panic);
    }
}

unsafe extern "C" fn sim_dtor(_env: ErlNifEnv, obj: *mut c_void) {
    drop_netted::<SimResource>(obj, "sim_dtor");
}

unsafe extern "C" fn serial_dtor(_env: ErlNifEnv, obj: *mut c_void) {
    // Dropping the resource closes the port, if `serial_close` has not.
    drop_netted::<SerialResource>(obj, "serial_dtor");
}

unsafe fn open_resource_types(env: ErlNifEnv) -> c_int {
    let mut tried: ErlNifResourceFlags = 0;
    let rtype = enif_open_resource_type(
        env,
        ptr::null(),
        c"board_vm_sim".as_ptr(),
        Some(sim_dtor),
        ERL_NIF_RT_CREATE,
        &mut tried,
    );
    if rtype.is_null() {
        return 1;
    }
    SIM_TYPE.store(rtype, Ordering::SeqCst);
    let serial = enif_open_resource_type(
        env,
        ptr::null(),
        c"board_vm_serial".as_ptr(),
        Some(serial_dtor),
        ERL_NIF_RT_CREATE,
        &mut tried,
    );
    if serial.is_null() {
        return 1;
    }
    SERIAL_TYPE.store(serial, Ordering::SeqCst);
    0
}

/// The BEAM's load callback, netted like every other entry from C: a panic
/// fails the load instead of taking the VM down.
unsafe extern "C" fn load(
    env: ErlNifEnv,
    _priv_data: *mut *mut c_void,
    _load_info: ERL_NIF_TERM,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| open_resource_types(env))).unwrap_or_else(|panic| {
        // Forgotten: its own `Drop` could panic too.
        std::mem::forget(panic);
        1
    })
}

const DIRTY: c_uint = ERL_NIF_DIRTY_JOB_CPU_BOUND;
/// For calls that block in the operating system rather than compute.
const DIRTY_IO: c_uint = ERL_NIF_DIRTY_JOB_IO_BOUND;

macro_rules! func {
    ($name:literal, $arity:literal, $f:ident, $flags:expr) => {
        ErlNifFunc {
            name: concat!($name, "\0").as_ptr() as *const c_char,
            arity: $arity,
            fptr: $f,
            flags: $flags,
        }
    };
}

/// The size of the table, which the entry below reports from the same number:
/// a function the count leaves out is silently `:not_loaded`.
const FUNC_COUNT: usize = if cfg!(feature = "panic-probe") {
    22
} else {
    19
};

/// `ErlNifFunc` holds raw pointers, so a static array of them needs a
/// wrapper that promises it is never mutated.
struct Funcs([ErlNifFunc; FUNC_COUNT]);
unsafe impl Sync for Funcs {}

static FUNCS: Funcs = Funcs([
    func!("assemble", 6, nif_assemble, DIRTY),
    func!("validate", 3, nif_validate, DIRTY),
    func!("decode_module", 1, nif_decode_module, DIRTY),
    func!("stack_effect", 1, nif_stack_effect, 0),
    // Dirty: a PROGRAM_BEGIN request computes a CRC-32 over the whole
    // module (up to 1 MiB), more than a normal scheduler should spend.
    func!("encode_request", 2, nif_encode_request, DIRTY),
    // Dirty: a peer controls this frame, and a 65 KB CAPS_REPORT or
    // RUN_REPORT of minimal entries takes ~5 ms to decode (measured in
    // security review round 2), past the ~1 ms normal-scheduler guideline.
    func!("decode_response", 1, nif_decode_response, DIRTY),
    func!("encode_frame", 4, nif_encode_frame, 0),
    func!("sim_new", 1, nif_sim_new, DIRTY),
    func!("sim_exchange", 2, nif_sim_exchange, DIRTY),
    func!("sim_poll", 2, nif_sim_poll, DIRTY),
    func!("sim_link_time", 1, nif_sim_link_time, DIRTY),
    func!("sim_set_input", 3, nif_sim_set_input, DIRTY),
    func!("sim_hung", 1, nif_sim_hung, DIRTY),
    func!("sim_restart", 1, nif_sim_restart, DIRTY),
    // Dirty I/O: each blocks in a system call, or waits for one that does.
    func!("serial_open", 2, nif_serial_open, DIRTY_IO),
    func!("serial_clear_input", 1, nif_serial_clear_input, DIRTY_IO),
    func!("serial_write", 3, nif_serial_write, DIRTY_IO),
    func!("serial_read", 3, nif_serial_read, DIRTY_IO),
    func!("serial_close", 1, nif_serial_close, DIRTY_IO),
    #[cfg(feature = "panic-probe")]
    func!("panic_probe", 0, nif_panic_probe, 0),
    // Dirty: it takes a board's lock, which a long exchange may hold.
    #[cfg(feature = "panic-probe")]
    func!("sim_poison_probe", 1, nif_sim_poison_probe, DIRTY),
    #[cfg(feature = "panic-probe")]
    func!("serial_panic_arm", 1, nif_serial_panic_arm, 0),
]);

struct EntryHolder(ErlNifEntry);
unsafe impl Sync for EntryHolder {}

static ENTRY: EntryHolder = EntryHolder(ErlNifEntry {
    major: ERL_NIF_MAJOR_VERSION,
    minor: ERL_NIF_MINOR_VERSION,
    name: c"Elixir.CodingAdventures.BoardVm.Native".as_ptr(),
    num_of_funcs: FUNC_COUNT as _,
    funcs: FUNCS.0.as_ptr(),
    load: Some(load),
    reload: None,
    upgrade: None,
    unload: None,
    vm_variant: c"beam.vanilla".as_ptr(),
    options: 0,
    sizeof_ErlNifResourceTypeInit: 0,
    min_erts: c"erts-13.0".as_ptr(),
});

/// The entry point the BEAM looks up in the library.
///
/// # Safety
///
/// Called by the BEAM only, once, while loading the library.
#[cfg(not(windows))]
#[no_mangle]
pub unsafe extern "C" fn nif_init() -> *const ErlNifEntry {
    &ENTRY.0
}

/// The Windows form: the BEAM passes its table of `enif_*` function pointers,
/// which must be stored before any NIF runs.
///
/// # Safety
///
/// Called by the BEAM only, once, while loading the library.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "C" fn nif_init(
    callbacks: *const win_dyn::TWinDynNifCallbacks,
) -> *const ErlNifEntry {
    win_dyn::win_init(callbacks);
    &ENTRY.0
}
