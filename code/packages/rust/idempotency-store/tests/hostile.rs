//! Inputs chosen to break things.

use idempotency_store::{
    decode_op, encode_op, Begin, Fingerprint, IdemError, Key, Note, Op, OpError, Outcome,
    Retention, Store, StoreError, Table, MAX_OP_LEN,
};
use record_log::{Geometry, Log, LogLimits, MemoryMedium};

const GEOMETRY: Geometry = Geometry {
    segments: 9,
    segment_bytes: 1024,
    erased: 0x00,
    write_unit: 8,
};
const LIMITS: LogLimits = LogLimits {
    max_record: 512,
    reserve_segments: 4,
};

fn retention(max_entries: u32, max_completed: u32, max_age: Option<u64>) -> Retention {
    Retention {
        max_entries,
        max_completed,
        max_age,
        min_age: None,
    }
}

fn longest() -> (Key, Fingerprint, Note, Outcome) {
    (
        Key::new(&[0xFF; 64]).unwrap(),
        Fingerprint([0xFF; 32]),
        Note::new(&[0xFF; 64]).unwrap(),
        Outcome::new(&[0xFF; 256]).unwrap(),
    )
}

#[test]
fn lengths_are_bounded_at_construction() {
    assert_eq!(Key::new(b""), None);
    assert_eq!(Key::new(&[0; 65]), None);
    assert_eq!(Note::new(&[0; 65]), None);
    assert_eq!(Outcome::new(&[0; 257]), None);
}

#[test]
fn the_longest_op_is_the_stated_maximum() {
    let (key, fp, _, outcome) = longest();
    let op = Op::Complete {
        key,
        fp,
        outcome,
        at: Some(u64::MAX),
    };
    let mut bytes = Vec::new();
    encode_op(&op, &mut bytes);
    assert_eq!(bytes.len(), MAX_OP_LEN);
    assert_eq!(decode_op(&bytes), Ok(op));
}

#[test]
fn hand_made_bad_bytes_get_the_right_error() {
    let cases: [(&[u8], OpError); 8] = [
        (&[], OpError::Truncated),
        (&[0], OpError::UnknownVersion),
        (&[2, 3, 1, 0], OpError::UnknownVersion),
        (&[1, 0, 1, 0], OpError::UnknownTag),
        (&[1, 7, 1, 0], OpError::UnknownTag),
        (&[1, 3, 0], OpError::BadLength),
        (&[1, 3, 65], OpError::Truncated),
        (&[1, 3, 1, 9, 9], OpError::TrailingBytes),
    ];
    for (bytes, error) in cases {
        assert_eq!(decode_op(bytes), Err(error), "{}", bytes.len());
    }
    // A time flag that is neither 0 nor 1, and an outcome length past the end.
    let mut bytes = vec![1, 2, 1, 9];
    bytes.extend_from_slice(&[0; 32]);
    bytes.push(2);
    assert_eq!(decode_op(&bytes), Err(OpError::UnknownTag));
    *bytes.last_mut().unwrap() = 0;
    bytes.extend_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(decode_op(&bytes), Err(OpError::BadLength));
}

#[test]
fn limits_of_zero() {
    let (key, fp, note, outcome) = longest();
    let mut table = Table::new(retention(0, 0, Some(0)));
    assert!(table.is_empty());
    let begin = Op::Begin {
        key: key.clone(),
        fp,
        note: note.clone(),
    };
    assert_eq!(table.apply(&begin), Err(IdemError::Full));
    let done = Op::Complete {
        key,
        fp,
        outcome,
        at: None,
    };
    assert_eq!(table.apply(&done), Err(IdemError::Full));
    assert_eq!(table.expire_ops(Some(u64::MAX), 0), []);
}

#[test]
fn times_at_the_edges() {
    let (key, fp, _, outcome) = longest();
    let mut table = Table::new(retention(4, 4, Some(5)));
    let done = Op::Complete {
        key: key.clone(),
        fp,
        outcome,
        at: Some(u64::MAX),
    };
    table.apply(&done).unwrap();
    // A clock behind the entry expires nothing.
    assert_eq!(table.expire_ops(Some(0), usize::MAX), []);
    assert_eq!(table.expire_ops(Some(u64::MAX), usize::MAX), []);
    assert_eq!(table.expire_ops(None, usize::MAX), []);
}

#[test]
fn op_errors_leave_the_table_alone() {
    let (key, fp, note, outcome) = longest();
    let other = Fingerprint([0; 32]);
    let mut table = Table::new(retention(4, 4, None));
    let abandon = Op::Abandon { key: key.clone() };
    let expire = Op::Expire { key: key.clone() };
    assert_eq!(table.apply(&abandon), Err(IdemError::Unknown));
    assert_eq!(table.apply(&expire), Err(IdemError::Unknown));
    let begin = Op::Begin {
        key: key.clone(),
        fp,
        note,
    };
    table.apply(&begin).unwrap();
    assert_eq!(table.apply(&begin), Err(IdemError::Exists));
    assert_eq!(table.apply(&expire), Err(IdemError::NotCompleted));
    let done = |fp, outcome| Op::Complete {
        key: key.clone(),
        fp,
        outcome,
        at: None,
    };
    assert_eq!(
        table.apply(&done(other, outcome.clone())),
        Err(IdemError::FingerprintMismatch)
    );
    table.apply(&done(fp, outcome.clone())).unwrap();
    table.apply(&done(fp, outcome.clone())).unwrap();
    assert_eq!(
        table.apply(&done(fp, Outcome::empty())),
        Err(IdemError::AlreadyCompleted)
    );
    assert_eq!(table.apply(&abandon), Err(IdemError::AlreadyCompleted));
    assert_eq!(table.decide(&key, &fp), Begin::Replay(outcome));
}

