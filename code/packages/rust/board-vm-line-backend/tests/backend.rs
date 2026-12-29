//! Each operation's order of line calls, each refusal, and each line failing.

use board_vm_line_backend::fake::{Call, Failure, FakeLines, Target};
use board_vm_line_backend::{i2c_error, BoardPolicy, I2cBus, I2cFault, LineBackend, Recovery};
use board_vm_runtime::{GpioMode, HalError, Level};

struct Any;

impl BoardPolicy for Any {
    const I2C_BUSES: &'static [I2cBus] = &[I2cBus {
        bus: 0,
        sda: 21,
        scl: 22,
    }];
    const I2C_MAX_WRITE: usize = 31;
    const I2C_MAX_READ: usize = 32;
    const I2C_BOUND_US: u32 = 25_000;
    const I2C_GUARD_MS: u32 = 50;
    const I2C_RECOVERY_BOUND_US: u32 = 5_000;
    const ADC_BITS: u8 = 12;
    const ADC_BOUND_US: u32 = 1_000;
    const PWM_CHANNELS: u8 = 2;

    fn pwm_channel(_: u8) -> Option<u8> {
        None
    }
}

/// Channels fixed by the pin, as on the Pico.
struct Fixed;

impl BoardPolicy for Fixed {
    const I2C_BUSES: &'static [I2cBus] = &[];
    const I2C_MAX_WRITE: usize = 32;
    const I2C_MAX_READ: usize = 32;
    const I2C_BOUND_US: u32 = 25_000;
    const I2C_GUARD_MS: u32 = 50;
    const I2C_RECOVERY_BOUND_US: u32 = 5_000;
    const ADC_BITS: u8 = 16;
    const ADC_BOUND_US: u32 = 1_000;
    const PWM_CHANNELS: u8 = 16;

    fn pwm_channel(pin: u8) -> Option<u8> {
        // Pin 99 stands for a policy that names a channel it does not have.
        Some(if pin == 99 { 16 } else { pin % 16 })
    }
}

type Backend<P = Any> = LineBackend<FakeLines, P, (), (), ()>;

fn backend<P: BoardPolicy>() -> Backend<P> {
    LineBackend::new(FakeLines::new())
}

fn open() -> Backend {
    let mut board = backend::<Any>();
    board.open_i2c(0).unwrap();
    board.lines_mut().calls.clear();
    board
}

#[test]
fn an_output_drives_nothing_until_written_and_latches_first() {
    let mut board = backend::<Any>();
    board.configure_gpio(4, GpioMode::Output).unwrap();
    assert!(board.lines().driven.is_empty());
    board.write_gpio(4, Level::High).unwrap();
    assert_eq!(
        board.lines().names(),
        ["disconnect", "set_latch", "enable_output"]
    );
    assert_eq!(board.read_gpio(4), Ok(Level::High));
    board.write_gpio(4, Level::Low).unwrap();
    assert_eq!(board.read_gpio(4), Ok(Level::Low));
    board.release_gpio(4).unwrap();
    assert!(board.lines().driven.is_empty());
}

#[test]
fn inputs_take_their_pull() {
    let mut board = backend::<Any>();
    for (mode, level) in [
        (GpioMode::Input, Level::Low),
        (GpioMode::InputPullup, Level::High),
        (GpioMode::InputPulldown, Level::Low),
    ] {
        board.configure_gpio(4, mode).unwrap();
        assert_eq!(board.read_gpio(4), Ok(level), "{mode:?}");
        assert!(board.lines().driven.is_empty());
    }
}

