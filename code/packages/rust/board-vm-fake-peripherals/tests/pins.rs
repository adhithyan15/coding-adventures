//! LEDs, buttons, analog inputs and the record of releases.

use board_vm_fake_peripherals::*;

const LED: Led = Led {
    pin: 13,
    active_high: true,
};

fn new(clock: &VirtualClock) -> FakeBus<'_> {
    FakeBus::new(clock, BusConfig::default())
}

#[test]
fn an_output_has_three_states_and_releases_are_recorded() {
    let clock = VirtualClock::new();
    let mut bus = new(&clock);
    assert_eq!(LED.state(&mut bus), LedState::Undriven);
    bus.gpio_write(13, Level::High).unwrap();
    assert_eq!(LED.state(&mut bus), LedState::On);
    assert_eq!(bus.gpio_read(13, Pull::None), Ok(Level::High));
    clock.elapse_us(5);
    bus.gpio_write(13, Level::Low).unwrap();
    assert_eq!(LED.state(&mut bus), LedState::Off);
    assert_eq!(bus.gpio_read(13, Pull::Up), Ok(Level::Low));
    bus.release(13, ReleaseReason::Close).unwrap();
    assert_eq!(LED.state(&mut bus), LedState::Undriven);
    // Releasing again is still an event.
    bus.release(13, ReleaseReason::Stop).unwrap();
    bus.pwm_write(13, u16::MAX / 2).unwrap();
    assert_eq!(LED.state(&mut bus), LedState::Dimmed(499));
    bus.release(13, ReleaseReason::Fault).unwrap();
    bus.release(13, ReleaseReason::ProgramEnd).unwrap();

    let mut history = LED.history(&mut bus);
    let mut next = || history.next().map(|(e, s)| (e.at_us, e.change, s));
    assert_eq!(
        next(),
        Some((0, PinChange::Drive(PinDrive::High), LedState::On))
    );
    assert_eq!(
        next(),
        Some((5, PinChange::Drive(PinDrive::Low), LedState::Off))
    );
    for reason in [ReleaseReason::Close, ReleaseReason::Stop] {
        assert_eq!(
            next(),
            Some((5, PinChange::Release(reason), LedState::Undriven))
        );
    }
    assert_eq!(history.count(), 3);
    assert_eq!(bus.dropped_events(), 0);
}

#[test]
fn active_low_leds_and_pwm_ends() {
    let led = Led {
        pin: 1,
        active_high: false,
    };
    assert_eq!(led.state_of(PinDrive::Low), LedState::On);
    assert_eq!(led.state_of(PinDrive::High), LedState::Off);
    assert_eq!(led.state_of(PinDrive::Pwm(0)), LedState::On);
    assert_eq!(led.state_of(PinDrive::Pwm(u16::MAX)), LedState::Off);
    assert_eq!(led.state_of(PinDrive::Undriven), LedState::Undriven);
}

#[test]
fn an_unplugged_led_is_dark() {
    let clock = VirtualClock::new();
    let mut bus = new(&clock);
    bus.set_pin_faults(13, FaultPlan::new().unplugged(10, Some(20)))
        .unwrap();
    bus.gpio_write(13, Level::High).unwrap();
    clock.elapse_us(10);
    assert_eq!(LED.state(&mut bus), LedState::Undriven);
    clock.elapse_us(10);
    assert_eq!(LED.state(&mut bus), LedState::On);
}

#[test]
fn a_full_log_drops_the_oldest_and_says_so() {
    let clock = VirtualClock::new();
    let mut bus = new(&clock);
    for i in 0..PIN_LOG + 3 {
        clock.elapse_us(1);
        bus.pwm_write(4, i as u16).unwrap();
    }
    assert_eq!(bus.dropped_events(), 3);
    assert_eq!(bus.pin_events().count(), PIN_LOG);
    assert_eq!(bus.pin_events().next().unwrap().at_us, 4);
}

