//! A log can be perfectly checksummed and still say something that cannot
//! have happened. The transition table refuses each such record.

#![cfg(test)]

extern crate std;

use std::vec::Vec;

use idempotency_store::{Fingerprint, Key, Op, Outcome, Retention};

use crate::record::{Attempt, EntryRec, Record, Summary, MESSAGE_KEYS};
use crate::state::{Illegal, State, Switches};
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
            at: None,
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
    let mut state = State::new(retention, 4, Switches::SOUND);
    state.apply(entry(b"a", EntryState::InDoubt, 1)).unwrap();
    let cases = [
        entry(b"a", EntryState::InDoubt, 1),
        entry(b"b", EntryState::Done, 1),
        entry(b"b", EntryState::Began, 0),
        Record::Meta {
            epoch: 5,
            floor: None,
        },
        history(EntryState::Began),
        Record::Key {
            table: MESSAGE_KEYS,
            op: Op::Expire { key: key(b"x") },
        },
        Record::ExpireKey {
            table: MESSAGE_KEYS,
            key: key(b"x"),
            at: None,
        },
    ];
    for (n, record) in cases.into_iter().enumerate() {
        assert_eq!(state.apply(record), Err(Illegal::Bad), "case {n}");
    }
    // An entry without its key is damage.
    assert_eq!(state.entries.len(), 1);
    assert!(!state.consistent());
}
