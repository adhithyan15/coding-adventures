//! `Shared` under two threads. Here, not beside the code, because the test
//! starts a thread and the library itself has no capability to.

use std::sync::atomic::{AtomicBool, Ordering};

use board_vm_session::shared::{Held, Shared};

struct Plain;

impl Held for Plain {
    const CLOSED: &'static str = "closed";
    const PANICKED: &'static str = "panicked";
}

/// With the check and the question under two locks, a close between them made
/// `inspect` answer "closed" as an error. One thread opens and closes the
/// holder without rest while this one asks.
#[test]
fn inspect_never_fails_because_another_thread_closed_the_holder() {
    let shared = Shared::new(Plain);
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                shared.close().unwrap();
                shared.replace_with(|| Ok(Plain)).unwrap();
            }
        });
        let wrong = (0..200_000)
            .map(|_| shared.inspect(|_| 1))
            .find(Result::is_err);
        // Stop the other thread before asserting: a failed assertion inside
        // the scope would otherwise wait for it for ever.
        done.store(true, Ordering::Relaxed);
        assert_eq!(wrong, None);
    });
}
