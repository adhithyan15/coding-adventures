//! Inputs and configurations chosen to break things.

#[path = "../src/harness.rs"]
mod common;

use common::*;
use effect_ledger::*;
use record_log::{
    Geometry, Log, LogError, LogLimits, MediumError, MemoryMedium, Position, RecordReader,
    SnapshotSource,
};

type Error = LedgerError<MediumError>;
type L<'a> = Ledger<Log<&'a mut MemoryMedium>>;

fn open_with(
    medium: &mut MemoryMedium,
    limits: LogLimits,
    config: LedgerConfig,
    clocks: Clocks,
) -> Result<L<'_>, Error> {
    Ledger::open(medium, limits, config, Box::new(clocks)).map(|(l, _)| l)
}

fn open<'a>(medium: &'a mut MemoryMedium, config: LedgerConfig) -> L<'a> {
    open_with(medium, LIMITS, config, Clocks::default()).unwrap()
}

fn attempt<'a>(k: &[u8], meta: &'a [u8]) -> Begin<'a> {
    Begin {
        message: Key::new(k).unwrap(),
        fingerprint: fp(0),
        scope: scope(0),
        on_in_doubt: OnInDoubt::Continue,
        policy_rev: 0,
        published: None,
        within_secs: None,
        confirm_within: None,
        meta,
    }
}

fn token(q: &mut L<'_>, k: &[u8]) -> Token {
    match q.begin(attempt(k, b"")) {
        Ok(Begun::Token(t)) => t,
        other => panic!("{other:?}"),
    }
}

/// Begins and hands over, so that the entry awaits confirmation.
fn sent(q: &mut L<'_>, k: &[u8]) -> Key {
    let t = token(q, k);
    q.ended(&t, Ended::Sent(Outcome::empty())).unwrap();
    t.message
}

fn seen() -> Confirmation {
    Confirmation {
        kind: ConfirmKind::Assumed,
        evidence: Outcome::new(&[9; 256]).unwrap(),
    }
}

const RETRY: Resolve = Resolve::Retry(Source::Person);

#[test]
fn configurations_that_cannot_keep_the_space_promise_are_refused() {
    let try_open = |limits: LogLimits, config: LedgerConfig, geometry: Geometry| {
        let mut medium = MemoryMedium::new(geometry);
        open_with(&mut medium, limits, config, Clocks::default()).map(|_| ())
    };
    assert_eq!(try_open(LIMITS, config(), GEOMETRY), Ok(()));
    let bad_limits = [
        LogLimits {
            max_record: 300,
            ..LIMITS
        },
        LogLimits {
            reserve_segments: 0,
            ..LIMITS
        },
        LogLimits {
            reserve_segments: 10,
            ..LIMITS
        },
        // The key tables alone do not fit.
        LogLimits {
            reserve_segments: 1,
            ..LIMITS
        },
    ];
    for limits in bad_limits {
        assert_eq!(
            try_open(limits, config(), GEOMETRY),
            Err(LedgerError::BadConfig)
        );
    }
    let bad_configs = [
        LedgerConfig {
            max_attempts: 0,
            ..config()
        },
        LedgerConfig {
            max_meta: u16::MAX,
            ..config()
        },
        LedgerConfig {
            history: u16::MAX,
            ..config()
        },
        LedgerConfig {
            max_keys: u32::MAX,
            ..config()
        },
    ];
    for config in bad_configs {
        assert_eq!(
            try_open(LIMITS, config, GEOMETRY),
            Err(LedgerError::BadConfig)
        );
    }
    let wide = LogLimits {
        max_record: 2_000,
        ..LIMITS
    };
    assert_eq!(
        try_open(wide, config(), GEOMETRY),
        Err(LedgerError::Log(LogError::BadGeometry))
    );
}

#[test]
fn oversized_fields() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, config());
    let big = [0u8; 25];
    assert_eq!(q.begin(attempt(b"a", &big)), Err(LedgerError::TooLarge));
    let t = token(&mut q, b"a");
    assert_eq!(q.checkpoint(&t, &big), Err(LedgerError::TooLarge));
    assert_eq!(Scope::new(b""), None);
    assert_eq!(Scope::new(&[0; 33]), None);
    assert_eq!(Scope::new(&[0; 32]).unwrap().as_bytes(), [0; 32]);
}