#[test]
fn a_pwm_pin_read_back_follows_the_duty() {
    let clock = VirtualClock::new();
    let mut bus = new(&clock);
    let mut highs = |duty| {
        bus.pwm_write(3, duty).unwrap();
        (0..400)
            .filter(|_| bus.gpio_read(3, Pull::None) == Ok(Level::High))
            .count()
    };
    assert_eq!(highs(0), 0);
    assert!((150..250).contains(&highs(u16::MAX / 2)));
    assert_eq!(highs(u16::MAX), 400);
}

#[test]
fn a_button_needs_a_pull_resistor() {
    let clock = VirtualClock::new();
    let mut bus = new(&clock);
    let button = Button::to_ground(1).press(100, 50);
    bus.connect(2, Input::Button(button), FaultPlan::new())
        .unwrap();
    let floating: [Level; 32] = core::array::from_fn(|_| bus.gpio_read(2, Pull::None).unwrap());
    assert!(floating.contains(&Level::Low) && floating.contains(&Level::High));
    assert_eq!(bus.gpio_read(2, Pull::Up), Ok(Level::High));
    assert_eq!(bus.gpio_read(2, Pull::Down), Ok(Level::Low));
    clock.elapse_us(120);
    assert_eq!(bus.gpio_read(2, Pull::Up), Ok(Level::Low));

    let supply = Button::to_supply(1).press(0, 1_000);
    bus.connect(3, Input::Button(supply), FaultPlan::new())
        .unwrap();
    assert_eq!(bus.gpio_read(3, Pull::Down), Ok(Level::High));
}

#[test]
fn a_button_bounces_then_settles() {
    let button = Button::to_ground(9)
        .with_bounce_us(2_000)
        .press(10_000, 20_000);
    let samples = |from: u64| (0..40).map(move |i| button.contacts_closed(from + i * 50));
    for edge in [10_000, 30_000] {
        assert!(samples(edge).any(|closed| closed));
        assert!(samples(edge).any(|closed| !closed));
    }
    assert!(!button.contacts_closed(9_999));
    assert!(samples(12_000).all(|closed| closed));
    assert!(samples(32_000).all(|closed| !closed));
    // The finger does not bounce.
    assert!(button.is_pressed(10_000) && !button.is_pressed(30_000));
}

#[test]
fn seeded_presses_repeat_and_stay_in_their_windows() {
    for seed in 0..50 {
        let button = Button::to_ground(seed).seeded_presses(MAX_PRESSES, 1_000_000);
        let same = Button::to_ground(seed).seeded_presses(MAX_PRESSES, 1_000_000);
        assert_eq!(button.presses(), same.presses());
        for (i, &(start, end)) in button.presses().iter().enumerate() {
            let window = i as u64 * 1_000_000;
            assert!(window <= start && start < end && end <= window + 1_000_000);
        }
    }
    let other = Button::to_ground(1).seeded_presses(2, 0);
    assert_eq!(other.presses().len(), 2);
}

#[test]
#[should_panic(expected = "too many presses")]
fn too_many_presses() {
    let _ = Button::to_ground(0).seeded_presses(MAX_PRESSES + 1, 1_000);
}

fn samples<const N: usize>(shape: AnalogShape<'_>, seed: u64) -> [u16; N] {
    let clock = VirtualClock::new();
    let mut bus = new(&clock);
    let source = Input::Analog(AnalogSource::new(shape, seed));
    bus.connect(14, source, FaultPlan::new()).unwrap();
    core::array::from_fn(|_| bus.adc_sample(14).unwrap())
}

#[test]
fn analog_shapes() {
    assert_eq!(samples(AnalogShape::Constant(7), 0), [7, 7]);
    let ramp = AnalogShape::Ramp {
        from: 65_000,
        to: 65_535,
        step: 256,
    };
    assert_eq!(samples(ramp, 0), [65_000, 65_256, 65_512, 65_000]);
    let replay = AnalogShape::Replay(&[5, 9]);
    assert_eq!(samples(replay, 0), [5, 9, 9]);
    let noisy = AnalogShape::Noise {
        mean: 100,
        spread: 200,
    };
    let a: [u16; 64] = samples(noisy, 3);
    assert_eq!(a, samples(noisy, 3));
    assert_ne!(a, samples(noisy, 4));
    assert!(a.iter().all(|&v| v <= 300) && a.contains(&0));
}

