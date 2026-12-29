//! Every fault: inject it, check what the controller sees, check recovery.

mod support;

use board_vm_fake_peripherals::*;
use support::*;

fn setup<'c>(clock: &'c VirtualClock, faults: FaultPlan) -> FakeBus<'c> {
    let mut bus = FakeBus::new(clock, BusConfig::default());
    attach(&mut bus, BME, bme(Environment::default()), faults);
    bus
}

fn once(from: u32, kind: FaultKind) -> FaultPlan {
    FaultPlan::new().with(FaultRule::once(Selector::Any, from, kind))
}

fn id(bus: &mut FakeBus<'_>) -> Result<[u8; 1], BusError> {
    read(bus, BME, 0xD0)
}

#[test]
fn address_and_arbitration_faults_are_transient() {
    for (kind, error) in [
        (FaultKind::AddressNack, BusError::AddressNack),
        (FaultKind::ArbitrationLost, BusError::ArbitrationLost),
    ] {
        let clock = VirtualClock::new();
        let mut bus = setup(&clock, once(1, kind));
        assert_eq!(id(&mut bus), Ok([0x60]));
        assert_eq!(id(&mut bus), Err(error));
        assert_eq!(id(&mut bus), Ok([0x60]));
    }
}

#[test]
fn data_nack_keeps_the_bytes_before_it() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, once(0, FaultKind::DataNack { after: 2 }));
    assert_eq!(
        bus.i2c_write(1, BME, &[0xF5, 0xA0, 0xF4, 0x24]),
        Err(BusError::DataNack { index: 2 })
    );
    assert_eq!(reg(&mut bus, BME, 0xF5), 0xA0);
    assert_eq!(reg(&mut bus, BME, 0xF4), 0);
    write(&mut bus, BME, 0xF4, 0x24);
    assert_eq!(reg(&mut bus, BME, 0xF4), 0x24);
}

#[test]
fn faults_can_pick_a_register() {
    let clock = VirtualClock::new();
    let plan = FaultPlan::new().with(FaultRule::once(
        Selector::Register(0xF7),
        1,
        FaultKind::AddressNack,
    ));
    let mut bus = setup(&clock, plan);
    for _ in 0..3 {
        assert_eq!(id(&mut bus), Ok([0x60]));
    }
    assert!(read::<8>(&mut bus, BME, 0xF7).is_ok());
    assert_eq!(id(&mut bus), Ok([0x60]));
    assert_eq!(read::<8>(&mut bus, BME, 0xF7), Err(BusError::AddressNack));
    assert!(read::<8>(&mut bus, BME, 0xF7).is_ok());
}

#[test]
fn a_plain_read_matches_the_register_pointer() {
    let clock = VirtualClock::new();
    let plan = FaultPlan::new().with(FaultRule::forever(
        Selector::Register(0xD0),
        1,
        FaultKind::AddressNack,
    ));
    let mut bus = setup(&clock, plan);
    bus.i2c_write(1, BME, &[0xD0]).unwrap();
    assert_eq!(bus.i2c_read(1, BME, &mut [0]), Err(BusError::AddressNack));
    assert_eq!(bus.i2c_read(1, BME, &mut [0]), Err(BusError::AddressNack));
}

#[test]
fn counted_rules_expire() {
    let clock = VirtualClock::new();
    let plan = FaultPlan::new().with(FaultRule {
        select: Selector::Any,
        from: 1,
        count: Count::Times(2),
        kind: FaultKind::AddressNack,
    });
    let mut bus = setup(&clock, plan);
    let seen: [bool; 5] = core::array::from_fn(|_| id(&mut bus).is_ok());
    assert_eq!(seen, [true, false, false, true, true]);
}

#[test]
fn a_stuck_bus_never_answers_until_recovered() {
    let clock = VirtualClock::new();
    let kind = FaultKind::StuckBus {
        release_after_pulses: Some(9),
    };
    let mut bus = setup(&clock, once(0, kind));
    attach(&mut bus, IMU, imu(Motion::default()), FaultPlan::new());
    assert!(bus
        .attach(2, BME, bme(Environment::default()), FaultPlan::new())
        .is_ok());
    assert_eq!(id(&mut bus), Err(BusError::NoResponse));
    assert_eq!(read::<1>(&mut bus, IMU, 0x0F), Err(BusError::NoResponse));
    let mut other = [0];
    assert_eq!(bus.i2c_write_read(2, BME, &[0xD0], &mut other), Ok(()));
    assert!(!bus.recover(1, 4));
    assert_eq!(id(&mut bus), Err(BusError::NoResponse));
    assert!(bus.recover(1, 5));
    assert_eq!(id(&mut bus), Ok([0x60]));
}

#[test]
fn a_bus_stuck_for_ever_needs_clearing() {
    let clock = VirtualClock::new();
    let kind = FaultKind::StuckBus {
        release_after_pulses: None,
    };
    let mut bus = setup(&clock, once(0, kind));
    assert_eq!(id(&mut bus), Err(BusError::NoResponse));
    assert!(!bus.recover(1, 255));
    bus.clear_stuck(1);
    assert!(bus.recover(1, 0));
    assert_eq!(id(&mut bus), Ok([0x60]));
    assert!(!bus.recover(9, 9));
    bus.clear_stuck(9);
}

#[test]
fn clock_stretch_passes_time_or_times_out() {
    let clock = VirtualClock::new();
    let kind = FaultKind::ClockStretch { us_per_byte: 500 };
    let mut bus = setup(&clock, once(1, kind));
    id(&mut bus).unwrap();
    let plain = clock.now_us();
    // Address, register, address again, data: four bytes of 90 us.
    assert_eq!(plain, 360);
    assert_eq!(id(&mut bus), Ok([0x60]));
    assert_eq!(clock.now_us() - plain, 360 + 4 * 500);

    let config = BusConfig {
        stretch_limit_us: Some(1_000),
        ..BusConfig::default()
    };
    let mut bus = FakeBus::new(&clock, config);
    let kind = FaultKind::ClockStretch {
        us_per_byte: 25_000,
    };
    attach(&mut bus, BME, bme(Environment::default()), once(0, kind));
    let before = clock.now_us();
    assert_eq!(id(&mut bus), Err(BusError::Timeout));
    assert_eq!(clock.now_us() - before, 1_000);
    assert_eq!(id(&mut bus), Ok([0x60]));
}

