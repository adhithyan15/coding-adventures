//! The transition table, completely: every state a delivery can be in, times
//! every operation that names one.

#[path = "../src/harness.rs"]
mod common;

use common::*;
use durable_queue::*;
use record_log::{Log, MemoryMedium};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum From_ {
    Waiting,
    Held,
    Leased,
    Owned,
    Acked,
    Superseded,
    Cancelled,
    Dead,
    Discarded,
}

const STATES: [From_; 9] = [
    From_::Waiting,
    From_::Held,
    From_::Leased,
    From_::Owned,
    From_::Acked,
    From_::Superseded,
    From_::Cancelled,
    From_::Dead,
    From_::Discarded,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Claim,
    Ack,
    Renew,
    Release,
    Unhold,
    Complete,
    Cancel,
    Reprioritize,
    Transfer,
    Replay,
    Discard,
}

const EVERY: [Op; 11] = [
    Op::Claim,
    Op::Ack,
    Op::Renew,
    Op::Release,
    Op::Unhold,
    Op::Complete,
    Op::Cancel,
    Op::Reprioritize,
    Op::Transfer,
    Op::Replay,
    Op::Discard,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Then {
    /// The call succeeded and the delivery is now here.
    Goes(From_),
    Nothing,
    Stale,
    Refused,
}

fn expected(from: From_, op: Op) -> Then {
    use From_ as S;
    use Op as O;
    use Then::*;
    let token = matches!(op, O::Ack | O::Renew | O::Release);
    match (from, op) {
        (S::Waiting, O::Claim) => Goes(S::Leased),
        (_, O::Claim) => Nothing,
        (S::Leased, O::Ack) => Goes(S::Owned),
        (S::Leased, O::Renew) => Goes(S::Leased),
        (S::Leased, O::Release) => Goes(S::Waiting),
        // A repeat of an accepted acknowledgement.
        (S::Owned | S::Acked, O::Ack) => Goes(from),
        _ if token => Stale,
        (S::Waiting, O::Unhold) => Goes(S::Waiting),
        (S::Held, O::Unhold) => Goes(S::Waiting),
        (S::Owned | S::Acked, O::Complete) => Goes(S::Acked),
        // A held one here was given back: it has been out, so it is not
        // reported withdrawn, and moving it keeps the hold.
        (S::Waiting, O::Cancel) => Goes(S::Cancelled),
        (S::Waiting | S::Held | S::Owned | S::Dead, O::Reprioritize) => Goes(from),
        (S::Waiting | S::Held, O::Transfer) => Goes(from),
        (S::Dead, O::Replay | O::Discard) => Goes(S::Discarded),
        _ => Refused,
    }
}

type Q<'a> = Queue<Log<&'a mut MemoryMedium>>;

/// A keyed message on the topic that holds keys until `complete`, brought to
/// `from`, and the token it had.
fn brought_to(q: &mut Q<'_>, clocks: &Clocks, from: From_) -> (MessageId, ClaimToken) {
    q.subscribe(&topic(0), &sub(0)).unwrap();
    q.subscribe(&topic(1), &sub(0)).unwrap();
    let publish = |k: u8, sequence, expires: Option<WallSecs>| Publish {
        key: key(k),
        fingerprint: fp(0),
        topic: topic(1),
        priority: Priority(0),
        deadline: None,
        cost: Cost(1),
        expires,
        latest: Some((compact(0), sequence)),
        meta: b"",
        payload: b"p",
    };
    let expires = (from == From_::Dead || from == From_::Discarded).then_some(WallSecs(101));
    let Ok(Published::New(id)) = q.publish(publish(0, 1, expires)) else {
        panic!("published");
    };
    let mut token = ClaimToken {
        id,
        subscription: sub(0),
        fence: 0,
    };
    let claim = |q: &mut Q<'_>| match q.claim_next(&topic(1), &sub(0), &Default::default()) {
        Ok(Claim::Message(c)) => c.token,
        other => panic!("{other:?}"),
    };
    match from {
        From_::Waiting => {}
        From_::Held => {
            token = claim(q);
            q.release(&token, Some(HoldReason::Backoff)).unwrap();
        }
        From_::Leased => token = claim(q),
        From_::Owned | From_::Acked => {
            token = claim(q);
            q.ack(&token).unwrap();
            if from == From_::Acked {
                q.complete(id, &sub(0)).unwrap();
            }
        }
        From_::Superseded => {
            q.publish(publish(1, 2, None)).unwrap();
            let next = MessageId {
                number: id.number + 1,
                ..id
            };
            q.cancel(next).unwrap();
        }
        From_::Cancelled => q.cancel(id).unwrap(),
        From_::Dead | From_::Discarded => {
            clocks.wall.set(Some(101));
            q.maintain().unwrap();
            if from == From_::Discarded {
                q.discard(id, Some(&sub(0))).unwrap();
            }
        }
    }
    (id, token)
}

