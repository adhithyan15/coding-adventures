//! # Disposing of a panic payload safely
//!
//! The fuzz and property engines run code they do not trust, and turn a panic
//! in that code into a finding. Catching the panic is one `catch_unwind`. What
//! is easy to miss is the *payload* that comes back:
//!
//! ```text
//!   panic_any(Bomb)          the target panics with a value of its own type
//!   catch_unwind -> Err(p)   the engine now owns p
//!   drop(p)                  Bomb::drop panics: the harness that had just
//!                            caught the first panic dies of the second
//! ```
//!
//! `panic_any` accepts any type, so a destructor like that is always possible.
//! [`drop_contained`] is the one place such a value is dropped.
//!
//! This module never touches the process panic hook (CI-S16 rule RS1: it is
//! global state the engine does not own). The hook therefore still runs for
//! every captured panic.

use std::panic::{catch_unwind, AssertUnwindSafe};

/// Drop a value whose destructor is not trusted. `panic_any` accepts any type,
/// including one whose `Drop` panics; dropping such a payload in the open would
/// end the harness that had just caught it.
pub(crate) fn drop_contained<T>(value: T) {
    if let Err(second) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
        // The second payload could be another bomb. Leaking it is the only
        // step that cannot start the cycle again.
        std::mem::forget(second);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_value_whose_destructor_panics_is_contained() {
        /// Panics when dropped, with a payload that panics when dropped, and
        /// so on `self.0` times.
        struct Bomb(u8);
        impl Drop for Bomb {
            fn drop(&mut self) {
                if self.0 > 0 {
                    std::panic::panic_any(Bomb(self.0 - 1));
                }
            }
        }
        drop_contained(Bomb(3));
        drop_contained(Box::new(Bomb(1)) as Box<dyn std::any::Any + Send>);
    }

    #[test]
    fn an_ordinary_value_is_simply_dropped() {
        struct Flag<'a>(&'a Cell<bool>);
        impl Drop for Flag<'_> {
            fn drop(&mut self) {
                self.0.set(true);
            }
        }
        let dropped = Cell::new(false);
        drop_contained(Flag(&dropped));
        assert!(dropped.get());
    }
}