#[test]
fn every_failing_gpio_line_is_a_board_fault_and_recovers() {
    for line in [
        "disconnect",
        "configure_input",
        "set_latch",
        "enable_output",
        "read_level",
    ] {
        for failure in [Failure::Refused, Failure::AfterEffect] {
            let mut board = backend::<Any>();
            board.lines_mut().failing.insert(line, failure);
            let results = [
                board.configure_gpio(4, GpioMode::Output),
                board.configure_gpio(5, GpioMode::Input),
                board.write_gpio(4, Level::High),
                board.read_gpio(4).map(drop),
                board.release_gpio(4),
            ];
            assert!(results.contains(&Err(HalError::BoardFault)), "{line}");
            assert!(board.lines().faults_given > 0);
            board.lines_mut().failing.clear();
            assert_eq!(board.release_gpio(4), Ok(()));
            assert!(board.lines().driven.is_empty());
        }
    }
}

#[test]
fn sleep_waits_that_long_and_feeds_the_watchdog() {
    let mut board = backend::<Any>();
    board.sleep_ms(30).unwrap();
    assert_eq!(board.now_ms(), 30);
    assert!(board.lines().feeds >= 30);
    board.sleep_ms(0).unwrap();
}

#[test]
fn a_stopped_clock_cannot_keep_the_watchdog_fed() {
    let mut board = backend::<Any>();
    board.lines_mut().clock_stopped = true;
    assert_eq!(board.sleep_ms(10), Err(HalError::BoardFault));
    assert_eq!(board.lines().feeds, 22);
}

#[test]
fn a_failed_feed_ends_the_sleep() {
    let mut board = backend::<Any>();
    board.lines_mut().failing.insert("feed", Failure::Refused);
    assert_eq!(board.sleep_ms(10), Err(HalError::BoardFault));
}

#[test]
fn a_conversion_is_scaled_to_the_whole_range() {
    let mut board = backend::<Any>();
    for (raw, scaled) in [(0, 0), (1, 16), (0x800, 0x8008), (0xfff, 0xffff)] {
        board.lines_mut().adc_value = Some(raw);
        board.lines_mut().adc_polls = 3;
        assert_eq!(board.read_adc(32), Ok(scaled));
    }
    let mut last = None;
    for raw in 0..=0xfff {
        board.lines_mut().adc_value = Some(raw);
        let now = board.read_adc(32).unwrap();
        assert!(last < Some(now));
        last = Some(now);
    }
    let mut wide = backend::<Fixed>();
    wide.lines_mut().adc_value = Some(0x1234);
    assert_eq!(wide.read_adc(32), Ok(0x1234));
}

#[test]
fn a_reading_wider_than_the_converter_is_a_fault() {
    let mut board = backend::<Any>();
    board.lines_mut().adc_value = Some(0x1000);
    assert_eq!(board.read_adc(32), Err(HalError::BoardFault));
}

#[test]
fn a_conversion_that_never_ends_is_bounded_by_time_and_by_count() {
    for stopped in [false, true] {
        let mut board = backend::<Any>();
        board.lines_mut().adc_value = None;
        board.lines_mut().clock_stopped = stopped;
        assert_eq!(board.read_adc(32), Err(HalError::BoardFault));
        assert!(board.lines().calls.len() <= 103);
        board.lines_mut().adc_value = Some(0);
        assert_eq!(board.read_adc(32), Ok(0));
    }
    let mut slow = backend::<Any>();
    slow.lines_mut().adc_value = None;
    slow.lines_mut().read_costs_us = 600;
    assert_eq!(slow.read_adc(32), Err(HalError::BoardFault));
    assert!(slow.lines().calls.len() < 10);
}

#[test]
fn a_failing_converter_is_a_board_fault() {
    for line in ["start", "poll"] {
        let mut board = backend::<Any>();
        board.lines_mut().failing.insert(line, Failure::Refused);
        assert_eq!(board.read_adc(32), Err(HalError::BoardFault));
        board.lines_mut().failing.clear();
        assert_eq!(board.read_adc(32), Ok(0));
    }
}

