//! A simulated board two threads of a host language hold at once.

use std::sync::mpsc;
use std::time::Duration;

use board_vm_session::sim::{SharedSim, SimSession};

/// A second thread that asks while the first is about to panic never gets the
/// board. Whether it is already waiting for the lock or arrives after, the
/// answer is the same, so the test has no timing to get wrong; the sleep only
/// makes the waiting case the usual one.
#[test]
fn a_panic_closes_the_board_to_the_thread_waiting_for_it() {
    let board = SharedSim::new(SimSession::open("sim://").unwrap());
    let (inside, entered) = mpsc::channel();
    std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            board.with(|_| -> Result<(), String> {
                inside.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(50));
                panic!("boom")
            })
        });
        entered.recv().unwrap();
        let second = scope.spawn(|| board.with(|session| Ok(session.profile())));
        let panicked = first.join().unwrap().unwrap_err();
        assert!(panicked.starts_with("native_panic"), "{panicked}");
        assert_eq!(
            second.join().unwrap(),
            Err("the simulated board is closed".to_owned())
        );
    });
    assert!(!board.is_open());
}
