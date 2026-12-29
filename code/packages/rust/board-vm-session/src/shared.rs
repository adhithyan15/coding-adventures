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

use std::any::Any;
use std::sync::{Mutex, PoisonError};

/// Run `work`, turning a panic into the error `message`.
pub fn contain<T>(message: &str, work: impl FnOnce() -> T) -> Result<T, String> {
    // What `work` borrows is thrown away on failure by the callers, so no
    // broken state is observed afterwards.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).map_err(|_| message.to_owned())
}

/// The longest panic text, in characters before escaping, that an error keeps.
const DETAIL_LIMIT: usize = 160;

/// The net for an entry point itself: every function a host language can call
/// runs inside this, at the one place its extension builds its function table.
///
/// ```text
///  Ruby / Python ──> trampoline ──> enter(name, body)
///                                     probe::trip(name)   (test builds only)
///                                     body()
///                    error <──────── "native_panic: name panicked: why"
/// ```
///
/// [`Shared`] already nets the work on a held value, and closes it. This is
/// the outer net for everything else: argument conversion, frame building,
/// decoding, discovery. The panic text is escaped to printable ASCII and cut
/// short, because it may quote bytes a board sent.
///
/// The probe is tripped here, under the entry's own name, so that a test can
/// make *every* exported entry panic and so show that each one is netted.
pub fn enter<T>(name: &str, work: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        probe::trip(name);
        work()
    }))
    .map_err(|panic| {
        let why = escaped_panic(panic.as_ref());
        format!("native_panic: {name} panicked: {why}")
    })
}

/// The text of a panic, safe to put in an error message.
fn escaped_panic(panic: &(dyn Any + Send)) -> String {
    // `panic!` gives one of these two; anything else has no text to show.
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
    ///
    /// The holder's lock is not reentrant: a `with` (or `inspect`, `is_open`,
    /// `close`, `replace_with`) on the *same* holder from inside `work`, or
    /// from inside [`Held::discard`], waits for itself for ever. Nothing does
    /// that today. `work` is always Rust library code on the value it is
    /// handed: it has no reference to the holder, and the extensions call into
    /// no host-language code (which could call back) while it runs. Keep it so.
    pub fn with<R>(&self, work: impl FnOnce(&mut T) -> Result<R, String>) -> Result<R, String> {
        let mut slot = self.0.lock().map_err(|_| T::CLOSED.to_owned())?;
        Self::run(&mut slot, work)
    }

    /// [`Shared::with`] once the lock is held.
    fn run<R>(
        slot: &mut Option<T>,
        work: impl FnOnce(&mut T) -> Result<R, String>,
    ) -> Result<R, String> {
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
    ///
    /// The check and the question happen under one lock, so a `close` on
    /// another thread cannot come between them and turn the answer `None`
    /// into an error. The same reentrancy rule as [`Shared::with`] applies.
    pub fn inspect<R>(&self, ask: impl FnOnce(&mut T) -> R) -> Result<Option<R>, String> {
        // A poisoned lock reads as closed, as it does everywhere else.
        let Ok(mut slot) = self.0.lock() else {
            return Ok(None);
        };
        if slot.is_none() {
            return Ok(None);
        }
        Self::run(&mut slot, |value| Ok(ask(value))).map(Some)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A value whose disposal fails too: the worst case for the net.
    struct Fragile;

    impl Held for Fragile {
        const CLOSED: &'static str = "closed";
        const PANICKED: &'static str = "panicked";

        fn discard(self) {
            panic!("discard fails as well");
        }
    }

    #[test]
    fn a_panic_in_discard_is_contained_and_the_first_panic_is_reported() {
        let shared = Shared::new(Fragile);
        let outcome = shared.with(|_| -> Result<(), String> { panic!("the work fails") });
        assert_eq!(outcome, Err("panicked".to_owned()));
        // The lock was not poisoned, and the value is gone.
        assert_eq!(shared.with(|_| Ok(())), Err("closed".to_owned()));
        assert!(!shared.is_open());
        assert_eq!(shared.close(), Ok(()));
    }

    #[test]
    fn a_panic_in_inspect_discards_the_value_the_same_way() {
        let shared = Shared::new(Fragile);
        let outcome = shared.inspect(|_| -> u8 { panic!("the question fails") });
        assert_eq!(outcome, Err("panicked".to_owned()));
        assert_eq!(shared.inspect(|_| 1), Ok(None));
    }

    /// With the check and the question under two locks, a close between them
    /// made `inspect` answer "closed" as an error. One thread opens and
    /// closes the holder without rest while this one asks.
    #[test]
    fn inspect_never_fails_because_another_thread_closed_the_holder() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let shared = Shared::new(Fragile);
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    shared.close().unwrap();
                    shared.replace_with(|| Ok(Fragile)).unwrap();
                }
            });
            let wrong = (0..200_000)
                .map(|_| shared.inspect(|_| 1))
                .find(Result::is_err);
            // Stop the other thread before asserting: a failed assertion
            // inside the scope would otherwise wait for it for ever.
            done.store(true, Ordering::Relaxed);
            assert_eq!(wrong, None);
        });
    }

    #[test]
    fn enter_passes_a_result_through() {
        assert_eq!(enter("entry", || 7), Ok(7));
    }

    #[test]
    fn enter_names_the_entry_and_escapes_the_panic_text() {
        let message = enter("decode", || -> u8 { panic!("bad byte\0\n\u{1b}[31m") }).unwrap_err();
        assert_eq!(
            message,
            "native_panic: decode panicked: bad byte\\u{0}\\n\\u{1b}[31m"
        );
    }

    #[test]
    fn enter_cuts_a_long_panic_text_and_takes_one_without_text() {
        let long = "x".repeat(10_000);
        let message = enter("e", || -> u8 { panic!("{long}") }).unwrap_err();
        assert!(message.len() < 200, "{}", message.len());
        let other = enter("e", || -> u8 { std::panic::panic_any(5_u8) }).unwrap_err();
        assert_eq!(other, "native_panic: e panicked: no message");
    }
}