#[test]
fn the_duty_is_set_before_a_channel_is_attached_once() {
    let mut board = backend::<Any>();
    board.write_pwm(4, 100).unwrap();
    board.write_pwm(4, u16::MAX).unwrap();
    assert_eq!(
        board.lines().calls,
        [
            Call("set_duty", 0, 100),
            Call("pwm_attach", 0, 4),
            Call("set_duty", 0, 65_536),
        ]
    );
}

#[test]
fn channels_run_out_and_a_release_frees_one() {
    let mut board = backend::<Any>();
    board.write_pwm(4, 1).unwrap();
    board.write_pwm(5, 1).unwrap();
    assert_eq!(board.write_pwm(13, 1), Err(HalError::ResourceBusy));
    board.release_pwm(4).unwrap();
    board.write_pwm(13, 1).unwrap();
    assert_eq!(board.lines().pwm.get(&0), Some(&13));
    board.release_pwm(5).unwrap();
    board.release_pwm(13).unwrap();
    board.release_pwm(14).unwrap(); // never driven
    assert!(board.lines().pwm.is_empty() && board.lines().driven.is_empty());
}

#[test]
fn a_fixed_channel_is_shared_by_pins_sixteen_apart() {
    let mut board = backend::<Fixed>();
    board.write_pwm(1, 1).unwrap();
    assert_eq!(board.write_pwm(17, 1), Err(HalError::ResourceBusy));
    board.write_pwm(1, 2).unwrap();
    assert_eq!(board.write_pwm(99, 1), Err(HalError::UnsupportedMode));
    board.release_pwm(1).unwrap();
    board.write_pwm(17, 1).unwrap();
}

#[test]
fn a_failed_attach_is_undone_even_if_it_took_effect() {
    for failure in [Failure::Refused, Failure::AfterEffect] {
        let mut board = backend::<Any>();
        board.lines_mut().failing.insert("pwm_attach", failure);
        assert_eq!(board.write_pwm(4, 1), Err(HalError::BoardFault));
        assert!(board.lines().driven.is_empty() && board.lines().pwm.is_empty());
        board.lines_mut().failing.clear();
        board.write_pwm(4, 1).unwrap();
    }
}

#[test]
fn a_channel_that_will_not_detach_stays_taken_until_it_does() {
    let mut board = backend::<Any>();
    board.write_pwm(4, 1).unwrap();
    board.write_pwm(5, 1).unwrap();
    board
        .lines_mut()
        .failing
        .insert("pwm_detach", Failure::Refused);
    assert_eq!(board.release_pwm(4), Err(HalError::BoardFault));
    assert_eq!(board.write_pwm(13, 1), Err(HalError::ResourceBusy));
    board.lines_mut().failing.clear();
    board.release_pwm(4).unwrap();
    board.write_pwm(13, 1).unwrap();
}

#[test]
fn a_duty_that_will_not_set_attaches_nothing() {
    let mut board = backend::<Any>();
    board
        .lines_mut()
        .failing
        .insert("set_duty", Failure::AfterEffect);
    assert_eq!(board.write_pwm(4, 1), Err(HalError::BoardFault));
    assert!(board.lines().pwm.is_empty());
}

#[test]
fn transfers_are_guarded_and_carry_their_bytes() {
    let mut board = open();
    board.lines_mut().i2c_reply = vec![0x60];
    board.write_i2c_u8(0, 0x76, 0xd0).unwrap();
    assert_eq!(board.read_i2c_u8(0, 0x76), Ok(0x60));
    assert_eq!(
        board.read_i2c(0, 0x76, 3).unwrap().as_slice(),
        [0x60, 0x60, 0x60]
    );
    assert_eq!(
        board.transfer_i2c(0, 0x76, &[0xd0], 1).unwrap().as_slice(),
        [0x60]
    );
    assert_eq!(board.lines().names()[..3], ["arm", "write", "disarm"]);
    assert_eq!(board.lines().i2c_written[0], (0x76, vec![0xd0]));
}

