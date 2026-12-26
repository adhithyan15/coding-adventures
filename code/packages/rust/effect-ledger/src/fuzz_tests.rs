//! E4 (c): the record decoder on arbitrary bytes (1,000,000 cases in the
//! release run, a tenth in debug). Whatever it accepts must re-encode to the
//! same bytes: there is one spelling of every record.

extern crate std;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use idempotency_store::{Fingerprint, Key, Op, Outcome};

use crate::record::{
    decode, worst_entry, worst_history, Attempt, Decided, EntryRec, How, Record, Summary, META,
    WORST_KEY,
};
use crate::types::{ConfirmKind, EntryState, Scope, Source, WallSecs};

coding_adventures_test_bootstrap::install_counting_allocator!();

const SCALE: usize = if cfg!(debug_assertions) { 10 } else { 1 };

/// One of each record, with every optional field present and every bounded
/// field at its longest.
fn longest() -> Vec<Record> {
    let key = Key::new(&[8; 64]).unwrap();
    let fp = Fingerprint([9; 32]);
    let long = Outcome::new(&[10; 256]).unwrap();
    let scope = Scope::new(&[7; 32]).unwrap();
    let at = Some(u64::MAX);
    let attempt = Attempt {
        message: key.clone(),
        fp,
        scope: scope.clone(),
        blocks: true,
        attempt: u8::MAX,
        policy_rev: u64::MAX,
        within_secs: Some(u32::MAX),
        confirm_within: Some(u32::MAX),
        meta: vec![1; 16],
        published: Some(u64::MAX),
        nonce: u64::MAX,
    };
    let ended = |how| Record::Ended {
        message: key.clone(),
        how,
        at,
    };
    let resolved = |how| Record::Resolved {
        message: key.clone(),
        how,
        event: Some((key.clone(), fp)),
        at,
    };
    let done = Op::Complete {
        key: key.clone(),
        fp,
        outcome: Outcome::new(&[1; 65]).unwrap(),
        at,
    };
    vec![
        Record::Open { nonce: u64::MAX },
        Record::Hold {
            cause: crate::HoldReason::Salvaged,
            set: true,
        },
        Record::Hold {
            cause: crate::HoldReason::MarkReset,
            set: false,
        },
        Record::MarkReset,
        Record::BeganCommit {
            message: key.clone(),
            attempt: u8::MAX,
        },
        Record::ResolvedCommit {
            message: key.clone(),
        },
        Record::Began(attempt.clone()),
        Record::Checkpoint {
            message: key.clone(),
            bytes: vec![2; 16],
        },
        ended(How::Confirmed(ConfirmKind::Device, long.clone())),
        ended(How::Sent(long.clone(), Some(WallSecs(u64::MAX)))),
        ended(How::Failed {
            requeue: true,
            reason: long.clone(),
        }),
        ended(How::NotStarted(long.clone())),
        ended(How::Unknown(long.clone())),
        resolved(Decided::Confirm(ConfirmKind::Person, long.clone())),
        resolved(Decided::Retry(Source::Policy)),
        resolved(Decided::Abandon(long.clone())),
        Record::Lapsed {
            message: key.clone(),
        },
        Record::ExpireKey {
            table: 1,
            key: key.clone(),
            done: Some(1),
        },
        Record::Entry(EntryRec {
            begin: attempt,
            state: EntryState::InDoubt,
            retried_by: Some(Source::Policy),
            confirm_by: Some(WallSecs(u64::MAX)),
            reason: long.clone(),
            checkpoint: vec![2; 16],
        }),
        Record::Meta {
            forgotten: Some(u64::MAX),
            nonce: u64::MAX,
        },
        Record::Key { table: 0, op: done },
        Record::History(Summary {
            message: key,
            scope,
            state: EntryState::Done,
            attempt: u8::MAX,
            policy_rev: u64::MAX,
            confirmation: Some(ConfirmKind::Assumed),
            reason: long,
            meta: vec![1; 16],
        }),
    ]
}

#[test]
fn every_record_round_trips_and_no_prefix_does() {
    for record in longest() {
        let bytes = record.encode();
        assert_eq!(decode(&bytes).as_ref(), Ok(&record));
        for n in 0..bytes.len() {
            assert!(decode(&bytes[..n]).is_err(), "{n}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(decode(&longer).is_err());
    }
}

/// The space promise rests on these: no record is longer than its bound.
#[test]
fn no_record_is_longer_than_its_bound() {
    for record in longest() {
        let len = record.encode().len();
        let bound = match record {
            Record::Meta { .. } => META,
            Record::Key { .. } => WORST_KEY,
            Record::History(_) => worst_history(16),
            _ => worst_entry(16, 16),
        };
        assert!(len <= bound, "{record:?}: {len} > {bound}");
        if matches!(
            record,
            Record::Entry(_) | Record::Meta { .. } | Record::History(_)
        ) {
            assert_eq!(len, bound, "the bound is exact");
        }
    }
}

#[test]
fn decode_on_arbitrary_bytes() {
    let seeds: Vec<Vec<u8>> = longest().iter().map(Record::encode).collect();
    let options = FuzzOptions {
        max_iterations: 1_000_000 / SCALE,
        seed: 0x1ED6_00E3,
        max_input_len: 512,
        base_energy: 10,
    };
    let report = fuzz_target(&seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| match decode(input) {
                Ok(record) => {
                    assert!(record.encode() == input, "not canonical");
                    usize::from(input[1])
                }
                Err(e) => 64 + e as usize,
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["decode".into()],
            },
            Ok(edge) => {
                coverage.record_edge(edge);
                match stats.is_none_or(|s| s.bytes_allocated > 16 * 1024) {
                    true => FuzzOutcome::Oom,
                    false => FuzzOutcome::Pass,
                }
            }
        }
    });
    assert_eq!(report.iterations, options.max_iterations);
    assert!(
        report.is_clean(),
        "crashes={} ooms={}",
        report.crashes.len(),
        report.ooms
    );
}