#[test]
fn full_tables() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, config());
    for k in 0..4u8 {
        token(&mut q, &[k]);
    }
    assert_eq!(q.begin(attempt(b"e", b"")), Err(LedgerError::Full));
}

#[test]
fn full_key_tables() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let config = LedgerConfig {
        max_keys: 2,
        retention_secs: 200,
        max_message_age_secs: 100,
        ..config()
    };
    let mut q = open(&mut medium, config);
    let first = sent(&mut q, b"1");
    let second = sent(&mut q, b"2");
    assert_eq!(q.begin(attempt(b"3", b"")), Err(LedgerError::Full));
    let e = |n| event(n, 0);
    q.resolve(&first, RETRY, Some(&e(1))).unwrap();
    q.resolve(&second, RETRY, Some(&e(2))).unwrap();
    let again = sent(&mut q, b"1");
    assert_eq!(
        q.resolve(&again, RETRY, Some(&e(3))),
        Err(LedgerError::KeyTableFull)
    );
    // Without an event key the entry can still be decided.
    assert_eq!(
        q.resolve(&again, Resolve::Confirm(seen()), None),
        Ok(Resolved::Applied(EntryState::Done))
    );
    // The same event for another message, or another digest, is a conflict.
    assert_eq!(
        q.resolve(&again, RETRY, Some(&e(2))),
        Ok(Resolved::Conflict)
    );
    assert_eq!(
        q.resolve(&first, RETRY, Some(&event(1, 1))),
        Ok(Resolved::Conflict)
    );
}

/// Begin until the medium refuses, then drive every accepted message through
/// its whole life with the largest records allowed: nothing may wedge.
#[test]
fn a_full_medium_can_still_finish_everything_it_accepted() {
    let geometry = Geometry {
        segments: 23,
        segment_bytes: 1024,
        erased: 0x00,
        write_unit: 8,
    };
    let limits = LogLimits {
        max_record: 720,
        reserve_segments: 11,
    };
    let config = LedgerConfig {
        max_entries: 1000,
        max_checkpoint: 64,
        ..config()
    };
    let mut medium = MemoryMedium::new(geometry);
    let mut q = open_with(&mut medium, limits, config, Clocks::default()).unwrap();
    let mut accepted = Vec::new();
    for k in 0..=255u8 {
        match q.begin(attempt(&[k; 64], b"meta")) {
            Ok(Begun::Token(t)) => accepted.push(t),
            Err(LedgerError::Full | LedgerError::KeyTableFull) => break,
            other => panic!("{other:?}"),
        }
    }
    assert!(accepted.len() >= 4, "{}", accepted.len());
    for t in &accepted {
        q.checkpoint(t, &[1; 64]).unwrap();
        q.ended(t, Ended::Sent(Outcome::new(&[3; 256]).unwrap()))
            .unwrap();
        q.resolve(&t.message, Resolve::Confirm(seen()), None)
            .unwrap();
        q.compact().unwrap();
    }
    drop(q);
    let mut q = open_with(&mut medium, limits, config, Clocks::default()).unwrap();
    q.compact().unwrap();
    for t in accepted {
        let again = q.begin(attempt(t.message.as_bytes(), b""));
        assert!(!matches!(again, Ok(Begun::Token(_))), "done twice");
    }
}

#[test]
fn extreme_times_and_no_clock() {
    let clocks = Clocks::default();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open_with(&mut medium, LIMITS, config(), clocks.clone()).unwrap();
    let far = |k: &'static [u8]| Begin {
        confirm_within: Some(u32::MAX),
        within_secs: Some(u32::MAX),
        policy_rev: u64::MAX,
        ..attempt(k, b"")
    };
    // No wall clock: no confirm_by, nothing overdue.
    let Ok(Begun::Token(t)) = q.begin(far(b"a")) else {
        panic!();
    };
    q.ended(&t, Ended::Sent(Outcome::empty())).unwrap();
    assert_eq!(q.get(&t.message).unwrap().confirm_by, None);
    assert_eq!(q.maintain(), Ok(vec![]));
    // The largest wall time there is: `confirm_by` saturates.
    clocks.wall.set(Some(u64::MAX));
    // Published "now": with a clock, a publication time is required.
    assert_eq!(q.begin(far(b"b")), Ok(Begun::TooOld));
    let now = Begin {
        published: Some(WallSecs(u64::MAX)),
        ..far(b"b")
    };
    let Ok(Begun::Token(t)) = q.begin(now) else {
        panic!();
    };
    q.ended(&t, Ended::Sent(Outcome::empty())).unwrap();
    assert_eq!(
        q.get(&t.message).unwrap().confirm_by,
        Some(WallSecs(u64::MAX))
    );
    assert_eq!(
        q.maintain(),
        Ok(vec![Notice::ConfirmationOverdue(t.message)])
    );
}