#[test]
fn wrong_chip_ids() {
    for wrong in [0x58, 0x00, 0xFF] {
        let clock = VirtualClock::new();
        let mut bus = setup(&clock, once(0, FaultKind::WrongChipId(wrong)));
        assert_eq!(id(&mut bus), Ok([wrong]));
        assert_eq!(id(&mut bus), Ok([0x60]));
    }
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    attach(
        &mut bus,
        IMU,
        imu(Motion::default()),
        once(0, FaultKind::WrongChipId(0x69)),
    );
    assert_eq!(read(&mut bus, IMU, 0x0F), Ok([0x69]));
    assert_eq!(read(&mut bus, IMU, 0x0F), Ok([0x6C]));
}

#[test]
fn blank_calibration() {
    for fill in [0x00, 0xFF] {
        let clock = VirtualClock::new();
        let plan = FaultPlan::new().with(FaultRule::once(
            Selector::Register(0x88),
            0,
            FaultKind::BlankCalibration(fill),
        ));
        let mut bus = setup(&clock, plan);
        assert_eq!(read(&mut bus, BME, 0x88), Ok([fill; 26]));
        assert_eq!(read(&mut bus, BME, 0x88), Ok([0x70, 0x6B]));
    }
}

#[test]
fn out_of_range_readings_then_normal() {
    let extremes = [
        (Extreme::Low, [0, 0, 0, 0, 0, 0, 0, 0]),
        (Extreme::High, [255, 255, 240, 255, 255, 240, 255, 255]),
        (Extreme::NoMeasurement, [128, 0, 0, 128, 0, 0, 128, 0]),
    ];
    for (extreme, expected) in extremes {
        let clock = VirtualClock::new();
        let plan = FaultPlan::new().with(FaultRule::once(
            Selector::Register(0xF7),
            0,
            FaultKind::OutOfRange(extreme),
        ));
        let mut bus = setup(&clock, plan);
        assert_eq!(measure(&mut bus, &clock), expected);
        let next = measure(&mut bus, &clock);
        assert!((decode(&mut bus, next).t_centi - 2500.0).abs() < 2.0);
    }
    for (extreme, word) in [(Extreme::Low, i16::MIN), (Extreme::High, i16::MAX)] {
        let clock = VirtualClock::new();
        let mut bus = FakeBus::new(&clock, BusConfig::default());
        let plan = FaultPlan::new().with(FaultRule::once(
            Selector::Register(0x22),
            0,
            FaultKind::OutOfRange(extreme),
        ));
        attach(&mut bus, IMU, imu(Motion::default()), plan);
        bus.i2c_write(1, IMU, &[0x10, 0x40, 0x40]).unwrap();
        clock.elapse_us(100_000);
        assert_eq!(imu_burst(&mut bus), [word; 6]);
        assert!((imu_burst(&mut bus)[5] - 16_393).abs() <= 1);
    }
}

#[test]
fn never_ready_then_ready() {
    let clock = VirtualClock::new();
    let plan = FaultPlan::new().with(FaultRule {
        select: Selector::Register(0xF3),
        from: 0,
        count: Count::Times(5),
        kind: FaultKind::NeverReady,
    });
    let mut bus = setup(&clock, plan);
    write(&mut bus, BME, 0xF4, 0x25);
    for _ in 0..5 {
        clock.elapse_us(20_000);
        assert_eq!(reg(&mut bus, BME, 0xF3) & 0x08, 0x08);
    }
    assert_eq!(reg(&mut bus, BME, 0xF3), 0);
    assert_eq!(bus.took_effect(1, BME, 0), 5);

    // A conversion does not finish while the fault holds.
    let plan = once(2, FaultKind::NeverReady);
    let mut bus = setup(&clock, plan);
    let raw = measure(&mut bus, &clock);
    assert_eq!(raw[0], 0x80);
    assert_ne!(read::<8>(&mut bus, BME, 0xF7).unwrap()[3], 0x80);

    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let plan = once(2, FaultKind::NeverReady);
    attach(&mut bus, IMU, imu(Motion::default()), plan);
    write(&mut bus, IMU, 0x10, 0x40);
    write(&mut bus, IMU, 0x11, 0x00);
    clock.elapse_us(100_000);
    assert_eq!(reg(&mut bus, IMU, 0x1E), 0);
    assert_eq!(reg(&mut bus, IMU, 0x1E) & 1, 1);
}

#[test]
fn power_cycle_rule_and_timed_loses_configuration() {
    let clock = VirtualClock::new();
    let plan = once(1, FaultKind::PowerCycle).power_cycle_at(50_000);
    let mut bus = setup(&clock, plan);
    write(&mut bus, BME, 0xF5, 0xA0);
    assert_eq!(reg(&mut bus, BME, 0xF5), 0, "config lost");
    write(&mut bus, BME, 0xF5, 0xA0);
    assert_eq!(reg(&mut bus, BME, 0xF5), 0xA0, "configured again");
    clock.elapse_us(60_000);
    assert_eq!(reg(&mut bus, BME, 0xF5), 0);
}

#[test]
fn unplug_and_replug() {
    let clock = VirtualClock::new();
    let plan = FaultPlan::new().unplugged(10_000, Some(20_000));
    let mut bus = setup(&clock, plan);
    write(&mut bus, BME, 0xF5, 0xA0);
    clock.elapse_us(10_000);
    assert_eq!(id(&mut bus), Err(BusError::AddressNack));
    clock.elapse_us(15_000);
    assert_eq!(reg(&mut bus, BME, 0xF5), 0, "came back freshly powered");
    assert_eq!(reg(&mut bus, BME, 0xF3), 0);
    write(&mut bus, BME, 0xF5, 0xA0);
    assert_eq!(reg(&mut bus, BME, 0xF5), 0xA0, "only once");

    let mut bus = setup(&clock, FaultPlan::new().unplugged(0, None));
    assert_eq!(id(&mut bus), Err(BusError::AddressNack));
    clock.elapse_us(1_000_000_000);
    assert_eq!(id(&mut bus), Err(BusError::AddressNack));
}

#[test]
fn replug_seen_immediately_is_still_starting_up() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, FaultPlan::new().unplugged(0, Some(5_000)));
    clock.elapse_us(5_000);
    assert_eq!(reg(&mut bus, BME, 0xF3), 0x01);
}

