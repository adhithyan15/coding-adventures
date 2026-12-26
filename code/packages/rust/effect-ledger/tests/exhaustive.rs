//! The transition table, completely: every state an entry can be in, times
//! every operation that names one.
//!
//! What must never appear in the table: a step from `Awaiting` or `InDoubt` to
//! a new attempt other than through `resolve(Retry)`, and a step into `Done`
//! that carries no confirmation.

#[path = "../src/harness.rs"]
mod common;

use common::*;
use effect_ledger::*;
use record_log::{Log, MemoryMedium};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Origin {
    Never,
    Began,
    Awaiting,
    InDoubt,
    Rearmed,
    Done,
    Dead,
}

const STATES: [Origin; 7] = [
    Origin::Never,
    Origin::Began,
    Origin::Awaiting,
    Origin::InDoubt,
    Origin::Rearmed,
    Origin::Done,
    Origin::Dead,
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Op {
    Deliver,
    Begin,
    Renew,
    Checkpoint,
    Confirmed,
    Sent,
    FailedRetry,
    Failed,
    NotStarted,
    Unknown,
    Confirm,
    Retry,
    Abandon,
}

const OPS_: [Op; 13] = [
    Op::Deliver,
    Op::Begin,
    Op::Renew,
    Op::Checkpoint,
    Op::Confirmed,
    Op::Sent,
    Op::FailedRetry,
    Op::Failed,
    Op::NotStarted,
    Op::Unknown,
    Op::Confirm,
    Op::Retry,
    Op::Abandon,
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Then {
    /// The call succeeded and the entry is now here.
    Goes(Option<EntryState>),
    Stale,
    NotBeginnable(EntryState),
    NotAllowed(EntryState),
    NotFound,
}

fn state(from: Origin) -> Option<EntryState> {
    use EntryState as S;
    Some(match from {
        Origin::Never => return None,
        Origin::Began => S::Began,
        Origin::Awaiting => S::Awaiting,
        Origin::InDoubt => S::InDoubt,
        Origin::Rearmed => S::Rearmed,
        Origin::Done => S::Done,
        Origin::Dead => S::Dead,
    })
}

fn expected(from: Origin, op: Op) -> Then {
    use EntryState as S;
    use Origin as O;
    let same = Then::Goes(state(from));
    let refused = || match state(from) {
        None => Then::NotFound,
        Some(s) => Then::NotAllowed(s),
    };
    match op {
        Op::Deliver => match from {
            O::Began => Then::Goes(Some(S::InDoubt)),
            _ => same,
        },
        Op::Begin => match from {
            O::Never | O::Rearmed => Then::Goes(Some(S::Began)),
            _ => Then::NotBeginnable(state(from).unwrap()),
        },
        Op::Confirm | Op::Retry | Op::Abandon => match (from, op) {
            (O::Awaiting | O::InDoubt, Op::Confirm) => Then::Goes(Some(S::Done)),
            (O::Awaiting | O::InDoubt, Op::Retry) => Then::Goes(Some(S::Rearmed)),
            (O::Awaiting | O::InDoubt, _) => Then::Goes(Some(S::Dead)),
            // A re-armed entry can still be ended, not re-armed again.
            (O::Rearmed, Op::Confirm) => Then::Goes(Some(S::Done)),
            (O::Rearmed, Op::Abandon) => Then::Goes(Some(S::Dead)),
            _ => refused(),
        },
        _ if from != O::Began => Then::Stale,
        Op::Renew | Op::Checkpoint => same,
        Op::Confirmed => Then::Goes(Some(S::Done)),
        Op::Sent => Then::Goes(Some(S::Awaiting)),
        Op::FailedRetry | Op::NotStarted => Then::Goes(Some(S::Rearmed)),
        Op::Failed => Then::Goes(Some(S::Dead)),
        Op::Unknown => Then::Goes(Some(S::InDoubt)),
    }
}

type L<'a> = Ledger<Log<&'a mut MemoryMedium>>;

fn open<'a>(medium: &'a mut MemoryMedium, clocks: &Clocks) -> L<'a> {
    Public
        .open(medium, LIMITS, config(), clocks.clone())
        .unwrap()
        .0
}

fn begin(q: &mut L<'_>) -> Result<Begun, LedgerError<record_log::MediumError>> {
    q.begin(Begin {
        message: key(0),
        fingerprint: fp(0),
        scope: scope(0),
        on_in_doubt: OnInDoubt::Block,
        policy_rev: 1,
        published: Some(WallSecs(100)),
        within_secs: None,
        confirm_within: Some(5),
        meta: b"",
    })
}