#[test]
fn analog_faults_floating_pins_and_recovery() {
    let clock = VirtualClock::new();
    let mut bus = new(&clock);
    let mut plan = FaultPlan::new().unplugged(100, Some(200));
    for (from, extreme) in [Extreme::High, Extreme::Low, Extreme::NoMeasurement]
        .into_iter()
        .enumerate()
    {
        plan = plan.with(FaultRule::once(
            Selector::Any,
            from as u32,
            FaultKind::OutOfRange(extreme),
        ));
    }
    let source = Input::Analog(AnalogSource::new(AnalogShape::Constant(1234), 0));
    bus.connect(14, source, plan).unwrap();
    let seen: [u16; 4] = core::array::from_fn(|_| bus.adc_sample(14).unwrap());
    assert_eq!(seen, [u16::MAX, 0, 0, 1234]);
    clock.elapse_us(100);
    let floating: [u16; 4] = core::array::from_fn(|_| bus.adc_sample(14).unwrap());
    assert!(floating.windows(2).any(|w| w[0] != w[1]));
    clock.elapse_us(100);
    assert_eq!(bus.adc_sample(14), Ok(1234));
    // Nothing connected at all.
    assert_ne!(bus.adc_sample(15), bus.adc_sample(15));
}

/// Times near the end of `u64` saturate instead of overflowing (tests run
/// with overflow checks on).
#[test]
fn the_far_end_of_time_does_not_overflow() {
    let button = Button::to_ground(5)
        .with_bounce_us(u64::MAX)
        .seeded_presses(MAX_PRESSES, u64::MAX);
    button.contacts_closed(u64::MAX);
    let clock = VirtualClock::new();
    let mut bus = new(&clock);
    let part = Part::Bme280(Bme280::new(Environment::default()));
    bus.attach(1, 0x76, part, FaultPlan::new()).unwrap();
    let part = Part::Lsm6dsox(Lsm6dsox::new(Motion::default()));
    bus.attach(1, 0x6A, part, FaultPlan::new()).unwrap();
    bus.i2c_write(1, 0x76, &[0xF4, 0x27]).unwrap();
    clock.elapse_us(u64::MAX - 100_000);
    // Trigger, reset and re-enable everything right at the end.
    for _ in 0..3 {
        bus.i2c_write(1, 0x76, &[0xF4, 0x27]).unwrap();
        bus.i2c_write(1, 0x6A, &[0x10, 0x40, 0x40]).unwrap();
        bus.i2c_read(1, 0x6A, &mut [0; 8]).unwrap();
        bus.i2c_write(1, 0x6A, &[0x12, 0x01]).unwrap();
        bus.i2c_write(1, 0x76, &[0xE0, 0xB6]).unwrap();
        bus.i2c_write(1, 0x76, &[0xF4, 0x25]).unwrap();
        clock.elapse_us(u64::MAX);
    }
    bus.i2c_read(1, 0x76, &mut [0; 8]).unwrap();
}

#[test]
#[should_panic(expected = "empty replay")]
fn an_empty_replay_is_refused() {
    let _ = AnalogSource::new(AnalogShape::Replay(&[]), 0);
}

#[test]
fn history_includes_a_reset_that_is_only_now_due() {
    for read_through_led in [false, true] {
        let clock = VirtualClock::new();
        let mut bus = new(&clock);
        bus.gpio_write(13, Level::High).unwrap();
        bus.schedule_board_reset(10);
        clock.elapse_us(20);
        // Reading the history is the first thing to happen after the reset.
        let last = if read_through_led {
            LED.history(&mut bus).last().map(|(event, _)| event)
        } else {
            bus.pin_events().last()
        };
        assert_eq!(
            last.map(|e| (e.at_us, e.change)),
            Some((10, PinChange::Release(ReleaseReason::BoardReset)))
        );
    }
}

#[test]
fn dropped_events_counts_a_due_reset() {
    let clock = VirtualClock::new();
    let mut bus = new(&clock);
    for _ in 0..PIN_LOG {
        bus.gpio_write(13, Level::High).unwrap();
    }
    bus.schedule_board_reset(1);
    clock.elapse_us(2);
    assert_eq!(bus.dropped_events(), 1);
}
