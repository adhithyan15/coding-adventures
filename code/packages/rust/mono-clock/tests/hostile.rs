//! Extreme inputs and the smoke test of the host adapter.

use core::time::Duration;

use mono_clock::{MonoClock, Pacer, SimClock, StdClock, Ticks, Wait};

#[test]
fn duration_max_saturates() {
    assert_eq!(Ticks(0).saturating_add(Duration::MAX), Ticks(u64::MAX));
    assert_eq!(
        Ticks(u64::MAX).saturating_add(Duration::MAX),
        Ticks(u64::MAX)
    );
}

#[test]
fn advance_at_the_end_of_time_stays_there() {
    let clock = SimClock::new();
    clock.advance(Duration::MAX);
    clock.advance(Duration::from_micros(1));
    assert_eq!(clock.now(), Ticks(u64::MAX));
    let wait = Wait::after(&clock, Duration::from_secs(1));
    assert!(wait.is_expired(clock.now()), "no later instant exists");
}

#[test]
fn a_sub_microsecond_deadline_is_not_already_expired() {
    let clock = SimClock::default();
    let wait = Wait::after(&clock, Duration::from_nanos(1));
    assert!(!wait.is_expired(clock.now()));
    let mut pacer = clock.clone();
    pacer.pause(Duration::from_nanos(1));
    assert!(!wait.is_expired(clock.now()), "the extra tick");
    pacer.pause(Duration::from_nanos(1));
    assert!(wait.is_expired(clock.now()));
}

#[test]
fn zero_duration_is_expired_at_once_and_no_wait_never_is() {
    let clock = SimClock::new();
    assert!(Wait::after(&clock, Duration::ZERO).is_expired(clock.now()));
    assert!(!Wait::NoWait.is_expired(Ticks(u64::MAX)));
}

#[test]
fn saturating_since_covers_the_whole_range() {
    assert_eq!(
        Ticks(u64::MAX).saturating_since(Ticks(0)),
        Duration::from_micros(u64::MAX)
    );
}

#[test]
fn may_retry_allows_no_wait_one_attempt_only() {
    assert!(!Wait::NoWait.may_retry(Ticks(0)));
}

#[test]
fn may_retry_is_true_while_live_and_false_once_expired() {
    let wait = Wait::Until(Ticks(5));
    assert!(wait.may_retry(Ticks(4)));
    assert!(!wait.may_retry(Ticks(5)));
    assert!(!wait.may_retry(Ticks(u64::MAX)));
}

#[test]
fn after_capped_clamps_an_untrusted_timeout() {
    let clock = SimClock::new();
    let max = Duration::from_secs(1);
    assert_eq!(
        Wait::after_capped(&clock, Duration::MAX, max),
        Wait::after(&clock, max)
    );
    let short = Duration::from_micros(3);
    assert_eq!(
        Wait::after_capped(&clock, short, max),
        Wait::after(&clock, short)
    );
}

/// The host adapter asserts only monotonicity, never elapsed wall time.
#[test]
fn std_clock_never_goes_backwards() {
    let mut clock = StdClock::new();
    let first = clock.now();
    clock.pause(Duration::from_micros(1));
    let second = clock.now();
    assert!(second >= first);
}