fn state_of(q: &Q<'_>, id: MessageId) -> From_ {
    let view = q.get(id).unwrap().unwrap();
    match view.state {
        MessageState::Acked => From_::Acked,
        MessageState::Superseded => From_::Superseded,
        MessageState::Cancelled => From_::Cancelled,
        MessageState::Discarded => From_::Discarded,
        MessageState::Live => match view.deliveries[0].state {
            DeliveryState::Waiting if view.deliveries[0].hold.is_none() => From_::Waiting,
            DeliveryState::Waiting => From_::Held,
            DeliveryState::Leased => From_::Leased,
            DeliveryState::Owned => From_::Owned,
            DeliveryState::Dead { .. } => From_::Dead,
            other => panic!("a settled delivery on a live message: {other:?}"),
        },
    }
}

fn apply(q: &mut Q<'_>, id: MessageId, token: &ClaimToken, op: Op) -> Then {
    let name = sub(0);
    let result = match op {
        Op::Claim => match q.claim_next(&topic(1), &name, &Default::default()) {
            Ok(Claim::Message(_)) => Ok(()),
            Ok(_) => return Then::Nothing,
            Err(e) => Err(e),
        },
        Op::Ack => q.ack(token),
        Op::Renew => q.renew(token),
        Op::Release => q.release(token, None),
        Op::Unhold => q.unhold(id, &name),
        Op::Complete => q.complete(id, &name),
        Op::Cancel => q.cancel(id),
        Op::Reprioritize => q.reprioritize(id, Priority(9), None),
        Op::Transfer => q.transfer(id, &topic(0)),
        Op::Replay => {
            let again = Replay {
                key: key(7),
                fingerprint: fp(0),
                expires: None,
            };
            q.replay(id, Some(&name), again).map(drop)
        }
        Op::Discard => q.discard(id, Some(&name)),
    };
    match result {
        Ok(()) => Then::Goes(state_of(q, id)),
        Err(QueueError::StaleClaim) => Then::Stale,
        Err(QueueError::NotAllowed) => Then::Refused,
        Err(e) => panic!("{e:?}"),
    }
}

#[test]
fn every_state_times_every_operation() {
    for from in STATES {
        for op in EVERY {
            let at = format!("{from:?} {op:?}");
            let clocks = Clocks::default();
            clocks.wall.set(Some(100));
            let mut medium = MemoryMedium::new(GEOMETRY);
            let (mut q, _) = Public
                .open(&mut medium, LIMITS, config(), clocks.clone())
                .unwrap();
            let (id, token) = brought_to(&mut q, &clocks, from);
            assert_eq!(state_of(&q, id), from, "{at}: set up");
            let before = q.get(id);
            let got = apply(&mut q, id, &token, op);
            assert_eq!(got, expected(from, op), "{at}");
            if !matches!(got, Then::Goes(_)) {
                assert_eq!(q.get(id), before, "{at}: a refusal changes nothing");
            }
        }
    }
}