#[test]
fn what_cannot_be_sent_is_refused_before_anything_is_touched() {
    let mut board = open();
    let long = [0u8; 32]; // one over this board's longest write
    assert_eq!(
        board.write_i2c(0, 0x76, &long),
        Err(HalError::UnsupportedMode)
    );
    assert_eq!(board.read_i2c(0, 0x76, 33), Err(HalError::UnsupportedMode));
    assert_eq!(
        board.write_i2c_u8(0, 0x80, 1),
        Err(HalError::UnsupportedMode)
    );
    assert_eq!(board.write_i2c_u8(1, 0x76, 1), Err(HalError::InvalidPin));
    assert_eq!(board.open_i2c(1), Err(HalError::InvalidPin));
    assert_eq!(board.close_i2c(1), Err(HalError::InvalidPin));
    assert!(board.lines().calls.is_empty());
}

#[test]
fn a_nack_needs_no_recovery() {
    let mut board = open();
    board.lines_mut().i2c_fault = Some(I2cFault::Nack);
    assert_eq!(board.read_i2c_u8(0, 0x76), Err(HalError::UnsupportedMode));
    assert!(!board.lines().names().contains(&"detach"));
    board.lines_mut().i2c_fault = None;
    assert_eq!(board.read_i2c_u8(0, 0x76), Ok(0));
}

/// Recover from a transfer that found `target` part way through a byte.
fn recovers_from(target: Target) {
    let mut board = open();
    board.lines_mut().target = Some(target);
    assert_eq!(
        board.write_i2c_u8(0, 0x76, 1),
        Err(HalError::UnsupportedMode),
        "{target:?}"
    );
    assert_eq!(board.lines().target, None, "{target:?}");
    assert!(!board.lines().detached && !board.lines().guard_armed);
    assert_eq!(board.write_i2c_u8(0, 0x76, 1), Ok(()), "{target:?}");
}

/// A read cut off at every bit position, of every byte: a 1 bit leaves SDA
/// high now and the next 0 bit pulls it low again.
#[test]
fn an_interrupted_read_is_freed_at_every_bit_position() {
    for byte in 0..=u8::MAX {
        for bit in 0..=8 {
            for acked in [false, true] {
                recovers_from(Target::Sending { byte, bit, acked });
            }
        }
    }
}

#[test]
fn an_interrupted_write_is_freed_at_every_bit_position() {
    for bits in 0..=8 {
        recovers_from(Target::Receiving {
            bits,
            acking: false,
        });
    }
    recovers_from(Target::Receiving {
        bits: 8,
        acking: true,
    });
}

/// Nine clocks with SDA released, whatever SDA reads meanwhile: a sender cut
/// off just after an acknowledge needs all nine to reach its next one.
#[test]
fn recovery_always_makes_exactly_nine_clocks_before_its_stop() {
    for target in [
        None,
        Some(Target::Sending {
            byte: 0,
            bit: 8,
            acked: true,
        }),
    ] {
        let mut board = open();
        board.lines_mut().i2c_fault = Some(I2cFault::Timeout);
        board.lines_mut().target = target;
        let _ = board.write_i2c_u8(0, 0x76, 1);
        assert_eq!(board.lines().free_clocks, 9, "{target:?}");
    }
}

#[test]
fn a_held_scl_stops_recovery_before_any_clock() {
    let mut board = open();
    board.lines_mut().scl_stuck = true;
    assert_eq!(board.write_i2c_u8(0, 0x76, 1), Err(HalError::BoardFault));
    assert!(!board.lines().names().contains(&"drive_scl_low"));
}

#[test]
fn a_bus_that_cannot_be_freed_is_a_board_fault_that_does_not_latch() {
    for (sda, scl) in [(true, false), (false, true)] {
        let mut board = open();
        board.lines_mut().sda_stuck = sda;
        board.lines_mut().scl_stuck = scl;
        assert_eq!(board.write_i2c_u8(0, 0x76, 1), Err(HalError::BoardFault));
        assert!(!board.lines().detached, "the peripheral is given back");
        assert_eq!(
            board.close_i2c(0),
            Ok(()),
            "a stuck bus does not stop a close"
        );
        board.lines_mut().sda_stuck = false;
        board.lines_mut().scl_stuck = false;
        board.open_i2c(0).unwrap();
        assert_eq!(board.write_i2c_u8(0, 0x76, 1), Ok(()));
    }
}

