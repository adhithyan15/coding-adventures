//! The LSM6DSOX driver end to end.

mod support;

use board_vm_drivers::error::{Effect, ErrorKind};
use board_vm_drivers::lsm6dsox::{die_centi_c, Lsm6dsoxOptions};
use board_vm_drivers::{DeviceError, Lsm6dsox, Reading, Sensor};
use board_vm_fake_peripherals::{
    BusConfig, Extreme, FakeBus, FaultKind, FaultPlan, FaultRule, Lsm6dsox as FakeImu, Motion,
    Part, RegisterMap, ScriptedPart, Selector, Signal, Timebase,
};
use std::cell::RefCell;
use std::rc::Rc;
use support::*;

fn options(a: i64, g: i64, r: i64) -> Lsm6dsoxOptions {
    Lsm6dsoxOptions::new(a, g, r).expect("options")
}

fn bench(
    part: Part<'static>,
    faults: FaultPlan,
) -> (Bus, &'static board_vm_fake_peripherals::VirtualClock) {
    let clock = leak_clock();
    let mut bus = FakeBus::new(clock, BusConfig::default());
    bus.attach(1, 0x6A, part, faults).expect("attach");
    (Rc::new(RefCell::new(bus)), clock)
}

fn motion() -> Motion {
    Motion {
        accel_mg: [
            Signal::constant(-250),
            Signal::constant(100),
            Signal::constant(1000),
        ],
        gyro_mdps: [
            Signal::constant(10_000),
            Signal::constant(-20_000),
            Signal::constant(500),
        ],
        temperature_centi_c: Signal::constant(3125),
    }
}

fn open(
    bus: &Bus,
    clock: &'static board_vm_fake_peripherals::VirtualClock,
    o: Lsm6dsoxOptions,
) -> (TestSession, Sensor<Lsm6dsox>) {
    let mut session = session(bus, clock);
    let handle = session.plan_mut().i2c_device(1, 0x6A).expect("claim");
    let mut sensor = Sensor::new(Lsm6dsox::new(o), handle);
    sensor.open(&mut session).expect("open");
    (session, sensor)
}

#[test]
fn every_option_combination_reads_the_motion() {
    for a in [2, 4, 8, 16] {
        for g in [125, 250, 500, 1000, 2000] {
            for r in [26, 52, 104, 208] {
                let (bus, clock) = bench(Part::Lsm6dsox(FakeImu::new(motion())), FaultPlan::new());
                let (mut session, mut sensor) = open(&bus, clock, options(a, g, r));
                let reading = sensor.read(&mut session).expect("read");
                let near = |name: &str, want: i32, step: i32| {
                    let got = reading.value(name).unwrap();
                    assert!(
                        (got - want).abs() <= step,
                        "{a}g {g}dps {r}Hz {name}: {got} vs {want}"
                    );
                };
                // One count of the converter at this range, in thousandths.
                let accel_step = a as i32 / 2 * 61 / 1000 + 1;
                let gyro_step = g as i32 / 125 * 35 / 8 + 1;
                near("accel_x", -250, accel_step);
                near("accel_y", 100, accel_step);
                near("accel_z", 1000, accel_step);
                near("gyro_x", 10_000, gyro_step);
                near("gyro_y", -20_000, gyro_step);
                near("gyro_z", 500, gyro_step);
                near("die_temperature", 3125, 1);
                assert_eq!(reading.raw().len(), 16);
                assert_eq!(reading.channels().len(), 7);
            }
        }
    }
}