/// A ledger with message 0 brought to `from`, and the token it had.
fn brought_to(q: &mut L<'_>, from: Origin) -> Token {
    let never = Token {
        message: key(0),
        epoch: 0,
        nonce: 0,
        attempt: 1,
    };
    if from == Origin::Never {
        return never;
    }
    let Ok(Begun::Token(token)) = begin(q) else {
        panic!("beginnable");
    };
    let done = Confirmation {
        kind: ConfirmKind::Device,
        evidence: Outcome::empty(),
    };
    let ended = match from {
        Origin::Began => return token,
        Origin::Awaiting => Ended::Sent(Outcome::empty()),
        Origin::InDoubt => Ended::Unknown(Outcome::empty()),
        Origin::Rearmed => Ended::NotStarted(Outcome::empty()),
        Origin::Done => Ended::Confirmed(done),
        _ => Ended::Failed {
            retry: false,
            reason: Outcome::empty(),
        },
    };
    q.ended(&token, ended).unwrap();
    token
}

fn apply(q: &mut L<'_>, t: &Token, op: Op) -> Then {
    let seen = Confirmation {
        kind: ConfirmKind::Person,
        evidence: Outcome::empty(),
    };
    let failed = |retry| Ended::Failed {
        retry,
        reason: Outcome::empty(),
    };
    let m = key(0);
    let result = match op {
        Op::Deliver => q.delivered(&m).map(|_| ()),
        Op::Begin => match begin(q) {
            Ok(Begun::Token(_)) => Ok(()),
            Ok(Begun::NotBeginnable(s)) => return Then::NotBeginnable(s),
            other => panic!("{other:?}"),
        },
        Op::Renew => q.renew(t),
        Op::Checkpoint => q.checkpoint(t, b"half"),
        Op::Confirmed => q.ended(t, Ended::Confirmed(seen)).map(|_| ()),
        Op::Sent => q.ended(t, Ended::Sent(Outcome::empty())).map(|_| ()),
        Op::FailedRetry => q.ended(t, failed(true)).map(|_| ()),
        Op::Failed => q.ended(t, failed(false)).map(|_| ()),
        Op::NotStarted => q.ended(t, Ended::NotStarted(Outcome::empty())).map(|_| ()),
        Op::Unknown => q.ended(t, Ended::Unknown(Outcome::empty())).map(|_| ()),
        Op::Confirm => q.resolve(&m, Resolve::Confirm(seen), None).map(|_| ()),
        Op::Retry => q
            .resolve(&m, Resolve::Retry(Source::Person), None)
            .map(|_| ()),
        Op::Abandon => q
            .resolve(&m, Resolve::Abandon(Outcome::empty()), None)
            .map(|_| ()),
    };
    match result {
        Ok(()) => Then::Goes(q.get(&m).map(|v| v.state)),
        Err(LedgerError::StaleToken) => Then::Stale,
        Err(LedgerError::NotAllowed { state }) => Then::NotAllowed(state),
        Err(LedgerError::NotFound) => Then::NotFound,
        Err(e) => panic!("{e:?}"),
    }
}

#[test]
fn every_state_times_every_operation() {
    for from in STATES {
        for op in OPS_ {
            let at = format!("{from:?} {op:?}");
            let clocks = Clocks::default();
            clocks.wall.set(Some(100));
            let mut medium = MemoryMedium::new(GEOMETRY);
            let mut q = open(&mut medium, &clocks);
            let token = brought_to(&mut q, from);
            let before = q.get(&key(0));
            let got = apply(&mut q, &token, op);
            assert_eq!(got, expected(from, op), "{at}");
            if !matches!(got, Then::Goes(..)) {
                assert_eq!(q.get(&key(0)), before, "{at}: a refusal changes nothing");
                continue;
            }
            let after = q.get(&key(0));
            if let Some(after) = &after {
                let confirmed = matches!(op, Op::Confirmed | Op::Confirm) || from == Origin::Done;
                assert_eq!(
                    after.confirmation.is_some(),
                    after.state == EntryState::Done && confirmed,
                    "{at}"
                );
            }
            // And it is all there after a restart.
            drop(q);
            let q = open(&mut medium, &clocks);
            let wanted = after.map(|mut v| {
                if v.state == EntryState::Began {
                    v.state = EntryState::InDoubt;
                }
                v
            });
            assert_eq!(q.get(&key(0)), wanted, "{at}");
        }
    }
}
