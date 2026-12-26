//! Expiry in batches.

use idempotency_store::{Fingerprint, Key, Note, Op, Outcome, Retention, Table};

fn key(n: u8) -> Key {
    Key::new(&[n]).unwrap()
}

/// `limit` bounds one batch.
#[test]
fn expiry_comes_in_batches_no_larger_than_asked() {
    let mut table = Table::new(Retention {
        max_entries: 16,
        max_completed: 1,
        max_age: Some(10),
        min_age: None,
    });
    for n in 0..6 {
        let begin = Op::Begin {
            key: key(n),
            fp: Fingerprint([0; 32]),
            note: Note::empty(),
        };
        table.replay(&begin).unwrap();
    }
    for n in 0..3 {
        let done = Op::Complete {
            key: key(n),
            fp: Fingerprint([0; 32]),
            outcome: Outcome::empty(),
            at: Some(0),
        };
        table.replay(&done).unwrap();
    }
    for limit in 0..8 {
        assert!(table.expire_ops(Some(100), limit).len() <= limit);
    }
    // The three completed ones, and never one still in progress.
    assert_eq!(table.expire_ops(Some(100), usize::MAX).len(), 3);
    assert_eq!(table.expire_ops(Some(100), 2).len(), 2);
}