/// The data sheet's sensitivities (Table 2), checked on hand-picked counts,
/// and rounding toward minus infinity.
#[test]
fn known_answers_from_the_sensitivities() {
    // 0.061 mg/LSB at +-2 g, 0.488 at +-16 g.
    assert_eq!(options(2, 250, 104).accel_milli_g(16_393), 999);
    assert_eq!(options(16, 250, 104).accel_milli_g(2_049), 999);
    assert_eq!(options(2, 250, 104).accel_milli_g(-1), -1);
    assert_eq!(options(2, 250, 104).accel_milli_g(0), 0);
    assert_eq!(options(16, 250, 104).accel_milli_g(i16::MIN), -15_991);
    assert_eq!(options(16, 250, 104).accel_milli_g(i16::MAX), 15_990);
    // 4.375 mdps/LSB at +-125, 70 at +-2000.
    assert_eq!(options(2, 125, 104).gyro_milli_dps(8), 35);
    assert_eq!(options(2, 250, 104).gyro_milli_dps(1000), 8_750);
    assert_eq!(options(2, 2000, 104).gyro_milli_dps(-1), -70);
    assert_eq!(options(2, 125, 104).gyro_milli_dps(-1), -5);
    assert_eq!(options(2, 2000, 104).gyro_milli_dps(i16::MIN), -2_293_760);
    assert_eq!(options(2, 2000, 104).gyro_milli_dps(i16::MAX), 2_293_690);
    // 256 LSB per degree, zero at 25 C.
    assert_eq!(die_centi_c(0), 2500);
    assert_eq!(die_centi_c(256), 2600);
    assert_eq!(die_centi_c(-1), 2499);
    assert_eq!(die_centi_c(i16::MIN), -10_300);
    assert_eq!(die_centi_c(i16::MAX), 15_299);
}

#[test]
fn the_registers_hold_what_the_data_sheet_says_for_each_option() {
    for (a, fs_xl) in [(2, 0), (16, 1), (4, 2), (8, 3)] {
        for (g, fs_g) in [
            (125, 0b0010),
            (250, 0),
            (500, 0b0100),
            (1000, 0b1000),
            (2000, 0b1100),
        ] {
            for (r, odr) in [(26, 2), (52, 3), (104, 4), (208, 5)] {
                let part = Part::Scripted(ScriptedPart::Registers(
                    RegisterMap::new().with_reset(0x0F, &[0x6C]),
                ));
                let (bus, clock) = bench(part, FaultPlan::new());
                let (_session, _sensor) = open(&bus, clock, options(a, g, r));
                let mut bus = bus.borrow_mut();
                let registers = bus.registers_mut(1, 0x6A).unwrap();
                assert_eq!(registers.get(0x10), (odr << 4) | (fs_xl << 2));
                assert_eq!(registers.get(0x11), (odr << 4) | fs_g);
                assert_eq!(registers.get(0x12), 0x44);
            }
        }
    }
}

#[test]
fn options_outside_their_sets_are_config() {
    for (a, g, r) in [
        (3, 250, 104),
        (2, 200, 104),
        (2, 250, 100),
        (0, 0, 0),
        (258, 250, 104),
        (2, 65_661, 104),
        (-2, 250, 104),
    ] {
        let error = Lsm6dsoxOptions::new(a, g, r).unwrap_err();
        assert_eq!(
            (error.kind, error.effect()),
            (ErrorKind::Config, Effect::NotSent)
        );
    }
}

#[test]
fn a_wrong_who_am_i_is_wrong_chip() {
    for id in [0x6B, 0x00, 0xFF] {
        let faults = FaultPlan::new().with(FaultRule::forever(
            Selector::Register(0x0F),
            0,
            FaultKind::WrongChipId(id),
        ));
        let (bus, clock) = bench(Part::Lsm6dsox(FakeImu::new(motion())), faults);
        let mut session = session(&bus, clock);
        let handle = session.plan_mut().i2c_device(1, 0x6A).unwrap();
        let mut sensor = Sensor::new(Lsm6dsox::new(options(2, 250, 104)), handle);
        let error = sensor.open(&mut session).unwrap_err();
        assert_eq!(error.kind, ErrorKind::WrongChip);
        assert_eq!(error.part, Some("lsm6dsox"));
        assert_eq!(session.link().counts.runs, 1);
    }
}

#[test]
fn a_part_that_lost_power_is_config_lost_and_reopening_works() {
    let (bus, clock) = bench(
        Part::Lsm6dsox(FakeImu::new(motion())),
        FaultPlan::new().power_cycle_at(2_000_000),
    );
    let (mut session, mut sensor) = open(&bus, clock, options(2, 250, 104));
    sensor.read(&mut session).unwrap();
    clock.elapse_us(3_000_000);
    let error = sensor.read(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::ConfigLost);
    assert_eq!(error.raw, None);
    sensor.open(&mut session).expect("reopen");
    sensor.read(&mut session).expect("reads again");
}

