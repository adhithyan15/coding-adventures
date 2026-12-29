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
//! ## Errors the body raises itself
//!
//! `lua_error` is a `longjmp`, and a body may use it to leave through the
//! trampoline. That is sound only because no frame it jumps over in this file
//! holds anything that needs dropping. Keep it so.

use std::any::Any;
use std::ffi::c_int;
use std::panic::{catch_unwind, AssertUnwindSafe};

use lua_bridge::{lua_State, lua_error, push_str};

/// The longest panic text, in characters before escaping, that an error keeps.
const DETAIL_LIMIT: usize = 160;

/// Run a function's body, raising a Lua error if it panics.
pub(crate) unsafe fn run(state: *mut lua_State, name: &str, body: impl FnOnce() -> c_int) -> c_int {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        probe::trip(name);
        body()
    }));
    let results = match outcome {
        Ok(results) => Some(results),
        Err(panic) => {
            // The message is copied onto Lua's stack, and every Rust value
            // here dropped, before the jump below.
            let why = escaped(panic.as_ref());
            // Forgotten, not dropped: a payload's own `Drop` could panic too,
            // on the way into Lua.
            std::mem::forget(panic);
            push_str(state, &format!("native_panic: {name} panicked: {why}"));
            None
        }
    };
    match results {
        Some(results) => results,
        None => lua_error(state),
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