#[test]
fn board_reset_releases_outputs_and_restarts_board_time() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, once(1, FaultKind::BoardReset));
    bus.gpio_write(13, Level::High).unwrap();
    bus.pwm_write(5, 30_000).unwrap();
    bus.gpio_write(2, Level::Low).unwrap();
    bus.release(2, ReleaseReason::Close).unwrap();
    write(&mut bus, BME, 0xF5, 0xA0);
    clock.elapse_us(1_000);
    assert_eq!(id(&mut bus), Err(BusError::BoardReset));
    assert_eq!(bus.drive(13), PinDrive::Undriven);
    assert_eq!(bus.drive(5), PinDrive::Undriven);
    assert_eq!(bus.boots(), 1);
    assert_eq!(bus.board_now_us(), 0);
    let released: usize = bus
        .pin_events()
        .filter(|e| e.change == PinChange::Release(ReleaseReason::BoardReset))
        .count();
    assert_eq!(released, 2, "pin 2 was already released");
    // The part stayed powered, and the board works again.
    assert_eq!(reg(&mut bus, BME, 0xF5), 0xA0);
    bus.gpio_write(13, Level::High).unwrap();
    assert_eq!(bus.drive(13), PinDrive::High);
}

#[test]
fn a_scheduled_reset_happens_between_operations() {
    let clock = VirtualClock::new();
    clock.elapse_us(7);
    let mut bus = setup(&clock, FaultPlan::new());
    bus.gpio_write(13, Level::High).unwrap();
    bus.schedule_board_reset(5_000);
    clock.elapse_us(3_000);
    assert_eq!(bus.board_now_us(), 3_000);
    clock.elapse_us(3_000);
    assert_eq!(bus.drive(13), PinDrive::Undriven);
    assert_eq!(bus.board_now_us(), clock.now_us() - 5_000);
    assert_eq!(bus.boots(), 1);
    let last = bus.pin_events().last().unwrap();
    assert_eq!(
        (last.at_us, last.change),
        (5_000, PinChange::Release(ReleaseReason::BoardReset))
    );
}

#[test]
fn pin_faults_and_recovery() {
    for (kind, error) in [
        (FaultKind::AddressNack, BusError::PinFault),
        (FaultKind::DataNack { after: 0 }, BusError::PinFault),
        (FaultKind::ArbitrationLost, BusError::PinFault),
        (
            FaultKind::StuckBus {
                release_after_pulses: None,
            },
            BusError::NoResponse,
        ),
        (FaultKind::BoardReset, BusError::BoardReset),
    ] {
        let clock = VirtualClock::new();
        let mut bus = FakeBus::new(&clock, BusConfig::default());
        bus.set_pin_faults(9, once(0, kind)).unwrap();
        assert_eq!(bus.pwm_write(9, 100), Err(error));
        assert_eq!(bus.drive(9), PinDrive::Undriven);
        assert_eq!(bus.pwm_write(9, 100), Ok(()));
    }
}

#[test]
fn bad_addresses_buses_and_pins() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, FaultPlan::new());
    assert_eq!(bus.i2c_write(1, 0x10, &[0]), Err(BusError::AddressNack));
    assert_eq!(
        bus.i2c_write(BUSES as u8, BME, &[0]),
        Err(BusError::NoSuchBus)
    );
    assert!(bus.bme280_mut(1, BME).is_some());
    assert!(bus.bme280_mut(1, 0x10).is_none());
    let refused = |bus: &mut FakeBus<'_>, b, a| {
        bus.attach(b, a, bme(Environment::default()), FaultPlan::new())
            .unwrap_err()
    };
    assert_eq!(refused(&mut bus, 1, BME), AttachError::AddressInUse);
    assert_eq!(refused(&mut bus, BUSES as u8, 0x10), AttachError::NoSuchBus);
    assert_eq!(refused(&mut bus, 0, 0x80), AttachError::BadAddress);
    for a in 1..MAX_PARTS as u8 {
        attach(&mut bus, a, bme(Environment::default()), FaultPlan::new());
    }
    assert_eq!(refused(&mut bus, 0, 0x20), AttachError::Full);
    assert_eq!(AttachError::Full.to_string(), "Full");
    assert_eq!(BusError::NoResponse.to_string(), "NoResponse");
    let pin = PINS as u16;
    assert_eq!(bus.gpio_write(pin, Level::Low), Err(BusError::NoSuchPin));
    assert_eq!(bus.gpio_read(pin, Pull::Up), Err(BusError::NoSuchPin));
    assert_eq!(bus.adc_sample(pin), Err(BusError::NoSuchPin));
    assert_eq!(
        bus.release(pin, ReleaseReason::Stop),
        Err(BusError::NoSuchPin)
    );
    assert_eq!(
        bus.set_pin_faults(pin, FaultPlan::new()),
        Err(AttachError::NoSuchPin)
    );
    let button = Input::Button(Button::to_ground(0));
    assert_eq!(
        bus.connect(pin, button, FaultPlan::new()),
        Err(AttachError::NoSuchPin)
    );
    assert_eq!(bus.drive(pin), PinDrive::Undriven);
    assert!(!bus.pin_present(pin));
}

#[test]
#[should_panic(expected = "FaultPlan is full")]
fn a_full_plan_refuses_more_rules() {
    let rule = FaultRule::once(Selector::Any, 0, FaultKind::AddressNack);
    let mut plan = FaultPlan::new();
    for _ in 0..=MAX_RULES {
        plan = plan.with(rule);
    }
}

