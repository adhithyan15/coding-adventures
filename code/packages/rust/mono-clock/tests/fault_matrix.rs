//! `SimClock` injects no errors, but a test can make time misbehave with it in
//! two ways. Code written against these contracts must survive both.

use core::time::Duration;

use mono_clock::{MonoClock, Pacer, SimClock, Wait};

/// The bounded poll loop every caller should use: by deadline *and* count.
fn polls_until_given_up(clock: &dyn MonoClock, pacer: &mut dyn Pacer) -> u32 {
    let wait = Wait::after(clock, Duration::from_millis(5));
    let mut polls = 0;
    while polls < 100 && !wait.is_expired(clock.now()) {
        polls += 1;
        pacer.pause(Duration::from_millis(1));
    }
    polls
}

/// A pacer that lets no time pass: the clock stands still.
struct Stalled;
impl Pacer for Stalled {
    fn pause(&mut self, _d: Duration) {}
}

#[test]
fn time_stands_still() {
    let clock = SimClock::new();
    assert_eq!(polls_until_given_up(&clock, &mut Stalled), 100);
    // Once time moves again, deadlines work again.
    assert_eq!(polls_until_given_up(&clock, &mut clock.clone()), 5);
}

#[test]
fn time_leaps_forward() {
    let clock = SimClock::new();
    let before = Wait::after(&clock, Duration::from_secs(1));
    clock.advance(Duration::from_secs(3_600));
    assert!(before.is_expired(clock.now()));
    // A deadline taken after the leap is unaffected by it.
    assert_eq!(polls_until_given_up(&clock, &mut clock.clone()), 5);
}
