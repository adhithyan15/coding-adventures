//! # A count of the work the front end does, for the tests
//!
//! A wall-clock limit fails on a loaded machine and says nothing about the
//! compiler, and a count of allocations does not see a loop that allocates
//! nothing. So the places where the front end spends its time say so: a scan
//! of the source, the tokens or a sequence of steps, a visit of a parse tree
//! node or a step, a step of the split check. A test reads the total
//! (`observe::steps`) and bounds it by the size of the source.
//!
//! ```text
//!   scan(source)      tick(source.len())
//!   for step in ...   tick(1)
//! ```
//!
//! **What it cannot see.** It counts only the calls below. A new loop that
//! does not call [`tick`], and calls nothing that does, is invisible to it,
//! and so are the shared lexer and parser and the VM's own checks. The tests'
//! liveness watchdog catches such a loop only if it does not end.
//!
//! Without the `observe` feature, which only the crate's own tests turn on,
//! [`tick`] does nothing and there is no counter. The counter is per thread,
//! so tests running beside each other do not count one another.

#[cfg(feature = "observe")]
thread_local! {
    static DONE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Say that `n` steps of work are about to be done.
#[inline]
pub(crate) fn tick(n: usize) {
    #[cfg(feature = "observe")]
    let _ = DONE.try_with(|done| done.set(done.get().saturating_add(n as u64)));
    #[cfg(not(feature = "observe"))]
    let _ = n;
}

/// The steps counted on this thread so far.
#[cfg(feature = "observe")]
pub(crate) fn done() -> u64 {
    DONE.with(std::cell::Cell::get)
}
