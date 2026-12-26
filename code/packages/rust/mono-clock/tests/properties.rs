//! The numbered properties of DIO01, each run by the property engine with a
//! fixed seed, once against the real code and once against a deliberately
//! broken mutant that the property must reject.
//!
//! Each property takes the operation under test as a parameter, so a mutant is
//! just another function: nothing is patched.

use core::time::Duration;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use mono_clock::{MonoClock, SimClock, Ticks, Wait};

const SEED: u64 = 0x0D10_0001;

/// `is_ci: true` makes failures report a digest, never the generated input.
fn options() -> PbtOptions {
    PbtOptions {
        num_tests: 2_000,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    }
}

fn check<T, P>(gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    check_property(SEED, &options(), |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

/// Values that sit on the edges as often as in the middle.
fn edge_u64(rng: &mut SplitMix64) -> u64 {
    match rng.bounded(4) {
        0 => rng.bounded(16),
        1 => u64::MAX - rng.bounded(16),
        2 => rng.bounded(1 << 30),
        _ => rng.next_u64(),
    }
}

type Add = fn(Ticks, Duration) -> Ticks;

/// MC-P1: `now` never decreases over any sequence of advances.
fn mc_p1(add: Add) -> Verdict {
    check(
        |rng| {
            let n = rng.bounded(12);
            (0..n).map(|_| edge_u64(rng)).collect::<Vec<u64>>()
        },
        move |steps| {
            let mut now = Ticks(0);
            steps.iter().all(|&us| {
                let next = add(now, Duration::from_micros(us));
                let ok = next >= now;
                now = next;
                ok
            })
        },
    )
}

#[test]
fn mc_p1_now_never_decreases() {
    assert_eq!(mc_p1(Ticks::saturating_add), Verdict::Pass);
    // The real clock, not only the arithmetic it is built from.
    assert_eq!(
        check(
            |rng| (edge_u64(rng), edge_u64(rng)),
            |&(a, b)| {
                let clock = SimClock::new();
                clock.advance(Duration::from_micros(a));
                let first = clock.now();
                clock.advance(Duration::from_micros(b));
                clock.now() >= first
            }
        ),
        Verdict::Pass
    );
    // Mutant: wrapping add.
    let wrapping: Add = |t, d| Ticks(t.0.wrapping_add(d.as_micros() as u64));
    assert_ne!(mc_p1(wrapping), Verdict::Pass);
}

type Since = fn(Ticks, Ticks) -> Duration;

/// MC-P2: the time since a later instant is zero.
fn mc_p2(since: Since) -> Verdict {
    check(
        |rng| (edge_u64(rng), edge_u64(rng)),
        move |&(a, b)| {
            let (now, earlier) = (Ticks(a.min(b)), Ticks(a.max(b)));
            since(now, earlier) == Duration::ZERO
                && since(earlier, now) == Duration::from_micros(earlier.0 - now.0)
        },
    )
}

#[test]
fn mc_p2_since_a_later_instant_is_zero() {
    assert_eq!(mc_p2(Ticks::saturating_since), Verdict::Pass);
    // Mutant: wrapping subtraction.
    let wrapping: Since = |a, b| Duration::from_micros(a.0.wrapping_sub(b.0));
    assert_ne!(mc_p2(wrapping), Verdict::Pass);
}

type Expired = fn(Wait, Ticks) -> bool;

/// MC-P3: `Wait::after(c, d)` is expired exactly when `c` has advanced by at
/// least `d` (in whole microseconds, rounded up) plus one tick, or at once if
/// `d` is zero. Start and `d` are kept small
/// enough that the deadline does not saturate; saturation is in `hostile.rs`.
fn mc_p3(expired: Expired) -> Verdict {
    check(
        |rng| {
            let d_ns = rng.bounded(5_000);
            // Land on and around the boundary often.
            let moved_us = rng.bounded(8);
            (rng.bounded(1 << 32), d_ns, moved_us)
        },
        move |&(start, d_ns, moved_us)| {
            let clock = SimClock::new();
            clock.advance(Duration::from_micros(start));
            let d = Duration::from_nanos(d_ns);
            let wait = Wait::after(&clock, d);
            clock.advance(Duration::from_micros(moved_us));
            let needed = if d.is_zero() {
                0
            } else {
                d_ns.div_ceil(1_000) + 1
            };
            expired(wait, clock.now()) == (moved_us >= needed)
        },
    )
}

#[test]
fn mc_p3_expiry_is_exact() {
    assert_eq!(mc_p3(|w, now| w.is_expired(now)), Verdict::Pass);
    // Mutant: `>` where `>=` belongs.
    let strict: Expired = |w, now| matches!(w, Wait::Until(t) if now > t);
    assert_ne!(mc_p3(strict), Verdict::Pass);
}

/// A clock like a real one: time is finer than a tick, and a reading is that
/// hidden time rounded *down* to whole microseconds.
struct Coarse(u64);
impl MonoClock for Coarse {
    fn now(&self) -> Ticks {
        Ticks(self.0 / 1_000)
    }
}

type After = fn(&dyn MonoClock, Duration) -> Wait;

/// MC-P3, second half: wherever inside a tick the wait starts, it is never
/// expired before the requested time has really passed.
fn mc_p3_never_early(after: After) -> Verdict {
    check(
        |rng| (rng.bounded(1 << 30), rng.bounded(5_000), rng.bounded(8_000)),
        move |&(start_ns, d_ns, passed_ns)| {
            let wait = after(&Coarse(start_ns), Duration::from_nanos(d_ns));
            let now = Coarse(start_ns + passed_ns).now();
            !wait.is_expired(now) || passed_ns >= d_ns
        },
    )
}

#[test]
fn mc_p3_never_early_from_any_sub_tick_start() {
    assert_eq!(mc_p3_never_early(Wait::after), Verdict::Pass);
    // Mutant: no extra tick for the part of the current one already gone.
    let truncating: After = |c, d| Wait::Until(c.now().saturating_add(d));
    assert_ne!(mc_p3_never_early(truncating), Verdict::Pass);
    // The worst case by hand: start at the last nanosecond of tick 0.
    let wait = Wait::after(&Coarse(999), Duration::from_micros(1));
    assert!(!wait.is_expired(Coarse(1_000).now()), "1 ns has passed");
    assert!(wait.is_expired(Coarse(2_000).now()));
}

type Share = fn(&SimClock) -> SimClock;

/// MC-P4: clones of one `SimClock` agree.
fn mc_p4(share: Share) -> Verdict {
    check(
        |rng| (rng.bounded(1 << 30), rng.bounded(1 << 30)),
        move |&(a, b)| {
            let clock = SimClock::new();
            let other = share(&clock);
            clock.advance(Duration::from_micros(a));
            other.advance(Duration::from_micros(b));
            clock.now() == other.now() && clock.now() == Ticks(a + b)
        },
    )
}

#[test]
fn mc_p4_clones_agree() {
    assert_eq!(mc_p4(SimClock::clone), Verdict::Pass);
    // Mutant: the "clone" copies the value instead of sharing it.
    let copy: Share = |c| {
        let fresh = SimClock::new();
        fresh.advance(c.now().saturating_since(Ticks(0)));
        fresh
    };
    assert_ne!(mc_p4(copy), Verdict::Pass);
}
