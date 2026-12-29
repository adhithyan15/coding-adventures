//! What a holder does when the work on it panics.

use std::sync::atomic::{AtomicU32, Ordering};

use board_vm_session::shared::{Held, Shared};

static DISCARDED: AtomicU32 = AtomicU32::new(0);

struct Value(u8);

impl Held for Value {
    const CLOSED: &'static str = "closed";
    const PANICKED: &'static str = "panicked";

    fn discard(self) {
        DISCARDED.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn a_panic_at_any_door_is_an_error_and_leaves_nothing_held() {
    let shared = Shared::new(Value(1));
    assert_eq!(shared.with(|value| Ok(value.0)), Ok(1));
    let outcome: Result<(), String> = shared.with(|_| panic!("boom"));
    assert_eq!(outcome, Err("panicked".to_owned()));
    assert_eq!(
        DISCARDED.load(Ordering::SeqCst),
        1,
        "discarded, not just dropped"
    );
    assert!(!shared.is_open());
    assert_eq!(shared.with(|_| Ok(())), Err("closed".to_owned()));
    assert_eq!(shared.inspect(|value| value.0), Ok(None));

    shared.replace_with(|| Ok(Value(2))).unwrap();
    assert_eq!(shared.inspect(|value| value.0), Ok(Some(2)));
    assert_eq!(
        shared.replace_with(|| panic!("boom")),
        Err("panicked".to_owned())
    );
    assert!(
        !shared.is_open(),
        "the old value is gone before the new one"
    );

    shared.replace_with(|| Ok(Value(3))).unwrap();
    assert_eq!(
        shared.inspect(|_| -> () { panic!("boom") }),
        Err("panicked".to_owned())
    );
    assert!(!shared.is_open());

    shared.replace_with(|| Ok(Value(4))).unwrap();
    assert_eq!(
        shared.close_with(|_| panic!("boom")),
        Err("panicked".to_owned())
    );
    assert!(!shared.is_open());
    assert_eq!(shared.close(), Ok(()), "closing twice is safe");
}