/// A recovery that frees the bus but takes too long, at any step, is stuck.
#[test]
fn a_recovery_past_its_bound_is_stuck() {
    for line in ["detach", "release_scl", "drive_sda_low", "attach"] {
        let mut board = open();
        board.lines_mut().i2c_fault = Some(I2cFault::Timeout);
        board.lines_mut().costs_us.insert(line, 6_000);
        assert_eq!(
            board.write_i2c_u8(0, 0x76, 1),
            Err(HalError::BoardFault),
            "{line}"
        );
    }
}

#[test]
fn every_failing_recovery_pin_call_is_a_board_fault_and_recovery_still_tidies() {
    for line in [
        "detach",
        "drive_scl_low",
        "release_scl",
        "drive_sda_low",
        "release_sda",
        "read_sda",
        "read_scl",
        "attach",
    ] {
        let mut board = open();
        board.lines_mut().i2c_fault = Some(I2cFault::Arbitration);
        board.lines_mut().failing.insert(line, Failure::Refused);
        assert_eq!(
            board.write_i2c_u8(0, 0x76, 1),
            Err(HalError::BoardFault),
            "{line}"
        );
        assert!(board.lines().names().contains(&"attach"), "{line}");
        board.lines_mut().failing.clear();
        board.lines_mut().i2c_fault = None;
        board.open_i2c(0).unwrap();
        board.lines_mut().detached = false;
        assert_eq!(board.write_i2c_u8(0, 0x76, 1), Ok(()), "{line}");
    }
}

#[test]
fn recovery_only_ever_releases_or_pulls_low() {
    let mut board = open();
    board.lines_mut().target = Some(Target::Receiving {
        bits: 3,
        acking: false,
    });
    let _ = board.write_i2c_u8(0, 0x76, 1);
    let names = board.lines().names();
    assert!(names.contains(&"drive_scl_low"));
    assert!(!names.contains(&"enable_output") && !names.contains(&"set_latch"));
}

#[test]
fn no_guard_no_transfer() {
    for line in ["arm", "disarm"] {
        let mut board = open();
        board.lines_mut().failing.insert(line, Failure::Refused);
        assert_eq!(board.write_i2c_u8(0, 0x76, 1), Err(HalError::BoardFault));
        assert_eq!(board.lines().names().contains(&"write"), line == "disarm");
    }
}

#[test]
fn a_failing_peripheral_is_reported_and_close_tries_everything() {
    let mut board = backend::<Any>();
    board
        .lines_mut()
        .failing
        .insert("enable", Failure::AfterEffect);
    assert_eq!(board.open_i2c(0), Err(HalError::BoardFault));
    board.lines_mut().failing.clear();
    board
        .lines_mut()
        .failing
        .insert("disable", Failure::Refused);
    board.lines_mut().calls.clear();
    assert_eq!(board.close_i2c(0), Err(HalError::BoardFault));
    assert_eq!(
        board.lines().names(),
        ["disable", "disconnect", "disconnect"]
    );
    board.lines_mut().failing.clear();
    assert_eq!(board.close_i2c(0), Ok(()));
    assert!(board.lines().i2c_enabled.is_empty());
}

#[test]
fn the_error_mapping() {
    use I2cFault::*;
    for fault in [Nack, Arbitration, Timeout, Other] {
        assert_eq!(i2c_error(fault, None), HalError::UnsupportedMode);
        assert_eq!(
            i2c_error(fault, Some(Recovery::Freed)),
            HalError::UnsupportedMode
        );
        assert_eq!(
            i2c_error(fault, Some(Recovery::Stuck)),
            HalError::BoardFault
        );
    }
}

