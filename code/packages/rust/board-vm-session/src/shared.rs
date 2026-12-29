//! Something a host language holds, behind a net for panics.
//!
//! The Python and Ruby extensions are entered through a C ABI. A panic that
//! unwinds into it does not raise: it aborts the whole interpreter. So every
//! entry runs its Rust work inside [`contain`], and the thing it works on (a
//! simulated board, a serial link) is held in a [`Shared`], which throws it
//! away when a panic may have left it half changed.
//!
//! ```text
//!  thread A   lock ── work ── panic ── take the value ── unlock
//!  thread B          waits ...................................... lock ── closed
//! ```
//!
//! The value is taken *before the lock is let go*, so a thread already waiting
//! finds it closed, never broken. A poisoned lock (a panic that got past the
//! net) reads as closed too: the value is never recovered from one.

use std::sync::{Mutex, PoisonError};

/// Run `work`, turning a panic into the error `message`.
pub fn contain<T>(message: &str, work: impl FnOnce() -> T) -> Result<T, String> {
    // What `work` borrows is thrown away on failure by the callers, so no
    // broken state is observed afterwards.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).map_err(|_| message.to_owned())
}

/// What a [`Shared`] can hold, and what it says when it cannot be used.
pub trait Held: Sized {
    /// Said when there is nothing to work on.
    const CLOSED: &'static str;
    /// Said by the call that panicked.
    const PANICKED: &'static str;

    /// Throw away a value a panic may have left half changed. It must not
    /// wait: a quiet close of a broken link could wait for ever.
    fn discard(self) {}
}

/// A value that several threads of a host language can hold, or nothing.
#[derive(Debug)]
pub struct Shared<T>(pub(crate) Mutex<Option<T>>);

impl<T> Default for Shared<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T: Held> Shared<T> {
    /// Hold `value`.
    pub fn new(value: T) -> Self {
        Self(Mutex::new(Some(value)))
    }

    /// Throw away whatever is held, then hold what `make` gives. A poisoned
    /// lock is cleared here and only here: the old value is gone first. A
    /// failure, a panic included, leaves nothing held.
    pub fn replace_with(&self, make: impl FnOnce() -> Result<T, String>) -> Result<(), String> {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Inside the net: dropping a value is its code too.
        contain(T::PANICKED, || *slot = None)?;
        self.0.clear_poison();
        *slot = Some(contain(T::PANICKED, make)??);
        Ok(())
    }

    /// Run `work` on the held value.
    pub fn with<R>(&self, work: impl FnOnce(&mut T) -> Result<R, String>) -> Result<R, String> {
        let mut slot = self.0.lock().map_err(|_| T::CLOSED.to_owned())?;
        let value = slot.as_mut().ok_or_else(|| T::CLOSED.to_owned())?;
        contain(T::PANICKED, || work(value)).unwrap_or_else(|panic| {
            // Discarding a half-changed value may panic as well; what is
            // reported is the first panic.
            if let Some(value) = slot.take() {
                let _ = contain(T::PANICKED, || value.discard());
            }
            Err(panic)
        })
    }

    /// Ask the held value something: `None` when nothing is held. Unlike
    /// [`Shared::with`], an empty holder is an answer, not an error.
    pub fn inspect<R>(&self, ask: impl FnOnce(&mut T) -> R) -> Result<Option<R>, String> {
        if !self.is_open() {
            return Ok(None);
        }
        self.with(|value| Ok(ask(value))).map(Some)
    }

    pub fn is_open(&self) -> bool {
        self.0.lock().is_ok_and(|slot| slot.is_some())
    }

    /// Let go of the value, waiting for a call in progress. Safe to call twice.
    pub fn close(&self) -> Result<(), String> {
        self.close_with(drop)
    }

    /// As [`Shared::close`], ending the value with `end`. It is no longer
    /// held whether or not `end` panics.
    pub fn close_with(&self, end: impl FnOnce(T)) -> Result<(), String> {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let value = slot.take();
        contain(T::PANICKED, || value.map_or((), end))
    }

    /// The value, for a finaliser that has the only reference.
    pub fn take(&mut self) -> Option<T> {
        self.0
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

/// A deliberate panic at a named entry point, so that an extension's tests can
/// show what the language sees. Without the `panic-probe` feature [`trip`]
/// does nothing and nothing can arm it.
///
/// [`trip`]: probe::trip
pub mod probe {
    #[cfg(feature = "panic-probe")]
    static ARMED: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

    /// Make the next [`trip`] of `entry` panic.
    #[cfg(feature = "panic-probe")]
    pub fn arm(entry: &str) {
        let mut armed = ARMED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *armed = entry.to_owned();
    }

    /// An entry point calls this inside its net.
    #[inline]
    pub fn trip(entry: &str) {
        #[cfg(feature = "panic-probe")]
        {
            let mut armed = ARMED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *armed == entry {
                armed.clear();
                drop(armed);
                panic!("panic probe at {entry}");
            }
        }
        #[cfg(not(feature = "panic-probe"))]
        let _ = entry;
    }
}