#[test]
fn a_nack_is_refused_and_an_absent_part_is_named() {
    let faults = FaultPlan::new().with(FaultRule::once(
        Selector::Register(0x1E),
        0,
        FaultKind::AddressNack,
    ));
    let (bus, clock) = bench(Part::Lsm6dsox(FakeImu::new(motion())), faults);
    let (mut session, mut sensor) = open(&bus, clock, options(2, 250, 104));
    let error = sensor.read(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::BoardRefused);
    assert_eq!(
        error.step.as_deref(),
        Some("reading register 0x1E at 0x6A on bus 1")
    );
    sensor.read(&mut session).expect("next read");
}

/// A register-map part with these status and output bytes.
fn registers(status: u8, outputs: &[u8; 14]) -> Part<'static> {
    Part::Scripted(ScriptedPart::Registers(
        RegisterMap::new()
            .with_reset(0x0F, &[0x6C])
            .with_reset(0x1E, &[status])
            .with_reset(0x20, outputs),
    ))
}

fn read_of(part: Part<'static>) -> Result<Reading, DeviceError> {
    let (bus, clock) = bench(part, FaultPlan::new());
    let (mut session, mut sensor) = open(&bus, clock, options(2, 250, 104));
    sensor.read(&mut session)
}

#[test]
fn a_reading_needs_both_status_bits() {
    for status in [0x00, 0x01, 0x02, 0x04, 0x06] {
        let error = read_of(registers(status, &[1; 14])).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotReady, "{status:#x}");
        assert_eq!(error.raw.as_ref().map(Vec::len), Some(16));
    }
    for status in [0x03, 0x07] {
        read_of(registers(status, &[1; 14])).expect("both bits set");
    }
}

#[test]
fn all_zeros_with_a_new_sample_is_a_reading() {
    let reading = read_of(registers(0x03, &[0; 14])).unwrap();
    assert_eq!(reading.value("accel_z"), Some(0));
    assert_eq!(reading.value("die_temperature"), Some(2500));
}

#[test]
fn outputs_that_are_all_ones_are_malformed_whatever_the_status_says() {
    for status in [0x00, 0x03, 0xFF] {
        let error = read_of(registers(status, &[0xFF; 14])).unwrap_err();
        assert_eq!(error.kind, ErrorKind::MalformedReading, "{status:#x}");
    }
}

#[test]
fn reading_faster_than_the_rate_is_not_ready() {
    let (bus, clock) = bench(Part::Lsm6dsox(FakeImu::new(motion())), FaultPlan::new());
    let (mut session, mut sensor) = open(&bus, clock, options(2, 250, 26));
    sensor.read(&mut session).expect("first sample");
    let error = sensor.read(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::NotReady);
    // One period at 26 Hz later there is a new one.
    clock.elapse_us(40_000);
    sensor.read(&mut session).expect("next sample");
}

#[test]
fn extreme_counts_are_converted_not_clamped() {
    for (extreme, accel) in [(Extreme::High, 1998), (Extreme::Low, -1999)] {
        let faults = FaultPlan::new().with(FaultRule::forever(
            Selector::Register(0x1E),
            0,
            FaultKind::OutOfRange(extreme),
        ));
        let (bus, clock) = bench(Part::Lsm6dsox(FakeImu::new(motion())), faults);
        let (mut session, mut sensor) = open(&bus, clock, options(2, 250, 104));
        let reading = sensor.read(&mut session).unwrap();
        assert_eq!(reading.value("accel_x"), Some(accel));
    }
}

#[test]
fn reading_before_open_is_closed() {
    let (bus, clock) = bench(Part::Lsm6dsox(FakeImu::new(motion())), FaultPlan::new());
    let mut session = session(&bus, clock);
    let handle = session.plan_mut().i2c_device(1, 0x6A).unwrap();
    let mut sensor = Sensor::new(Lsm6dsox::new(options(2, 250, 104)), handle);
    assert_eq!(
        sensor.read(&mut session).unwrap_err().kind,
        ErrorKind::Closed
    );
    assert_eq!(session.link().counts.runs, 0);
}

#[test]
fn a_status_byte_with_an_always_zero_bit_set_is_malformed() {
    for bit in 3..8 {
        let error = read_of(registers(0x03 | (1 << bit), &[1; 14])).unwrap_err();
        assert_eq!(error.kind, ErrorKind::MalformedReading, "bit {bit}");
        assert_eq!(error.raw.as_ref().map(Vec::len), Some(16));
    }
}
