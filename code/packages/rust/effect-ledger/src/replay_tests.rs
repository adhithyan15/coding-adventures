//! A log can be perfectly checksummed and still say something that cannot
//! have happened. The transition table refuses each such record.

#![cfg(test)]

extern crate std;

use std::vec::Vec;

use idempotency_store::{Fingerprint, Key, Op, Outcome, Retention};

use record_log::{Geometry, Log, LogLimits, MemoryMedium};
use std::vec;

use crate::record::{
    worst_entry, worst_history, Attempt, EntryRec, Record, Summary, HOLD, MESSAGE_KEYS, META,
    WORST_KEY,
};
use crate::space::Packer;
use crate::state::{Illegal, State};
use crate::types::*;

fn key(name: &[u8]) -> Key {
    Key::new(name).unwrap()
}

fn entry(name: &[u8], state: EntryState, attempt: u8) -> Record {
    Record::Entry(EntryRec {
        begin: Attempt {
            message: key(name),
            fp: Fingerprint([0; 32]),
            scope: Scope::new(b"s").unwrap(),
            blocks: false,
            attempt,
            policy_rev: 1,
            within_secs: None,
            confirm_within: None,
            meta: Vec::new(),
            published: None,
            nonce: 1,
        },
        state,
        retried_by: None,
        confirm_by: None,
        reason: Outcome::empty(),
        checkpoint: Vec::new(),
    })
}

fn history(state: EntryState) -> Record {
    Record::History(Summary {
        message: key(b"h"),
        scope: Scope::new(b"s").unwrap(),
        state,
        attempt: 1,
        policy_rev: 1,
        confirmation: None,
        reason: Outcome::empty(),
        meta: Vec::new(),
    })
}

#[test]
fn records_that_cannot_follow_are_refused() {
    let retention = Retention {
        max_entries: 8,
        max_completed: 8,
        max_age: None,
        min_age: None,
    };
    let mut state = State::new(retention, 4);
    state.apply(entry(b"a", EntryState::InDoubt, 1)).unwrap();
    let cases = [
        entry(b"a", EntryState::InDoubt, 1),
        entry(b"b", EntryState::Done, 1),
        entry(b"b", EntryState::Began, 0),
        Record::Meta {
            forgotten: None,
            nonce: 2,
        },
        history(EntryState::Began),
        Record::Key {
            table: MESSAGE_KEYS,
            op: Op::Expire { key: key(b"x") },
        },
        Record::ExpireKey {
            table: MESSAGE_KEYS,
            key: key(b"x"),
            done: None,
        },
    ];
    for (n, record) in cases.into_iter().enumerate() {
        assert_eq!(state.apply(record), Err(Illegal::Bad), "case {n}");
    }
    // An entry without its key is damage.
    assert_eq!(state.entries.len(), 1);
    assert!(!state.consistent());
}

/// Records of the given lengths, as a snapshot.
struct Sizes(std::vec::IntoIter<usize>);

impl record_log::SnapshotSource<record_log::MediumError> for Sizes {
    fn next(
        &mut self,
        _: &mut dyn record_log::RecordReader<record_log::MediumError>,
        out: &mut Vec<u8>,
    ) -> Result<bool, record_log::LogError<record_log::MediumError>> {
        let Some(length) = self.0.next() else {
            return Ok(false);
        };
        out.clear();
        out.resize(length, 7);
        Ok(true)
    }

    fn placed(&mut self, _: record_log::Position) {}
}

/// Whatever the space budget admits, the log can write: a snapshot of every
/// record at its largest, all three holds included, in the order the ledger
/// writes them, into exactly the reserve the budget asks for.
#[test]
fn a_snapshot_at_the_exact_worst_case_is_never_full() {
    const META_BYTES: u16 = 4;
    let entry = worst_entry(usize::from(META_BYTES), 8);
    let line = worst_history(usize::from(META_BYTES));
    let mut cases = 0;
    for write_unit in [1, 8] {
        for segment_bytes in (1024..2048).step_by(8) {
            for (entries, history, keys) in [(1, 0, 1), (4, 4, 10), (3, 1, 3), (2, 7, 16)] {
                let mut geometry = Geometry {
                    segments: 4,
                    segment_bytes,
                    erased: 0xFF,
                    write_unit,
                };
                let config = LedgerConfig {
                    max_entries: 4,
                    max_meta: META_BYTES,
                    max_checkpoint: 8,
                    max_attempts: 1,
                    max_keys: keys,
                    retention_secs: 2,
                    max_message_age_secs: 1,
                    history,
                };
                let reserve = Packer::new(geometry).finish(&config, entry, entries) as u16;
                geometry.segments = 2 * reserve + 1;
                let limits = LogLimits {
                    max_record: 600,
                    reserve_segments: reserve,
                };
                let mut medium = MemoryMedium::new(geometry);
                let (mut log, _) = Log::open(&mut medium, limits, &mut |_, _| {}).unwrap();
                let mut sizes = vec![META, HOLD, HOLD, HOLD];
                sizes.extend(vec![WORST_KEY; 2 * keys as usize]);
                sizes.extend(vec![entry; entries as usize]);
                sizes.extend(vec![line; usize::from(history)]);
                // Twice: the second time over its own earlier snapshot.
                for round in 0..2 {
                    let mut source = Sizes(sizes.clone().into_iter());
                    assert_eq!(
                        log.compact(&mut source).map(|_| ()),
                        Ok(()),
                        "{segment_bytes} {write_unit} {entries} {history} {keys} {round}"
                    );
                }
                cases += 1;
            }
        }
    }
    assert!(cases > 900, "{cases}");
}