#[test]
fn configurations_that_cannot_keep_the_space_promise_are_refused() {
    let open = |geometry: Geometry, limits| {
        let mut medium = MemoryMedium::new(geometry);
        Store::open(&mut medium, limits, retention(4, 4, None)).map(|_| ())
    };
    assert_eq!(open(GEOMETRY, LIMITS), Ok(()));
    let bad = [
        LogLimits {
            max_record: (MAX_OP_LEN - 1) as u32,
            ..LIMITS
        },
        LogLimits {
            reserve_segments: 0,
            ..LIMITS
        },
        LogLimits {
            reserve_segments: 5,
            ..LIMITS
        },
    ];
    for limits in bad {
        assert_eq!(open(GEOMETRY, limits), Err(StoreError::BadConfig));
    }
    let tiny = Geometry {
        segment_bytes: 64,
        ..GEOMETRY
    };
    assert_eq!(open(tiny, LIMITS), Err(StoreError::BadConfig));
}

/// Fill to the brim with the largest entries: refusal, never a wedged log.
#[test]
fn a_full_store_can_still_finish_everything_it_accepted() {
    let (_, fp, note, outcome) = longest();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut store = Store::open(&mut medium, LIMITS, retention(1000, 1000, None)).unwrap();
    let key = |n: u16| {
        let mut bytes = [3; 64];
        bytes[..2].copy_from_slice(&n.to_le_bytes());
        Key::new(&bytes).unwrap()
    };
    let mut accepted = 0;
    loop {
        match store.begin(&key(accepted), &fp, note.clone()) {
            Ok(Begin::Fresh) => accepted += 1,
            Err(StoreError::Idem(IdemError::Full)) => break,
            other => panic!("{other:?}"),
        }
    }
    assert!(accepted >= 4, "{accepted}");
    for round in 0..3 {
        for n in 0..accepted {
            if round == 0 {
                store
                    .complete(&key(n), &fp, outcome.clone(), Some(u64::MAX))
                    .unwrap();
            }
        }
        store.compact().unwrap();
    }
    drop(store);
    let store = Store::open(&mut medium, LIMITS, retention(1000, 1000, None)).unwrap();
    assert_eq!(store.table().unwrap().len(), usize::from(accepted));
}

/// A well formed log of records that are not ops, or do not follow.
#[test]
fn a_log_of_bad_records_is_refused() {
    let open = |records: &[&[u8]]| {
        let mut medium = MemoryMedium::new(GEOMETRY);
        let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
        for r in records {
            log.append(r).unwrap();
        }
        drop(log);
        Store::open(&mut medium, LIMITS, retention(4, 4, None)).map(|_| ())
    };
    assert_eq!(
        open(&[b"junk"]),
        Err(StoreError::BadRecord(OpError::UnknownVersion))
    );
    // Abandoning what was never begun.
    assert_eq!(
        open(&[&[1, 3, 1, 9]]),
        Err(StoreError::Idem(IdemError::Unknown))
    );
}

/// A lowered limit must not make acknowledged entries unreadable.
#[test]
fn a_lowered_limit_still_opens() {
    let (key, fp, note, _) = longest();
    let other = Key::new(b"two").unwrap();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut store = Store::open(&mut medium, LIMITS, retention(4, 4, None)).unwrap();
    store.begin(&key, &fp, note.clone()).unwrap();
    store.begin(&other, &fp, note.clone()).unwrap();
    drop(store);
    let mut store = Store::open(&mut medium, LIMITS, retention(1, 1, None)).unwrap();
    assert_eq!(store.table().unwrap().len(), 2);
    let third = Key::new(b"three").unwrap();
    assert_eq!(
        store.begin(&third, &fp, note),
        Err(StoreError::Idem(IdemError::Full))
    );
    store.abandon(&other).unwrap();
}

/// Far more records than the medium holds: the store compacts on its own, and
/// a repeated completion writes nothing at all.
#[test]
fn appends_compact_when_space_runs_out() {
    let (_, fp, note, outcome) = longest();
    let key = Key::new(b"again").unwrap();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let keep = retention(2, 0, None);
    let mut store = Store::open(&mut medium, LIMITS, keep).unwrap();
    assert_eq!(store.table().unwrap().retention(), keep);
    for _ in 0..500 {
        store.begin(&key, &fp, note.clone()).unwrap();
        store.complete(&key, &fp, outcome.clone(), None).unwrap();
        store.complete(&key, &fp, outcome.clone(), None).unwrap();
        assert_eq!(store.expire(None), Ok(1));
    }
    drop(store);
    let store = Store::open(&mut medium, LIMITS, keep).unwrap();
    assert!(store.table().unwrap().is_empty());
}
