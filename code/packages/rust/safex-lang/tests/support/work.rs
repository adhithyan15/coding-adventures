//! Two guards a test puts around work, neither of which judges how long the
//! work took on this machine.
//!
//! - [`counted`] bounds the **steps** the front end counted
//!   (`safex_lang::observe::steps`) by the size of the source. The count is
//!   the same on any machine.
//! - [`watched`] is only a backstop: work that never ends, in a loop that
//!   counts nothing, fails the test instead of hanging it for ever.

// Each test binary uses a part of this file.
#![allow(dead_code)]

use safex_lang::{observe, LoadError, ModuleId, ModuleLoader, Modules};
use std::cell::Cell;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::Duration;

/// Steps allowed for each byte of source. Reading, parsing and checking a
/// source is linear in it: the hostile sources past 1,000 bytes here count at
/// most 35 a byte.
pub const PER_BYTE: u64 = 64;
/// And for any source, however small. Snippets written out, patterns beside
/// one another and the split check can cost far more than their source (up to
/// 143 a byte here); all three are bounded by the compiler's own budgets. The
/// most any test here counts in one call is about 1.6 million, so this is
/// 2.5 times that. The price is that quadratic work on a small source stays
/// under the bound: it is the large sources that show it.
pub const BASE: u64 = 4_000_000;

/// The most steps the front end may count on `bytes` of source.
pub fn bound(bytes: usize) -> u64 {
    BASE + PER_BYTE * bytes as u64
}

/// Run `work` on `bytes` of source, and hold it to [`bound`].
pub fn counted<R>(what: &str, bytes: usize, work: impl FnOnce() -> R) -> R {
    let (result, steps) = observe::steps(work);
    held(what, bytes, steps);
    result
}

/// Hold `steps` counted on `bytes` of source to [`bound`].
pub fn held(what: &str, bytes: usize, steps: u64) {
    assert!(
        steps <= bound(bytes),
        "{what}: {steps} steps on {bytes} bytes of source, more than {}",
        bound(bytes)
    );
}

/// The bytes a loader handed out: a module is source too, so its bytes count
/// towards the bound beside the file's.
pub struct Tally<'a> {
    inner: Option<&'a dyn ModuleLoader>,
    pub bytes: Cell<usize>,
}

impl ModuleLoader for Tally<'_> {
    fn load(&self, id: &ModuleId, max_bytes: usize) -> Result<Vec<u8>, LoadError> {
        let loaded = self
            .inner
            .map_or(Err(LoadError::NotFound), |l| l.load(id, max_bytes));
        if let Ok(bytes) = &loaded {
            self.bytes.set(self.bytes.get() + bytes.len());
        }
        loaded
    }
}

/// Run `work` on `source` and whatever it loads, and hold it to [`bound`].
pub fn counted_modules<R>(
    what: &str,
    source: &str,
    modules: &Modules<'_>,
    work: impl FnOnce(&Modules<'_>) -> R,
) -> R {
    let tally = Tally {
        inner: modules.loader,
        bytes: Cell::new(0),
    };
    // With no loader at all an import stays refused as it was.
    let wrapped = Modules {
        loader: modules.loader.map(|_| &tally as &dyn ModuleLoader),
        lock: modules.lock,
    };
    let (result, steps) = observe::steps(|| work(&wrapped));
    held(what, source.len() + tally.bytes.get(), steps);
    result
}

/// How long a test may run before it is taken to be stuck. Far above anything
/// a loaded build machine needs.
pub const STUCK: Duration = Duration::from_secs(600);

/// Run `work` on a helper thread, and fail if it has not ended in [`STUCK`].
/// The thread is left behind then; the failing test binary ends it.
pub fn watched(work: impl FnOnce() + Send + 'static) {
    let (ended, wait) = channel();
    let helper = std::thread::spawn(move || {
        work();
        let _ = ended.send(());
    });
    match wait.recv_timeout(STUCK) {
        Err(RecvTimeoutError::Timeout) => panic!("stuck: not ended after {STUCK:?}"),
        // It sent, or it panicked and dropped the sender.
        _ => {
            if let Err(payload) = helper.join() {
                std::panic::resume_unwind(payload);
            }
        }
    }
}
