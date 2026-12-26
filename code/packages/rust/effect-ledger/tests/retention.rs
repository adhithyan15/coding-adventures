//! Forgetting is by age only, never by count, and an event a live message was
//! decided by is not forgotten under it (DQ05, "Retention and redelivery").

mod support;

use effect_ledger::*;
use support::*;

#[test]
fn a_burst_of_completions_never_makes_an_old_one_beginnable() {
    let mut medium = medium();
    let clocks = Clocks::default();
    clocks.wall.set(Some(1_000));
    let mut ledger = open(&mut medium, &clocks);
    for n in 0..6 {
        let t = token(ledger.begin(request(n)).unwrap());
        ledger.ended(&t, confirmed()).unwrap();
        ledger.maintain().unwrap();
    }
    assert_eq!(
        ledger.delivered(&key(0)),
        Ok(Delivered::Ended(EntryState::Done))
    );
}

#[test]
fn a_repeated_decision_never_re_arms_a_live_message_twice() {
    let mut medium = medium();
    let clocks = Clocks::default();
    clocks.wall.set(Some(1_000));
    let mut ledger = open(&mut medium, &clocks);
    let event = EventKey {
        key: key(100),
        fingerprint: Fingerprint([1; 32]),
    };
    let t = token(ledger.begin(request(0)).unwrap());
    ledger.ended(&t, Ended::Unknown(Outcome::empty())).unwrap();
    let retry = Resolve::Retry(Source::Person);
    ledger
        .resolve(&key(0), retry.clone(), Some(&event))
        .unwrap();
    let t = token(ledger.begin(request(0)).unwrap());
    ledger.ended(&t, Ended::Unknown(Outcome::empty())).unwrap();
    // Long after: the message is still live, and the same event comes again.
    clocks.wall.set(Some(1_000_000));
    ledger.maintain().unwrap();
    assert_eq!(
        ledger.resolve(&key(0), retry, Some(&event)),
        Ok(Resolved::AlreadyApplied(EntryState::Rearmed))
    );
}

/// A redelivery of a forgotten message is refused whatever the clock says:
/// stepped back, lost or far ahead. A message the ledger has never held is
/// held to the age limit by the clock as it is now.
#[test]
fn a_message_that_may_have_been_forgotten_or_is_too_old_is_never_begun() {
    let mut medium = medium();
    let clocks = Clocks::default();
    clocks.wall.set(Some(1_000));
    let mut ledger = open(&mut medium, &clocks);
    let old = |n, published: Option<u64>| Begin {
        published: published.map(WallSecs),
        ..request(n)
    };
    let t = token(ledger.begin(old(0, Some(1_000))).unwrap());
    ledger.ended(&t, confirmed()).unwrap();
    // Forgotten at age 200, and only then.
    clocks.wall.set(Some(1_199));
    ledger.maintain().unwrap();
    assert_eq!(
        ledger.delivered(&key(0)),
        Ok(Delivered::Ended(EntryState::Done))
    );
    clocks.wall.set(Some(1_200));
    ledger.maintain().unwrap();
    assert_eq!(ledger.get(&key(0)).map(|v| v.state), Some(EntryState::Done));
    assert_eq!(
        ledger.delivered(&key(0)),
        Ok(Delivered::Begin { attempt: 1 })
    );
    drop(ledger);
    for wall in [Some(1_000), Some(0), None, Some(4_000_000_000)] {
        clocks.wall.set(wall);
        let mut ledger = open(&mut medium, &clocks);
        // At or before the forgotten mark, or of unknown publication.
        assert_eq!(ledger.begin(old(0, Some(1_000))), Ok(Begun::TooOld));
        assert_eq!(ledger.begin(old(1, Some(999))), Ok(Begun::TooOld));
        assert_eq!(ledger.begin(old(1, None)), Ok(Begun::TooOld));
    }
    clocks.wall.set(Some(1_200));
    let mut ledger = open(&mut medium, &clocks);
    // Over the age limit, and further ahead than retention can cover.
    assert_eq!(ledger.begin(old(1, Some(1_100))), Ok(Begun::TooOld));
    assert_eq!(ledger.begin(old(1, Some(1_301))), Ok(Begun::TooOld));
    token(ledger.begin(old(1, Some(1_101))).unwrap());
}

#[test]
fn retention_must_outlast_redelivery() {
    for (retention_secs, ok) in [(99, false), (100, false), (101, true)] {
        let mut medium = medium();
        let config = LedgerConfig {
            retention_secs,
            ..config()
        };
        let clocks = Box::new(Clocks::default());
        let opened = Ledger::open(&mut medium, LIMITS, config, clocks, &mut Nonces).map(|_| ());
        assert_eq!(opened.is_ok(), ok, "{retention_secs}");
        if !ok {
            assert_eq!(opened, Err(LedgerError::BadConfig));
            assert!(
                medium.segment(0).iter().all(|&b| b == 0xFF),
                "nothing is written"
            );
        }
    }
}

/// A retry that carries an earlier publication time, or none, does not lower
/// the time the key completes at: the first delivery's still counts.
#[test]
fn a_later_attempt_never_lowers_the_publication_time() {
    for retry_published in [None, Some(WallSecs(1_000))] {
        let mut medium = medium();
        let clocks = Clocks::default();
        clocks.wall.set(Some(1_060));
        let mut ledger = open(&mut medium, &clocks);
        let first = Begin {
            published: Some(WallSecs(1_050)),
            ..request(0)
        };
        let t = token(ledger.begin(first.clone()).unwrap());
        let failed = Ended::Failed {
            retry: true,
            reason: Outcome::empty(),
        };
        ledger.ended(&t, failed).unwrap();
        let again = Begin {
            published: retry_published,
            ..request(0)
        };
        let t = token(ledger.begin(again).unwrap());
        clocks.wall.set(Some(600)); // the clock is behind at the end
        ledger.ended(&t, confirmed()).unwrap();
        clocks.wall.set(Some(1_300));
        ledger.maintain().unwrap();
        assert_eq!(
            ledger.delivered(&key(0)),
            Ok(Delivered::Begin { attempt: 1 }),
            "forgotten"
        );
        // The clock is behind again, so only the mark stands in the way.
        clocks.wall.set(Some(1_060));
        assert_eq!(
            ledger.begin(first),
            Ok(Begun::TooOld),
            "{retry_published:?}"
        );
    }
}

/// The age limit compares with the clock as it is, on both sides: one that is
/// behind by more than `retention_secs - max_message_age_secs` takes a fresh
/// message for one from the future.
#[test]
fn a_clock_far_behind_answers_too_old_to_fresh_messages() {
    let mut medium = medium();
    let clocks = Clocks::default();
    let mut ledger = open(&mut medium, &clocks);
    clocks.wall.set(Some(899)); // behind by 101; the slack is 100
    assert_eq!(ledger.begin(request(0)), Ok(Begun::TooOld));
    clocks.wall.set(Some(900));
    token(ledger.begin(request(0)).unwrap());
}