/// The backend's time is counted on the monotonic clock, renewable.
#[test]
fn within_is_monotonic_and_renewable() {
    let clocks = Clocks::default();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open_with(&mut medium, LIMITS, config(), clocks.clone()).unwrap();
    let b = Begin {
        within_secs: Some(10),
        ..attempt(b"a", b"")
    };
    let Ok(Begun::Token(t)) = q.begin(b) else {
        panic!();
    };
    clocks.wall.set(Some(u64::MAX));
    clocks.mono.set(9_000_000);
    q.renew(&t).unwrap();
    clocks.mono.set(18_000_000);
    assert_eq!(q.maintain(), Ok(vec![]));
    // Renewed at 9 s: ten seconds and the tick that keeps it from being early.
    clocks.mono.set(19_000_000);
    assert_eq!(q.maintain(), Ok(vec![]));
    clocks.mono.set(19_000_001);
    assert_eq!(
        q.maintain(),
        Ok(vec![Notice::WithinPassed(t.message.clone())])
    );
    assert_eq!(q.renew(&t), Err(LedgerError::Stale));
    assert_eq!(q.in_doubt(&scope(0)).count(), 1);
}

/// One snapshot of hand-written records, then records appended after it.
fn image(snapshot: &[Vec<u8>], records: &[Vec<u8>]) -> MemoryMedium {
    struct Source<'a>(std::slice::Iter<'a, Vec<u8>>);
    impl SnapshotSource<MediumError> for Source<'_> {
        fn next(
            &mut self,
            _: &mut dyn RecordReader<MediumError>,
            out: &mut Vec<u8>,
        ) -> Result<bool, LogError<MediumError>> {
            Ok(self.0.next().map(|r| out.extend_from_slice(r)).is_some())
        }
        fn placed(&mut self, _: Position) {}
    }
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    if !snapshot.is_empty() {
        log.compact(&mut Source(snapshot.iter())).unwrap();
    }
    for r in records {
        log.append(r).unwrap();
    }
    drop(log);
    medium
}

fn numbered(kind: u8, numbers: &[u64]) -> Vec<u8> {
    let mut r = vec![1, kind];
    for n in numbers {
        r.extend_from_slice(&n.to_le_bytes());
    }
    // Open and Meta also carry a time floor; here there is none.
    if matches!(kind, 1 | 9) {
        r.push(0);
    }
    r
}

#[test]
fn a_log_of_bad_records_is_refused() {
    let open = |snapshot: &[Vec<u8>], records: &[Vec<u8>]| {
        let mut medium = image(snapshot, records);
        open_with(&mut medium, LIMITS, config(), Clocks::default()).map(|_| ())
    };
    let bad = Err(LedgerError::BadRecord);
    let unknown = Err(LedgerError::UnknownRecord);
    assert_eq!(open(&[], &[vec![2, 1]]), unknown);
    assert_eq!(open(&[], &[vec![1, 99]]), unknown);
    assert_eq!(open(&[], &[vec![]]), bad);
    // An epoch that does not advance.
    assert_eq!(open(&[], &[numbered(1, &[0])]), bad);
    // A lapse of what never began, and trailing bytes.
    assert_eq!(open(&[], &[vec![1, 6, 1, b'a']]), bad);
    let mut long = numbered(1, &[1]);
    long.push(0);
    assert_eq!(open(&[], &[long]), bad);
    // A snapshot record among the others, and the reverse.
    assert_eq!(open(&[], &[numbered(9, &[1])]), bad);
    assert_eq!(open(&[numbered(1, &[1])], &[]), bad);
    // The last epoch there is cannot be followed.
    assert_eq!(
        open(&[numbered(9, &[u64::MAX])], &[]),
        Err(LedgerError::Full)
    );
}