/// A property test: random fault plans and random traffic never panic, give
/// the same results twice, and the part answers once the faults are over.
#[test]
fn random_traffic_is_deterministic_and_recovers() {
    let run = |seed: u64| {
        let draw = |stream, i, n: u64| noise(seed, stream, i) % n;
        let mut plan = FaultPlan::new();
        for i in 0..MAX_RULES as u64 {
            let kind = match draw(1, i, 9) {
                0 => FaultKind::AddressNack,
                1 => FaultKind::DataNack {
                    after: draw(2, i, 3) as u8,
                },
                2 => FaultKind::ArbitrationLost,
                3 => FaultKind::StuckBus {
                    release_after_pulses: Some(1),
                },
                4 => FaultKind::ClockStretch {
                    us_per_byte: 1 + draw(2, i, 100) as u32,
                },
                5 => FaultKind::OutOfRange(Extreme::High),
                6 => FaultKind::PowerCycle,
                7 => FaultKind::NeverReady,
                _ => FaultKind::BoardReset,
            };
            plan = plan.with(FaultRule::once(Selector::Any, draw(3, i, 40) as u32, kind));
        }
        let clock = VirtualClock::new();
        let mut bus = FakeBus::new(&clock, BusConfig::default());
        let address = if seed & 1 == 0 { BME } else { IMU };
        let part = if seed & 1 == 0 {
            bme(Environment::default())
        } else {
            imu(Motion::default())
        };
        attach(&mut bus, address, part, plan);
        let mut digest = 0u64;
        for step in 0..100u64 {
            let bytes = [draw(4, step, 256) as u8, draw(5, step, 256) as u8];
            let mut into = [0u8; 8];
            let n = draw(6, step, 9) as usize;
            let result = bus.i2c_write_read(
                1,
                address,
                &bytes[..draw(7, step, 3) as usize],
                &mut into[..n],
            );
            if result == Err(BusError::NoResponse) {
                assert!(bus.recover(1, 9));
            }
            digest = noise(digest, u64::from(result.is_ok()), u64::from_le_bytes(into));
            clock.elapse_us(draw(8, step, 20_000));
        }
        // Past every rule: a full recovery.
        for _ in 0..40 {
            let _ = bus.i2c_write(1, address, &[0]);
        }
        bus.clear_stuck(1);
        let id_register = if seed & 1 == 0 { 0xD0 } else { 0x0F };
        let mut id = [0];
        bus.i2c_write_read(1, address, &[id_register], &mut id)
            .unwrap();
        (digest, id, clock.now_us())
    };
    for seed in 0..300 {
        let (digest, id, now) = run(seed);
        assert_eq!(run(seed), (digest, id, now));
        assert!(id == [0x60] || id == [0x6C]);
    }
}

/// A transaction of address, register, address again and four data bytes takes
/// 90 us a byte: the address ends at 90, the register at 180, the repeated
/// start's address at 270, and data byte `i` at 360 + 90 i.
struct Interrupted {
    result: Result<(), BusError>,
    into: [u8; 4],
    stopped_us: u64,
    events: Vec<(TimedFault, Phase)>,
    unplugs: u32,
    blinks: u32,
}

fn interrupt_at(at_us: u64, faults: FaultPlan, reset: bool) -> Interrupted {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, faults);
    if reset {
        bus.schedule_board_reset(at_us);
    }
    let mut into = [0x11; 4];
    let result = bus.i2c_write_read(1, BME, &[0x88], &mut into);
    let stopped_us = clock.now_us();
    // And it recovers.
    clock.elapse_us(10_000);
    assert_eq!(id(&mut bus), Ok([0x60]));
    Interrupted {
        result,
        into,
        stopped_us,
        events: bus.i2c_events().map(|e| (e.cause, e.phase)).collect(),
        unplugs: bus.timed_took_effect(1, BME, TimedFault::Unplug),
        blinks: bus.timed_took_effect(1, BME, TimedFault::PowerCycle),
    }
}

/// The three ways a part can leave at `at_us`, each with its cause.
fn departures(at_us: u64) -> [(FaultPlan, TimedFault); 3] {
    [
        (
            FaultPlan::new().unplugged(at_us, Some(5_000)),
            TimedFault::Unplug,
        ),
        // Gone and back again before the transaction ends.
        (
            FaultPlan::new().unplugged(at_us, Some(at_us + 1)),
            TimedFault::Unplug,
        ),
        (
            FaultPlan::new().power_cycle_at(at_us),
            TimedFault::PowerCycle,
        ),
    ]
}

#[test]
fn a_board_reset_inside_a_transaction_fails_it() {
    for (at, stopped) in [(1, 90), (100, 180), (200, 270), (400, 450), (630, 630)] {
        let run = interrupt_at(at, FaultPlan::new(), true);
        assert_eq!(run.result, Err(BusError::BoardReset), "{at}");
        assert_eq!((run.into, run.stopped_us), ([0xFF; 4], stopped), "{at}");
        assert_eq!(run.events, []);
    }
    // After the last byte, the transaction has already happened.
    let run = interrupt_at(631, FaultPlan::new(), true);
    assert_eq!((run.result, run.into[0]), (Ok(()), 0x70));
}

/// A part that leaves while it owes an acknowledge is noticed.
#[test]
fn a_part_gone_in_an_address_or_written_byte_is_not_acknowledged() {
    let cases = [
        (50, BusError::AddressNack, Phase::Address),
        (100, BusError::DataNack { index: 0 }, Phase::Write(0)),
        (200, BusError::AddressNack, Phase::Address),
    ];
    for (at, error, phase) in cases {
        for (plan, cause) in departures(at) {
            let run = interrupt_at(at, plan, false);
            assert_eq!((run.result, run.into), (Err(error), [0xFF; 4]), "{at}");
            assert_eq!(run.events, [(cause, phase)], "{at}");
            let unplug = u32::from(cause == TimedFault::Unplug);
            assert_eq!((run.unplugs, run.blinks), (unplug, 1 - unplug), "{at}");
        }
    }
}

/// A part that leaves while being read is **not** noticed by the controller.
#[test]
fn a_part_gone_while_being_read_gives_ones_and_no_error() {
    let whole = interrupt_at(10_000_000, FaultPlan::new(), false);
    assert_eq!((whole.result, whole.events.len()), (Ok(()), 0));
    for (at, first_lost) in [(300, 0), (400, 1), (630, 3)] {
        for (plan, cause) in departures(at) {
            let run = interrupt_at(at, plan, false);
            assert_eq!((run.result, run.stopped_us), (Ok(()), 630), "{at}");
            assert_eq!(run.into[..first_lost], whole.into[..first_lost], "{at}");
            assert!(run.into[first_lost..].iter().all(|&b| b == 0xFF), "{at}");
            assert_eq!(run.events, [(cause, Phase::Read(first_lost))], "{at}");
            assert_eq!(run.unplugs + run.blinks, 1, "{at}");
        }
    }
}

