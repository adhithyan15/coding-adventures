//! The net: the one place the module's functions are made.
//!
//! A panic that unwinds out of an `extern "C"` function does not raise in Lua,
//! it aborts the whole interpreter. So no function is handed to Lua directly.
//! Every body is an ordinary Rust `unsafe fn`, and [`entry!`] is what turns it
//! into a row of the function table, wrapped in a trampoline:
//!
//! ```text
//!  Lua ──> trampoline (extern "C") ──> net::run(name) ──> body
//!   error("native_panic: name panicked: ...") <──── a panic
//! ```
//!
//! `luaL_Reg.func` takes only an `extern "C"` function, and a body is not one,
//! so writing `Some(lua_body)` in the table does not compile.
//! `tests/test_net.lua` refuses one made elsewhere, and makes every function
//! of the table panic.
//!
//! ## PUC Lua only
//!
//! The reference implementation raises errors with `longjmp`, which passes a
//! `catch_unwind` by. LuaJIT raises them as foreign exceptions on several
//! platforms, and Rust's `catch_unwind` aborts the process when one reaches
//! it: every ordinary error from a body would do that. LuaJIT is not
//! supported.
//!
//! ## Errors: raised here, and nowhere else
//!
//! `lua_error` is a `longjmp`: it leaves a Rust function without running a
//! destructor, so a `Vec` or `String` alive at that moment is lost, and the
//! jump is undefined behaviour in Rust's terms. A caller chooses the size of
//! those values. So no body raises: it returns [`Raise`], its values are
//! dropped as it returns, and [`run`] raises with nothing left alive. The
//! same goes for what raises from inside Lua's API: bodies use neither
//! `luaL_check*`, nor anything that runs a metamethod (`lua_getfield`,
//! `lua_setfield`, `lua_compare`, `luaL_tolstring`, ...): tables are read and
//! built raw, and a table argument with a metatable is refused.
//! `tests/test_net.lua` refuses all of these outside this file.
//!
//! What is left: a push can raise when Lua cannot allocate, which no caller's
//! argument brings about short of exhausting the machine.

use std::any::Any;
use std::ffi::c_int;
use std::panic::{catch_unwind, AssertUnwindSafe};

use lua_bridge::{lua_State, lua_error, push_str};

/// The longest panic text, in characters before escaping, that an error keeps.
const DETAIL_LIMIT: usize = 160;

/// Why a function raises: the Lua error's message.
pub(crate) struct Raise(pub(crate) String);

/// What a body may return: how many results it pushed, or why to raise.
pub(crate) trait Outcome {
    fn outcome(self) -> Result<c_int, Raise>;
}

impl Outcome for c_int {
    fn outcome(self) -> Result<c_int, Raise> {
        Ok(self)
    }
}

impl Outcome for Result<c_int, Raise> {
    fn outcome(self) -> Result<c_int, Raise> {
        self
    }
}

/// Run a function's body, then raise what it returned, or what it panicked
/// with. This is the one place the module raises.
pub(crate) unsafe fn run<T: Outcome>(
    state: *mut lua_State,
    name: &str,
    body: impl FnOnce() -> T,
) -> c_int {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        probe::trip(name);
        body().outcome()
    }))
    .unwrap_or_else(|panic| {
        let why = escaped(panic.as_ref());
        // Forgotten, not dropped: a payload's own `Drop` could panic too,
        // on the way into Lua.
        std::mem::forget(panic);
        Err(Raise(format!("native_panic: {name} panicked: {why}")))
    });
    match outcome {
        Ok(results) => results,
        Err(Raise(message)) => {
            // Copied onto Lua's stack, and dropped, before the jump.
            push_str(state, &message);
            drop(message);
            lua_error(state)
        }
    }
}

/// The text of a panic as printable ASCII, cut short: it may quote bytes a
/// board sent.
fn escaped(panic: &(dyn Any + Send)) -> String {
    let text = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("no message");
    text.chars()
        .take(DETAIL_LIMIT)
        .flat_map(char::escape_default)
        .collect()
}

/// `entry!("name", body)`: the table row Lua calls `name`, running `body`
/// inside the net.
macro_rules! entry {
    ($name:literal, $body:path) => {{
        unsafe extern "C" fn netted(state: *mut lua_bridge::lua_State) -> std::ffi::c_int {
            // SAFETY: Lua's state, handed on unchanged.
            unsafe { $crate::net::run(state, $name, || $body(state)) }
        }
        lua_bridge::luaL_Reg {
            name: concat!($name, "\0").as_ptr() as *const std::ffi::c_char,
            func: Some(netted),
        }
    }};
}

/// A deliberate panic at a named function, so that the tests can show what Lua
/// sees. Without the `panic-probe` feature [`probe::trip`] does nothing and
/// nothing can arm it.
pub(crate) mod probe {
    #[cfg(feature = "panic-probe")]
    static ARMED: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

    /// Make the next [`trip`] of `name` panic.
    #[cfg(feature = "panic-probe")]
    pub(crate) fn arm(name: &str) {
        let mut armed = ARMED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *armed = name.to_owned();
    }

    #[inline]
    pub(crate) fn trip(name: &str) {
        #[cfg(feature = "panic-probe")]
        {
            let mut armed = ARMED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *armed == name {
                armed.clear();
                drop(armed);
                panic!("panic probe at {name}");
            }
        }
        #[cfg(not(feature = "panic-probe"))]
        let _ = name;
    }
}