/// Seeded: any sequence of operations and line failures, then a release of
/// everything, leaves no pin driven and no channel held.
#[test]
fn after_releasing_everything_nothing_is_driven() {
    const PINS: [u8; 4] = [4, 5, 13, 14];
    const LINES: [&str; 8] = [
        "disconnect",
        "set_latch",
        "enable_output",
        "set_duty",
        "pwm_attach",
        "pwm_detach",
        "arm",
        "disable",
    ];
    for seed in 1..=500u64 {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut next = |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % bound as u64) as usize
        };
        let mut board = backend::<Any>();
        // The runtime gives a pin one owner: two pins are GPIO, two PWM.
        for _ in 0..40 {
            match next(9) {
                0 => drop(board.configure_gpio(PINS[next(2)], GpioMode::Output)),
                1 => drop(board.write_gpio(PINS[next(2)], Level::High)),
                2 => drop(board.release_gpio(PINS[next(2)])),
                3 => drop(board.write_pwm(PINS[2 + next(2)], 7)),
                4 => drop(board.release_pwm(PINS[2 + next(2)])),
                5 => drop(board.open_i2c(0)),
                6 => drop(board.write_i2c_u8(0, 0x76, 1)),
                7 => {
                    board
                        .lines_mut()
                        .failing
                        .insert(LINES[next(LINES.len())], Failure::AfterEffect);
                }
                _ => board.lines_mut().failing.clear(),
            }
        }
        board.lines_mut().failing.clear();
        for pin in PINS {
            board.release_gpio(pin).unwrap();
            board.release_pwm(pin).unwrap();
        }
        board.close_i2c(0).unwrap();
        let lines = board.lines();
        assert!(lines.driven.is_empty(), "seed {seed}");
        assert!(lines.pwm.is_empty(), "seed {seed}");
        assert!(lines.i2c_enabled.is_empty(), "seed {seed}");
    }
}

/// The longest time between two link polls, from `start` to `end`.
fn longest_gap(polls: &[u64], start: u64, end: u64) -> u64 {
    let mut previous = start;
    let mut longest = 0;
    for &at in polls.iter().chain(std::iter::once(&end)) {
        longest = longest.max(at - previous);
        previous = at;
    }
    longest
}

#[test]
fn every_wait_polls_the_link_at_least_each_millisecond() {
    use board_vm_line_backend::Clock;
    type Wait = fn(&mut Backend);
    let waits: [(&str, Wait); 3] = [
        ("sleep", |board| board.sleep_ms(250).unwrap()),
        ("conversion", |board| {
            board.lines_mut().adc_value = None;
            let _ = board.read_adc(26);
        }),
        ("recovery", |board| {
            board.lines_mut().sda_stuck = true;
            let _ = board.write_i2c_u8(0, 0x76, 1);
        }),
    ];
    for (name, wait) in waits {
        let mut board = open();
        let start = board.lines().now_us();
        board.lines_mut().polls.clear();
        wait(&mut board);
        let end = board.lines().now_us();
        assert!(!board.lines().polls.is_empty(), "{name}");
        assert!(
            longest_gap(&board.lines().polls, start, end) <= 1_000,
            "{name}"
        );
    }
}

/// Past its bound a recovery stops clocking, and does not merely report it.
#[test]
fn a_recovery_stops_clocking_once_its_bound_has_passed() {
    let mut board = open();
    board.lines_mut().i2c_fault = Some(I2cFault::Timeout);
    board.lines_mut().costs_us.insert("drive_scl_low", 6_000);
    assert_eq!(board.write_i2c_u8(0, 0x76, 1), Err(HalError::BoardFault));
    let clocks = board.lines().names();
    assert_eq!(
        clocks
            .iter()
            .filter(|name| **name == "drive_scl_low")
            .count(),
        1
    );
}