/// What a driver has to do: the read "succeeds", so only the data can tell.
#[test]
fn a_plain_read_of_a_vanishing_part_is_all_ones_and_the_next_is_refused() {
    let clock = VirtualClock::new();
    // The address ends at 90; the part leaves during the first data byte.
    let mut bus = setup(&clock, FaultPlan::new().unplugged(100, None));
    let mut into = [0; 2];
    assert_eq!(bus.i2c_read(1, BME, &mut into), Ok(()));
    assert_eq!(into, [0xFF; 2]);
    assert_eq!(id(&mut bus), Err(BusError::AddressNack));
    assert_eq!(bus.timed_took_effect(1, BME, TimedFault::Unplug), 2);
    assert_eq!(bus.timed_took_effect(1, 0x10, TimedFault::Unplug), 0);
}

#[test]
fn a_timed_fault_nobody_met_mid_transaction_still_counts() {
    for (plan, cause) in departures(50) {
        let clock = VirtualClock::new();
        let mut bus = setup(&clock, plan);
        assert_eq!(bus.timed_took_effect(1, BME, cause), 0);
        clock.elapse_us(20_000);
        assert_eq!(id(&mut bus), Ok([0x60]));
        assert_eq!(bus.timed_took_effect(1, BME, cause), 1);
        assert_eq!(bus.i2c_events().count(), 0);
    }
}

/// The most events there can be: every part leaving twice, once for each
/// timed fault. All are kept.
#[test]
fn the_i2c_log_holds_every_departure() {
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    for n in 0..MAX_PARTS as u64 {
        // A one-byte write lasts 180 us; each part gets two of them.
        let start = n * 360;
        let plan = FaultPlan::new()
            .unplugged(start + 50, Some(start + 100))
            .power_cycle_at(start + 230);
        let part = bme(Environment::default());
        attach(&mut bus, 0x20 + n as u8, part, plan);
    }
    for n in 0..MAX_PARTS as u8 {
        for _ in 0..2 {
            let before = clock.now_us();
            assert_eq!(bus.i2c_write(1, 0x20 + n, &[0]), Err(BusError::AddressNack));
            clock.elapse_us(before + 180 - clock.now_us());
        }
    }
    assert_eq!(bus.i2c_events().count(), 2 * MAX_PARTS);
    let first = bus.i2c_events().next().map(|e| (e.at_us, e.bus, e.address));
    assert_eq!(first, Some((90, 1, 0x20)));
}

#[test]
fn bytes_written_before_the_interruption_stay_and_the_rest_do_not() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, FaultPlan::new());
    // The board resets while the second register number is on the wire; the
    // part stays powered and keeps the first pair.
    bus.schedule_board_reset(300);
    assert_eq!(
        bus.i2c_write(1, BME, &[0xF5, 0xA0, 0xF4, 0x24]),
        Err(BusError::BoardReset)
    );
    assert_eq!(read(&mut bus, BME, 0xF4), Ok([0x00, 0xA0]));
}

#[test]
fn a_reset_during_a_failing_transaction_wins() {
    let kind = FaultKind::AddressNack;
    let mut plans = vec![(BME, once(0, kind)), (0x10, FaultPlan::new())];
    plans.push((BME, FaultPlan::new().unplugged(0, None)));
    for (address, plan) in plans {
        let clock = VirtualClock::new();
        let mut bus = setup(&clock, plan);
        bus.schedule_board_reset(1);
        assert_eq!(bus.i2c_write(1, address, &[0]), Err(BusError::BoardReset));
        assert_eq!(bus.boots(), 1);
    }
    let clock = VirtualClock::new();
    let config = BusConfig {
        stretch_limit_us: Some(10),
        ..BusConfig::default()
    };
    let mut bus = FakeBus::new(&clock, config);
    let stretch = FaultKind::ClockStretch { us_per_byte: 20 };
    attach(&mut bus, BME, bme(Environment::default()), once(0, stretch));
    bus.schedule_board_reset(1);
    assert_eq!(id(&mut bus), Err(BusError::BoardReset));
}

/// What `attach` says about a plan holding one rule of this kind.
fn attach_with<'p>(
    clock: &'p VirtualClock,
    part: Part<'p>,
    kind: FaultKind,
) -> Result<(), AttachError> {
    FakeBus::new(clock, BusConfig::default()).attach(1, BME, part, once(0, kind))
}

/// A BME280, an LSM6DSOX, a register map and a script, by number.
fn nth_part<'p>(n: usize) -> Part<'p> {
    match n {
        0 => bme(Environment::default()),
        1 => imu(Motion::default()),
        2 => Part::Scripted(ScriptedPart::Registers(RegisterMap::new())),
        _ => Part::Scripted(ScriptedPart::Script(Script::new(&[]))),
    }
}

const CONTENT_FAULTS: [FaultKind; 6] = [
    FaultKind::WrongChipId(0),
    FaultKind::OutOfRange(Extreme::High),
    FaultKind::OutOfRange(Extreme::NoMeasurement),
    FaultKind::BlankCalibration(0),
    FaultKind::NeverReady,
    FaultKind::PowerCycle,
];

#[test]
fn a_fault_a_part_cannot_act_out_is_refused() {
    // For each part, which of `CONTENT_FAULTS` it takes.
    let parts: [[bool; 6]; 4] = [
        [true; 6],
        [true, true, false, false, true, true],
        [false, false, false, false, false, true],
        [false; 6],
    ];
    let clock = VirtualClock::new();
    for (part, supported) in parts.into_iter().enumerate() {
        for (kind, supported) in CONTENT_FAULTS.into_iter().zip(supported) {
            let expected = if supported {
                Ok(())
            } else {
                Err(AttachError::UnsupportedFault(kind))
            };
            let result = attach_with(&clock, nth_part(part), kind);
            assert_eq!(result, expected, "{part} {kind:?}");
        }
        // Bus and board faults happen to anything.
        for kind in [
            FaultKind::AddressNack,
            FaultKind::DataNack { after: 0 },
            FaultKind::ClockStretch { us_per_byte: 1 },
            FaultKind::BoardReset,
        ] {
            assert_eq!(attach_with(&clock, nth_part(part), kind), Ok(()));
        }
    }
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let plan = FaultPlan::new().power_cycle_at(1);
    assert_eq!(
        bus.attach(1, BME, nth_part(3), plan),
        Err(AttachError::UnsupportedPowerCycle)
    );
    let empty = FaultPlan::new().with(FaultRule {
        select: Selector::Any,
        from: 0,
        count: Count::Times(0),
        kind: FaultKind::AddressNack,
    });
    assert_eq!(
        bus.attach(1, BME, nth_part(3), empty.clone()),
        Err(AttachError::EmptyRule)
    );
    assert_eq!(bus.set_pin_faults(1, empty), Err(AttachError::EmptyRule));
}

