//! A log can be perfectly checksummed and still say something that cannot
//! have happened. The transition table refuses each such record and changes
//! nothing.

#![cfg(test)]

extern crate std;

use std::vec;
use std::vec::Vec;

use idempotency_store::{Fingerprint, Key, Op, Retention};
use record_log::{Lsn, Position};
use schedule_policy::{Cost, ItemId, Priority};

use crate::record::{Delivery, Envelope, MessageRec, Record, Summary};
use crate::state::{Illegal, State, Switches};
use crate::types::*;

const AT: Position = Position {
    lsn: Lsn(0),
    segment: 0,
    offset: 0,
};

fn topic(name: &[u8]) -> TopicId {
    TopicId::new(name).unwrap()
}

fn key(name: &[u8]) -> Key {
    Key::new(name).unwrap()
}

fn envelope(id: u64, to: &[u8], sequence: u64) -> Envelope {
    Envelope {
        id: ItemId(id),
        topic: topic(to),
        priority: Priority(0),
        deadline: None,
        cost: Cost(0),
        expires: None,
        latest: Some((CompactKey::new(b"k").unwrap(), sequence)),
        key: key(&id.to_le_bytes()),
        fp: Fingerprint([0; 32]),
        replay_of: None,
        meta: Vec::new(),
    }
}

/// Message 1 (sequence 1 on `t`) and a newer sequence of its key on `u`.
fn state() -> State {
    let retention = Retention {
        max_entries: 8,
        max_completed: 8,
        max_age: None,
        min_age: None,
    };
    let mut state = State::new(retention, 4, Switches::SOUND);
    let publish = |env| Record::Publish {
        env,
        at: None,
        payload: Vec::new(),
    };
    state
        .apply(Record::Open { epoch: 1, at: None }, AT)
        .unwrap();
    state.apply(publish(envelope(1, b"t", 1)), AT).unwrap();
    state.apply(publish(envelope(2, b"u", 9)), AT).unwrap();
    state
}

fn message(id: u64, deliveries: Vec<(Option<SubscriptionId>, Delivery)>) -> Record {
    Record::Message(MessageRec {
        env: envelope(id, b"t", 1),
        expired: false,
        fences: 0,
        deliveries,
        payload: Vec::new(),
    })
}

fn history(id: u64, state: MessageState) -> Record {
    Record::History(Summary {
        id: ItemId(id),
        topic: topic(b"t"),
        state,
        acked: Vec::new(),
        meta: Vec::new(),
    })
}

#[test]
fn records_that_cannot_follow_are_refused_and_change_nothing() {
    let waiting = Delivery {
        state: DeliveryState::Waiting,
        failures: 0,
        fence: 0,
        hold: None,
    };
    let one = ItemId(1);
    let transfer = |to: &[u8]| Record::Transfer {
        id: one,
        topic: topic(to),
        at: None,
    };
    let cases: Vec<(Record, Illegal)> = vec![
        (Record::Open { epoch: 1, at: None }, Illegal::Bad),
        (transfer(b"t"), Illegal::Bad),
        // `u` has seen a newer one of its key.
        (transfer(b"u"), Illegal::State),
        (Record::Expire { id: one, at: None }, Illegal::Bad),
        (
            Record::Expire {
                id: ItemId(9),
                at: None,
            },
            Illegal::NotFound,
        ),
        (message(1, vec![(None, waiting.clone())]), Illegal::Bad),
        (message(9, vec![(None, waiting.clone())]), Illegal::Bad),
        (message(0, vec![]), Illegal::Bad),
        (
            Record::Meta {
                next_id: 1,
                epoch: 1,
                owner: None,
            },
            Illegal::Bad,
        ),
        (history(1, MessageState::Live), Illegal::Bad),
        (history(9, MessageState::Acked), Illegal::Bad),
        (
            Record::Latest {
                topic: topic(b"t"),
                key: CompactKey::new(b"k").unwrap(),
                sequence: 3,
            },
            Illegal::Bad,
        ),
        (
            Record::Key {
                op: Op::Expire { key: key(b"x") },
            },
            Illegal::Bad,
        ),
        (Record::ExpireKey { key: key(b"x") }, Illegal::Bad),
        (
            Record::Discard {
                id: one,
                subscription: None,
                at: None,
            },
            Illegal::State,
        ),
    ];
    let mut state = state();
    for (n, (record, why)) in cases.into_iter().enumerate() {
        assert_eq!(state.apply(record, AT), Err(why), "case {n}");
    }
    assert_eq!(state.messages.len(), 2);
    assert_eq!(state.next_id, 3);
    assert!(state.consistent());
}
