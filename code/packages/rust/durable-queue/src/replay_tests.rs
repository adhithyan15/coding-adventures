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
        .apply(
            Record::Open {
                epoch: 1,
                at: None,
                incarnation: 1,
            },
            AT,
        )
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
        (
            Record::Open {
                epoch: 1,
                at: None,
                incarnation: 1,
            },
            Illegal::Bad,
        ),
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
                incarnation: 1,
                owner: None,
                losses: Vec::new(),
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
        // An incarnation is chosen at creation and changed only by a snapshot.
        (
            Record::Open {
                epoch: 9,
                at: None,
                incarnation: 0,
            },
            Illegal::Bad,
        ),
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

#[test]
fn a_publish_under_a_used_key_or_an_old_sequence_is_refused() {
    let publish = |env| Record::Publish {
        env,
        at: None,
        payload: Vec::new(),
    };
    let mut used = envelope(3, b"t", 5);
    used.key = envelope(1, b"t", 1).key;
    let old = envelope(3, b"u", 2);
    let mut state = state();
    assert_eq!(state.apply(publish(used), AT), Err(Illegal::Bad));
    assert_eq!(state.apply(publish(old), AT), Err(Illegal::Bad));
    for op in [
        Op::Commit { key: key(b"x") },
        Op::Hold {
            cause: idempotency_store::HoldCause::Torn,
            set: true,
        },
    ] {
        assert_eq!(state.apply(Record::Key { op }, AT), Err(Illegal::Bad));
    }
    assert_eq!(state.next_id, 3);
}

/// The torn hold leaves settled deliveries alone and holds every other kind;
/// lifting it applies latest-wins only to what was still waiting.
#[test]
fn the_torn_hold_covers_exactly_the_unsettled_deliveries() {
    let name = |n: &[u8]| SubscriptionId::new(n).unwrap();
    let delivery = |state| Delivery {
        state,
        failures: 0,
        fence: 1,
        hold: None,
    };
    let dead = DeliveryState::Dead {
        reason: DeadReason::Expired,
        at: None,
    };
    let mut state = state();
    let mut env = envelope(3, b"t", 0);
    env.latest = Some((CompactKey::new(b"k").unwrap(), 0));
    state.next_id = 4;
    let deliveries = vec![
        (Some(name(b"a")), delivery(DeliveryState::Acked)),
        (Some(name(b"d")), delivery(dead)),
        (Some(name(b"o")), delivery(DeliveryState::Owned)),
    ];
    let record = Record::Message(MessageRec {
        env,
        expired: false,
        fences: 1,
        deliveries,
        payload: Vec::new(),
    });
    state.apply(record, AT).unwrap();
    state.record_loss(Loss {
        cause: HoldReason::Torn,
        discarded_bytes: 0,
        epoch: 2,
    });
    let held = |state: &State, n: &[u8]| state.messages[&ItemId(3)].deliveries[&Some(name(n))].hold;
    assert_eq!(held(&state, b"a"), None);
    assert_eq!(held(&state, b"d"), Some(HoldReason::Torn));
    assert_eq!(held(&state, b"o"), Some(HoldReason::Torn));
    let unhold = |n: &[u8]| Record::Unhold {
        id: ItemId(3),
        subscription: name(n),
    };
    assert_eq!(state.apply(unhold(b"a"), AT), Err(Illegal::State));
    // Outdated, but a dead letter stays a dead letter.
    state.apply(unhold(b"d"), AT).unwrap();
    assert_eq!(held(&state, b"d"), None);
    assert_eq!(
        state.messages[&ItemId(3)].deliveries[&Some(name(b"d"))].state,
        dead
    );
    assert_eq!(state.apply(unhold(b"d"), AT), Err(Illegal::State));
}

#[test]
fn an_expired_message_does_not_expire_again_and_a_maybe_delivered_one_does_not_move() {
    let one = ItemId(1);
    let transfer = |to: &[u8]| Record::Transfer {
        id: one,
        topic: topic(to),
        at: None,
    };
    let mut state = state();
    let mut held = state.messages[&ItemId(1)].clone();
    held.expired = true;
    held.env.expires = Some(schedule_policy::WallSecs(1));
    state.messages.insert(ItemId(1), held);
    let claim = Record::Claim {
        id: ItemId(2),
        subscription: SubscriptionId::new(b"r").unwrap(),
        fence: 1,
    };
    assert!(state.apply(claim, AT).is_err(), "no such delivery yet");
    assert_eq!(
        state.apply(Record::Expire { id: one, at: None }, AT),
        Err(Illegal::Bad),
        "expired already"
    );
    state.messages.get_mut(&ItemId(1)).unwrap().expired = false;
    state.messages.get_mut(&ItemId(1)).unwrap().env.expires = None;
    state.record_loss(Loss {
        cause: HoldReason::Torn,
        discarded_bytes: 0,
        epoch: 2,
    });
    assert_eq!(
        state.apply(transfer(b"v"), AT),
        Err(Illegal::State),
        "a torn hold stays where it is"
    );
}