/// A caller's model that says nothing about faults takes only a power cycle.
#[test]
fn a_custom_target_refuses_data_faults_by_default() {
    struct Plain;
    impl I2cTarget for Plain {
        fn start(&mut self, _now_us: u64) {}
        fn write_byte(&mut self, _now_us: u64, _byte: u8) -> bool {
            true
        }
        fn read_byte(&mut self, _now_us: u64) -> u8 {
            0
        }
        fn power_cycle(&mut self, _now_us: u64) {}
    }
    for kind in CONTENT_FAULTS {
        let mut plain = Plain;
        let clock = VirtualClock::new();
        let mut bus = FakeBus::new(&clock, BusConfig::default());
        let result = bus.attach(1, BME, Part::Custom(&mut plain), once(0, kind));
        assert_eq!(result.is_ok(), kind == FaultKind::PowerCycle, "{kind:?}");
    }
}

/// Parts are reached only as what they are, so one cannot be swapped for a
/// kind that its fault plan was not checked against.
#[test]
fn parts_are_reached_by_their_own_type() {
    struct Own(u8);
    impl I2cTarget for Own {
        fn start(&mut self, _now_us: u64) {}
        fn write_byte(&mut self, _now_us: u64, _byte: u8) -> bool {
            true
        }
        fn read_byte(&mut self, _now_us: u64) -> u8 {
            self.0
        }
        fn power_cycle(&mut self, _now_us: u64) {
            self.0 = 0;
        }
    }
    let mut own = Own(7);
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let none = FaultPlan::new();
    attach(&mut bus, 1, bme(Environment::default()), none.clone());
    attach(&mut bus, 2, imu(Motion::default()), none.clone());
    attach(&mut bus, 3, Part::Custom(&mut own), none.clone());
    let map = Part::Scripted(ScriptedPart::Registers(RegisterMap::new()));
    attach(&mut bus, 4, map, none.clone());
    let script = Part::Scripted(ScriptedPart::Script(Script::new(&[])));
    attach(&mut bus, 5, script, none);
    for address in 0..=5 {
        let found = [
            bus.bme280_mut(1, address).is_some(),
            bus.lsm6dsox_mut(1, address).is_some(),
            bus.custom_mut(1, address).is_some(),
            bus.registers_mut(1, address).is_some(),
            bus.script_mut(1, address).is_some(),
        ];
        let want: [bool; 5] = core::array::from_fn(|kind| kind + 1 == usize::from(address));
        assert_eq!(found, want, "{address}");
    }
    bus.custom_mut(1, 3).unwrap().power_cycle(0);
    let mut byte = [9];
    bus.i2c_read(1, 3, &mut byte).unwrap();
    assert_eq!(byte, [0]);
}

#[test]
fn a_fault_a_pin_cannot_act_out_is_refused() {
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let button = Input::Button(Button::to_ground(0));
    let analog = Input::Analog(AnalogSource::new(AnalogShape::Constant(5), 0));
    let out_of_range = FaultKind::OutOfRange(Extreme::High);
    for kind in [
        FaultKind::ClockStretch { us_per_byte: 1 },
        FaultKind::PowerCycle,
        FaultKind::WrongChipId(0),
        FaultKind::BlankCalibration(0),
        FaultKind::NeverReady,
        FaultKind::OutOfRange(Extreme::NoMeasurement),
        out_of_range,
    ] {
        let refused = Err(AttachError::UnsupportedFault(kind));
        assert_eq!(bus.set_pin_faults(2, once(0, kind)), refused, "{kind:?}");
        assert_eq!(bus.connect(2, button, once(0, kind)), refused, "{kind:?}");
        if kind != out_of_range {
            assert_eq!(bus.connect(3, analog, once(0, kind)), refused, "{kind:?}");
        }
    }
    assert_eq!(bus.connect(3, analog, once(0, out_of_range)), Ok(()));
    // An analog source stays connected, so its pin takes the fault later too.
    assert_eq!(bus.set_pin_faults(3, once(0, out_of_range)), Ok(()));
    assert_eq!(
        bus.set_pin_faults(2, FaultPlan::new().power_cycle_at(1)),
        Err(AttachError::UnsupportedPowerCycle)
    );
    let by_register = FaultPlan::new().with(FaultRule::once(
        Selector::Register(0),
        0,
        FaultKind::AddressNack,
    ));
    assert_eq!(
        bus.set_pin_faults(2, by_register),
        Err(AttachError::UnsupportedSelector)
    );
}

#[test]
fn a_data_nack_waits_for_a_write_long_enough_to_take_it() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, once(0, FaultKind::DataNack { after: 1 }));
    bus.i2c_read(1, BME, &mut [0]).unwrap(); // nothing written
    bus.i2c_write(1, BME, &[0xD0]).unwrap(); // one byte: no byte 1
    assert_eq!(bus.took_effect(1, BME, 0), 0);
    assert_eq!(
        bus.i2c_write(1, BME, &[0xF5, 0]),
        Err(BusError::DataNack { index: 1 })
    );
    assert_eq!(bus.took_effect(1, BME, 0), 1);
    assert_eq!(bus.i2c_write(1, BME, &[0xF5, 0]), Ok(()));
}

#[test]
fn a_stuck_bus_and_a_reset_happen_even_behind_a_nack() {
    let stuck = FaultKind::StuckBus {
        release_after_pulses: None,
    };
    for first in [FaultKind::AddressNack, FaultKind::ArbitrationLost] {
        for (second, error) in [
            (stuck, BusError::NoResponse),
            (FaultKind::BoardReset, BusError::BoardReset),
        ] {
            let clock = VirtualClock::new();
            let plan = once(0, first).with(FaultRule::once(Selector::Any, 0, second));
            let mut bus = setup(&clock, plan);
            assert_eq!(id(&mut bus), Err(error));
            assert_eq!(bus.took_effect(1, BME, 0), 0, "the NACK was never seen");
            assert_eq!(bus.took_effect(1, BME, 1), 1);
        }
    }
    // Both at once: the board resets and the bus stays stuck.
    let clock = VirtualClock::new();
    let plan = once(0, stuck).with(FaultRule::once(Selector::Any, 0, FaultKind::BoardReset));
    let mut bus = setup(&clock, plan);
    assert_eq!(id(&mut bus), Err(BusError::BoardReset));
    assert_eq!(id(&mut bus), Err(BusError::NoResponse));
    assert_eq!(
        (bus.took_effect(1, BME, 0), bus.took_effect(1, BME, 1)),
        (1, 1)
    );

    // On a pin there is no bus to leave stuck.
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let plan = once(0, stuck).with(FaultRule::once(Selector::Any, 0, FaultKind::BoardReset));
    bus.set_pin_faults(4, plan).unwrap();
    assert_eq!(bus.gpio_write(4, Level::High), Err(BusError::BoardReset));
    assert_eq!(
        (bus.pin_took_effect(4, 0), bus.pin_took_effect(4, 1)),
        (0, 1)
    );
}

