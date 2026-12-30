//! Pluggable output for `vm-core`: the core never names `stdout`.
//!
//! A `VMCore` runs anywhere — a server, a browser tab, a test harness — and
//! none of those places is guaranteed to *have* a stdout. So no `vm-core`
//! code outside this module calls into I/O stdlib: the five output builtins
//! (`print`, `print_str`, `print_i64`, `write_i64`, `putchar`) write through
//! the [`SharedSink`] the composing program installed, and the only stdlib
//! touchpoint in the crate is [`StdoutSink`], used only when the composer
//! asks for it (the `VMCore::new()` default, preserving LANG83 behavior).
//!
//! The composer chooses:
//!
//! - [`StdoutSink`] — the process stdout, for CLIs and the default.
//! - [`VecSink`] — captures bytes into shared memory; tests and embedders
//!   read them back. Clone shares the buffer.
//! - [`NullSink`] — discards everything; for targets with no output at all.
//! - Anything else implementing [`OutputSink`] — a browser console bridge, a
//!   file, a socket. `vm-core` never knows.
//!
//! Sinks are behind `Arc<Mutex<..>>` because builtin handlers are
//! `Send + Sync + 'static` closures: the sink is shared between the registry
//! and whoever reads it back, across threads. A poisoned mutex yields its
//! inner guard rather than failing — output must never become an error
//! source of its own.
//!
//! ## Porting (no-std / hardware)
//!
//! The core (`dispatch.rs`, `int_ops.rs`, all handlers) touches only the
//! [`OutputSink`] trait — never a concrete sink, never an OS call. Everything
//! platform-specific in `vm-core` is inventoried here, in one place:
//!
//! | item | std-only piece | hardware port replacement |
//! |---|---|---|
//! | `SharedSink` | `std::sync::{Arc, Mutex}` | the target's lock (spinlock, critical section, or single-threaded cell — the trait needs no threads) |
//! | [`StdoutSink`] | `std::io::stdout` | dropped; the composer passes its own sink (UART, ring buffer, [`NullSink`]) |
//! | `BuiltinRegistry` maps | `std::collections::HashMap` | the target's map (or a sorted `Vec`; fewer than 40 names) |
//! | `String` / `Vec` / `Box` | `alloc` | a hardware allocator, or fixed buffers |
//!
//! Nothing else in `vm-core` names the outside world: no clock, no random,
//! no env, no filesystem, no threads, no statics. A hardware port
//! implements [`OutputSink`] for its device, swaps the four rows above, and
//! the dispatch loop compiles unchanged.

use std::io::{self, Write};
use std::sync::{Arc, Mutex};

/// What `vm-core` needs from the outside world to emit output: append bytes,
/// flush them. Nothing about files, consoles, or processes.
///
/// Reentrancy note: the VM holds the sink lock across `write_bytes` +
/// `flush`, and the lock is a non-reentrant `Mutex`. A sink that calls back
/// into the VM and emits on the same sink would self-deadlock — sinks must
/// treat these two calls as leaf operations that never re-enter.
pub trait OutputSink: Send + Sync {
    /// Append `bytes` to the sink. `Err` surfaces to the program as a typed
    /// `VMError::Custom("<builtin> write failed: ..")` — the fault-injection
    /// path the output tests drive with a failing sink.
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), String>;
    /// Flush buffered bytes. Same error contract as [`OutputSink::write_bytes`].
    fn flush(&mut self) -> Result<(), String>;
}

/// Shareable handle to a sink: what `VMCore` holds and what the output
/// builtins close over.
pub type SharedSink = Arc<Mutex<dyn OutputSink>>;

/// The process-stdout implementation. This struct is the *only* `vm-core`
/// code that names `stdout`; every other module goes through the trait.
pub struct StdoutSink;

impl OutputSink for StdoutSink {
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        io::stdout().write_all(bytes).map_err(|e| e.to_string())
    }

    fn flush(&mut self) -> Result<(), String> {
        io::stdout().flush().map_err(|e| e.to_string())
    }
}

/// Capture implementation: appends to shared memory. `Clone` shares the
/// buffer, so a test reads back exactly what the VM wrote.
#[derive(Clone, Default)]
pub struct VecSink {
    buf: Arc<Mutex<Vec<u8>>>,
}

impl VecSink {
    /// Everything written so far, in order. Recovers through a poisoned
    /// lock like every other reader: the spy must survive the same chaos
    /// the sink does, or observation itself becomes the failure.
    pub fn bytes(&self) -> Vec<u8> {
        self.buf
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }
}

impl OutputSink for VecSink {
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        match self.buf.lock() {
            Ok(mut g) => {
                g.extend_from_slice(bytes);
                Ok(())
            }
            Err(e) => {
                e.into_inner().extend_from_slice(bytes);
                Ok(())
            }
        }
    }

    fn flush(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Discard implementation: for targets with no output at all. Never fails.
pub struct NullSink;

impl OutputSink for NullSink {
    fn write_bytes(&mut self, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn flush(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Lock a shared sink without ever turning locking into an error: a
/// poisoned mutex hands over its guard — output must not fail because some
/// other thread panicked while writing. Kept crate-private and inlined at
/// the single call site (`write_through`): the guard never crosses a
/// function boundary, so no lifetime alias is needed.
pub(crate) fn lock_sink_for_write(
    sink: &SharedSink,
    f: impl FnOnce(&mut dyn OutputSink) -> Result<(), String>,
) -> Result<(), String> {
    let mut guard = sink.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut *guard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec_sink_captures_in_order_and_shares_through_clone() {
        let sink = VecSink::default();
        let mut writer = sink.clone();
        writer.write_bytes(b"ab").unwrap();
        writer.write_bytes(b"cd").unwrap();
        writer.flush().unwrap();
        assert_eq!(sink.bytes(), b"abcd");
    }

    #[test]
    fn null_sink_discards_and_never_fails() {
        let mut sink = NullSink;
        sink.write_bytes(b"anything").unwrap();
        sink.flush().unwrap();
    }

    #[test]
    fn stdout_sink_methods_run_without_failing() {
        // Zero-byte write and flush: exercises the std-only concrete
        // without printing anything into the test log.
        let mut sink = StdoutSink;
        sink.write_bytes(b"").unwrap();
        sink.flush().unwrap();
    }

    #[test]
    fn vec_sink_recovers_from_a_poisoned_lock() {
        let sink = VecSink::default();
        let buf = sink.buf.clone();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = buf.lock().unwrap();
            panic!("poison the mutex");
        }));
        assert!(buf.is_poisoned());
        // The recovery arm — not a failure: the write still lands.
        let mut writer = sink.clone();
        writer.write_bytes(b"ok").unwrap();
        assert_eq!(sink.bytes(), b"ok");
    }
}
