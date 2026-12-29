//! The cycle clock against a fake counter: cycles to time, the 32-bit wrap,
//! and a counter that is absent or stops.

use board_vm_runtime::HalError;
use board_vm_uno_r4::cycle_clock::{
    hal_sleep, hal_time, sleep_ms, CycleClock, SleepLength, CYCLES_PER_MICROSECOND,
    CYCLES_PER_MILLISECOND,
};

#[test]
fn cycles_are_microseconds_and_milliseconds_at_48_mhz() {
    assert_eq!(CYCLES_PER_MICROSECOND, 48);
    assert_eq!(CYCLES_PER_MILLISECOND, 48_000);

    let mut clock = CycleClock::new();
    // The first read is the zero, whatever the counter holds.
    assert_eq!(clock.advance(1_000).cycles, 0);
    for (now, micros, millis) in [
        (1_047, 0, 0),
        (1_048, 1, 0),
        (1_000 + 47_999, 999, 0),
        (1_000 + 48_000, 1_000, 1),
        (1_000 + 480_000_000, 10_000_000, 10_000),
    ] {
        let reading = clock.advance(now);
        assert_eq!(
            (reading.micros(), reading.millis()),
            (micros, millis),
            "{now}"
        );
        assert!(reading.counted);
    }
}

#[test]
fn a_wrap_of_the_counter_loses_nothing() {
    let mut clock = CycleClock::new();
    clock.advance(0xFFFF_FF00);
    assert_eq!(clock.advance(0x0000_0100).cycles, 0x200);
    // Many wraps, each read less than a wrap after the last.
    let mut now = 0x0000_0100_u32;
    for _ in 0..10 {
        now = now.wrapping_add(0xF000_0000);
        clock.advance(now);
    }
    let reading = clock.advance(now.wrapping_add(1));
    assert_eq!(reading.cycles, 0x200 + 10 * 0xF000_0000_u64 + 1);
    // Past 32 bits of microseconds, `micros()` wraps and does not saturate.
    assert_eq!(reading.micros(), (reading.cycles / 48) as u32);
}

/// A counter moving `step` cycles a read, from just short of its wrap.
fn counter(step: u32) -> impl FnMut() -> u32 {
    let mut now = u32::MAX - 100;
    move || {
        now = now.wrapping_add(step);
        now
    }
}

#[test]
fn a_sleep_lasts_the_time_asked_across_the_wrap() {
    for ms in [0, 1, 7, 10_000, 100_000] {
        let step = 1_000_003;
        let mut count = counter(step);
        let mut clock = CycleClock::new();
        let mut elapsed = 0;
        let length = sleep_ms(
            || {
                let reading = clock.advance(count());
                elapsed = reading.cycles;
                reading
            },
            ms,
        );
        let target = u64::from(ms) * 48_000;
        assert_eq!(length, SleepLength::Measured, "{ms}");
        assert!(elapsed >= target, "{ms}: {elapsed}");
        assert!(elapsed < target + u64::from(step), "{ms}: {elapsed}");
    }
}

/// Inject a counter that never moves, check the sleep ends and says its
/// length is unknown, then let it run and check the next one is measured.
#[test]
fn a_counter_that_does_not_move_ends_the_sleep_and_says_so() {
    let mut clock = CycleClock::new();
    let mut reads = 0_u32;
    let length = sleep_ms(
        || {
            reads += 1;
            clock.advance(0)
        },
        5,
    );
    assert_eq!(length, SleepLength::Unknown);
    // A microsecond a read after the first: a bound, not a duration.
    assert_eq!(reads, 5_000 + 1);

    let mut count = counter(500);
    assert_eq!(
        sleep_ms(|| clock.advance(count()), 5),
        SleepLength::Measured
    );

    // One stopped read is enough to lose the claim.
    let mut calls = 0;
    let mut now = 1_u32;
    let length = sleep_ms(
        || {
            calls += 1;
            if calls != 3 {
                now = now.wrapping_add(1_000);
            }
            clock.advance(now)
        },
        1,
    );
    assert_eq!(length, SleepLength::Unknown);
}

/// A program's sleep faults when its length is unknown, having ended, and
/// the next sleep on a counter that runs again is accepted.
#[test]
fn a_program_is_told_of_a_sleep_of_unknown_length() {
    let mut clock = CycleClock::new();
    clock.advance(7);
    assert_eq!(hal_sleep(|| clock.advance(7), 3), Err(HalError::BoardFault));
    // Even a sleep of nothing, which only reads once.
    assert_eq!(hal_sleep(|| clock.advance(7), 0), Err(HalError::BoardFault));

    let mut count = counter(500);
    assert_eq!(hal_sleep(|| clock.advance(count()), 3), Ok(()));
}

/// A dead counter must not look alive: the clock a program or the runtime
/// reads stops at the last counted value, though `millis()` keeps moving so
/// the C++ core's timeouts still end. It stays lost when the counter returns.
#[test]
fn a_lost_clock_stops_and_faults_for_good() {
    let mut clock = CycleClock::new();
    clock.advance(0);
    let good = clock.advance(96_000);
    assert_eq!(hal_time(good), Ok(2));
    assert_eq!(good.trusted_millis(), 2);

    let mut last = good;
    for _ in 0..10_000 {
        last = clock.advance(96_000);
    }
    assert!(last.lost);
    assert_eq!(last.millis(), 12, "guessed time still moves");
    assert_eq!(last.trusted_millis(), 2, "counted time does not");
    assert_eq!(hal_time(last), Err(HalError::BoardFault));

    // The counter running again cannot vouch for the time already guessed.
    let after = clock.advance(96_000 + 48_000);
    assert!(after.counted && after.lost);
    assert_eq!(after.trusted_millis(), 2);
    assert_eq!(hal_time(after), Err(HalError::BoardFault));
}