/// Every kind of rule: the count goes up exactly when something changed.
#[test]
fn took_effect_counts_only_what_changed() {
    let clock = VirtualClock::new();
    // NeverReady needs a conversion; it has a test of its own.
    let cases: [(FaultKind, u8); 6] = [
        (FaultKind::WrongChipId(0x58), 0xD0),
        (FaultKind::BlankCalibration(0xFF), 0x88),
        (FaultKind::OutOfRange(Extreme::High), 0xF7),
        (FaultKind::PowerCycle, 0xF5),
        (FaultKind::ClockStretch { us_per_byte: 5 }, 0xF5),
        (FaultKind::ArbitrationLost, 0xF5),
    ];
    for (kind, register) in cases {
        let plan = FaultPlan::new().with(FaultRule::forever(Selector::Any, 0, kind));
        let mut bus = setup(&clock, plan);
        // A register the content faults do not show in.
        let _ = read::<1>(&mut bus, BME, 0xF2);
        let elsewhere = bus.took_effect(1, BME, 0);
        let content = !matches!(
            kind,
            FaultKind::PowerCycle | FaultKind::ClockStretch { .. } | FaultKind::ArbitrationLost
        );
        assert_eq!(elsewhere, u32::from(!content), "{kind:?}");
        let _ = read::<1>(&mut bus, BME, register);
        assert_eq!(bus.took_effect(1, BME, 0), elsewhere + 1, "{kind:?}");
        assert_eq!(bus.took_effect(1, BME, 7), 0);
        assert_eq!(bus.took_effect(1, BME, MAX_RULES), 0);
    }
    // A held conversion nobody looks at has not changed anything seen.
    let mut bus = setup(&clock, once(1, FaultKind::NeverReady));
    write(&mut bus, BME, 0xF4, 0x25);
    clock.elapse_us(10_000);
    write(&mut bus, BME, 0xF5, 0);
    assert_eq!(bus.took_effect(1, BME, 0), 0);

    // The accelerometer's three data faults.
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let plan = once(0, FaultKind::WrongChipId(1))
        .with(FaultRule::forever(
            Selector::Any,
            0,
            FaultKind::OutOfRange(Extreme::Low),
        ))
        .with(FaultRule::forever(Selector::Any, 0, FaultKind::NeverReady));
    attach(&mut bus, IMU, imu(Motion::default()), plan);
    reg(&mut bus, IMU, 0x0F);
    reg(&mut bus, IMU, 0x22); // powered down: no sample to spoil
    reg(&mut bus, IMU, 0x1E);
    let counts = |bus: &FakeBus<'_>| [0, 1, 2].map(|rule| bus.took_effect(1, IMU, rule));
    assert_eq!(counts(&bus), [1, 0, 0]);
    write(&mut bus, IMU, 0x10, 0x40);
    clock.elapse_us(100_000);
    reg(&mut bus, IMU, 0x1E); // a sample is there, and hidden
    reg(&mut bus, IMU, 0x29);
    assert_eq!(counts(&bus), [1, 1, 1]);
    assert_eq!(bus.took_effect(0, IMU, 0), 0, "no such part");
    assert_eq!(bus.pin_took_effect(PINS as u16, 0), 0);
}

#[test]
fn pin_rules_count_only_when_they_bite() {
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let analog = Input::Analog(AnalogSource::new(AnalogShape::Constant(5), 0));
    bus.connect(3, analog, once(0, FaultKind::OutOfRange(Extreme::High)))
        .unwrap();
    // A digital read cannot be out of range, so the rule waits.
    bus.gpio_read(3, Pull::None).unwrap();
    assert_eq!(bus.pin_took_effect(3, 0), 0);
    assert_eq!(bus.adc_sample(3), Ok(u16::MAX));
    assert_eq!(bus.pin_took_effect(3, 0), 1);
    assert_eq!(bus.adc_sample(3), Ok(5));

    bus.set_pin_faults(4, once(0, FaultKind::AddressNack))
        .unwrap();
    assert_eq!(bus.gpio_write(4, Level::High), Err(BusError::PinFault));
    assert_eq!(bus.pin_took_effect(4, 0), 1);
}

/// Failures that never reach a part fill the buffer too.
#[test]
fn every_failed_read_is_ones() {
    let clock = VirtualClock::new();
    let stuck = FaultKind::StuckBus {
        release_after_pulses: None,
    };
    let mut bus = setup(&clock, once(0, stuck));
    for (number, address, error) in [
        (1, 0x10, BusError::AddressNack),
        (BUSES as u8, BME, BusError::NoSuchBus),
        // The first of these sticks the bus, the second finds it stuck.
        (1, BME, BusError::NoResponse),
        (1, BME, BusError::NoResponse),
    ] {
        let mut into = [0x11; 3];
        let result = bus.i2c_read(number, address, &mut into);
        assert_eq!((result, into), (Err(error), [0xFF; 3]));
    }
}

#[test]
#[should_panic(expected = "empty unplug window")]
fn an_unplug_window_of_no_length_is_refused() {
    let _ = FaultPlan::new().unplugged(100, Some(100));
}

#[test]
#[should_panic(expected = "empty unplug window")]
fn a_backwards_unplug_window_is_refused() {
    let _ = FaultPlan::new().unplugged(100, Some(99));
}

#[test]
fn connecting_never_overwrites_a_pin_plan() {
    let clock = VirtualClock::new();
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let button = Input::Button(Button::to_ground(0));
    let analog = Input::Analog(AnalogSource::new(AnalogShape::Constant(7), 0));
    let nack = || once(0, FaultKind::AddressNack);
    bus.set_pin_faults(1, nack()).unwrap();
    for plan in [nack(), FaultPlan::new().unplugged(5, None)] {
        let refused = bus.connect(1, button, plan);
        assert_eq!(refused, Err(AttachError::PinHasFaults));
    }
    // An empty plan keeps the one that is there.
    bus.connect(1, button, FaultPlan::new()).unwrap();
    assert_eq!(bus.gpio_read(1, Pull::Up), Err(BusError::PinFault));
    assert_eq!(bus.pin_took_effect(1, 0), 1);

    // The kept plan must suit the new input.
    let high = once(0, FaultKind::OutOfRange(Extreme::High));
    bus.connect(2, analog, high).unwrap();
    assert_eq!(
        bus.connect(2, button, FaultPlan::new()),
        Err(AttachError::UnsupportedFault(FaultKind::OutOfRange(
            Extreme::High
        )))
    );
    assert_eq!(bus.adc_sample(2), Ok(u16::MAX));
    // Clearing is explicit.
    bus.set_pin_faults(2, FaultPlan::new()).unwrap();
    bus.connect(2, button, nack()).unwrap();
}

/// The fault counts only where it hid a finished conversion.
#[test]
fn never_ready_counts_only_what_it_held_back() {
    let clock = VirtualClock::new();
    let forever = |register| {
        FaultPlan::new().with(FaultRule::forever(
            Selector::Register(register),
            0,
            FaultKind::NeverReady,
        ))
    };
    let mut bus = setup(&clock, forever(0xF3));
    attach(&mut bus, IMU, imu(Motion::default()), forever(0x1E));
    // Nothing has been asked for yet, so there is nothing to hold back.
    assert_eq!(reg(&mut bus, BME, 0xF3), 0);
    assert_eq!(reg(&mut bus, IMU, 0x1E), 0);
    write(&mut bus, BME, 0xF4, 0x25);
    // Still converting: busy with or without the fault.
    assert_eq!(reg(&mut bus, BME, 0xF3), 0x08);
    assert_eq!(bus.took_effect(1, BME, 0), 0);
    assert_eq!(bus.took_effect(1, IMU, 0), 0);
    write(&mut bus, IMU, 0x10, 0x40);
    clock.elapse_us(100_000);
    assert_eq!(reg(&mut bus, BME, 0xF3), 0x08);
    assert_eq!(reg(&mut bus, IMU, 0x1E), 0);
    assert_eq!(bus.took_effect(1, BME, 0), 1);
    assert_eq!(bus.took_effect(1, IMU, 0), 1);

    // A data register read while the result is held back counts too.
    let mut bus = setup(&clock, forever(0xF7));
    write(&mut bus, BME, 0xF4, 0x25);
    clock.elapse_us(100_000);
    assert_eq!(reg(&mut bus, BME, 0xF7), 0x80);
    assert_eq!(bus.took_effect(1, BME, 0), 1);
}

#[test]
fn a_fault_that_changes_nothing_is_refused() {
    let clock = VirtualClock::new();
    let no_stretch = FaultKind::ClockStretch { us_per_byte: 0 };
    for (part, kind) in [
        (0, no_stretch),
        (2, no_stretch),
        (0, FaultKind::WrongChipId(0x60)),
        (1, FaultKind::WrongChipId(0x6C)),
    ] {
        let refused = attach_with(&clock, nth_part(part), kind);
        assert_eq!(refused, Err(AttachError::EmptyRule), "{part} {kind:?}");
    }
    // Each is wrong for the other part.
    for (part, id) in [(0, 0x6C), (1, 0x60)] {
        let kind = FaultKind::WrongChipId(id);
        assert_eq!(attach_with(&clock, nth_part(part), kind), Ok(()));
    }
}

/// A driver that does not poll the status gets old data, not live data.
#[test]
fn a_stuck_accelerometer_keeps_its_old_sample() {
    let clock = VirtualClock::new();
    let mut motion = Motion::default();
    motion.accel_mg[2] = Signal {
        to: 2000,
        over_us: 10_000_000,
        ..Signal::constant(0)
    };
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let stuck = FaultRule::forever(Selector::Register(0x2C), 1, FaultKind::NeverReady);
    attach(&mut bus, IMU, imu(motion), FaultPlan::new().with(stuck));
    write(&mut bus, IMU, 0x10, 0x40);
    let z = |bus: &mut FakeBus<'_>| i16::from_le_bytes(read(bus, IMU, 0x2C).unwrap());
    clock.elapse_us(100_000);
    let healthy = z(&mut bus);
    clock.elapse_us(100_000);
    let at_onset = z(&mut bus);
    assert!(at_onset > healthy);
    assert_eq!(bus.took_effect(1, IMU, 0), 0, "nothing newer yet");
    clock.elapse_us(500_000);
    assert_eq!(z(&mut bus), at_onset);
    assert_eq!(bus.took_effect(1, IMU, 0), 1);
    // Stuck before the first sample: the reset values.
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    let stuck = FaultRule::forever(Selector::Any, 0, FaultKind::NeverReady);
    attach(&mut bus, IMU, imu(motion), FaultPlan::new().with(stuck));
    write(&mut bus, IMU, 0x10, 0x40);
    clock.elapse_us(100_000);
    assert_eq!(read(&mut bus, IMU, 0x2C), Ok([0, 0]));
    assert_eq!(bus.took_effect(1, IMU, 0), 1);
    // And it stays there through a software reset.
    write(&mut bus, IMU, 0x12, 0x01);
    write(&mut bus, IMU, 0x10, 0x40);
    clock.elapse_us(100_000);
    assert_eq!(read(&mut bus, IMU, 0x2C), Ok([0, 0]));
}

/// A part with no state to lose cannot be power cycled by replugging it.
#[test]
fn an_unplug_is_refused_where_a_power_cycle_is() {
    let clock = VirtualClock::new();
    for until in [Some(20), None] {
        for part in 0..4 {
            let mut bus = FakeBus::new(&clock, BusConfig::default());
            let plan = FaultPlan::new().unplugged(10, until);
            let result = bus.attach(1, BME, nth_part(part), plan);
            let want = if part == 3 {
                Err(AttachError::UnsupportedPowerCycle)
            } else {
                Ok(())
            };
            assert_eq!(result, want, "{part}");
        }
    }
}
