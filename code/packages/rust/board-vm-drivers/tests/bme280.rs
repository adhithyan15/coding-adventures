//! The BME280 driver end to end: real bytecode, real interpreter, fake part.

mod support;

use board_vm_drivers::bme280::{compensate, Calibration};
use board_vm_drivers::error::{Effect, ErrorKind};
use board_vm_drivers::{Bme280, DeviceError, Sensor};
use board_vm_fake_peripherals::{
    Bme280 as FakeBme280, BusConfig, Environment, Extreme, FakeBus, FaultKind, FaultPlan,
    FaultRule, Part, RegisterMap, ScriptedPart, Selector, Signal, Timebase, VirtualClock,
};
use std::cell::RefCell;
use std::rc::Rc;
use support::*;

fn env(centi_c: i32, pa: i32, milli_rh: i32) -> Environment {
    Environment {
        temperature_centi_c: Signal::constant(centi_c),
        pressure_pa: Signal::constant(pa),
        humidity_milli_pct: Signal::constant(milli_rh),
    }
}

fn bench(part: Part<'static>, faults: FaultPlan) -> (Bus, &'static VirtualClock) {
    let clock = leak_clock();
    let mut bus = FakeBus::new(clock, BusConfig::default());
    bus.attach(1, 0x76, part, faults).expect("attach");
    (Rc::new(RefCell::new(bus)), clock)
}

fn fake(faults: FaultPlan) -> (Bus, &'static VirtualClock) {
    bench(
        Part::Bme280(FakeBme280::new(Environment::default())),
        faults,
    )
}

fn sensor(session: &mut TestSession) -> Sensor<Bme280> {
    let handle = session.plan_mut().i2c_device(1, 0x76).expect("claim");
    Sensor::new(Bme280::new(), handle)
}

fn open(bus: &Bus, clock: &'static VirtualClock) -> (TestSession, Sensor<Bme280>) {
    let mut session = session(bus, clock);
    let mut sensor = sensor(&mut session);
    sensor.open(&mut session).expect("open");
    (session, sensor)
}

fn assert_located(error: &DeviceError, operation: &str) {
    assert_eq!(error.part, Some("bme280"));
    assert_eq!(error.operation, Some(operation));
    assert_eq!((error.bus, error.address), (Some(1), Some(0x76)));
}

#[test]
fn reads_the_environment_and_the_times() {
    for (t, p, h) in [
        (2500, 101_325, 45_000),
        (-1500, 90_000, 10_000),
        (6000, 108_000, 90_000),
    ] {
        let (bus, clock) = bench(
            Part::Bme280(FakeBme280::new(env(t, p, h))),
            FaultPlan::new(),
        );
        let (mut session, mut sensor) = open(&bus, clock);
        let reading = sensor.read(&mut session).expect("read");
        assert!((reading.value("temperature").unwrap() - t).abs() <= 2);
        assert!((reading.value("pressure").unwrap() - p).abs() <= 10);
        assert!((reading.value("humidity").unwrap() - h).abs() <= 100);
        assert!(reading.received_ms >= reading.requested_ms + 10);
        // The raw bytes are the data block, and the integers follow from them.
        let d = reading.raw();
        assert_eq!(d.len(), 8);
        let adc = |i: usize| {
            (i32::from(d[i]) << 12) | (i32::from(d[i + 1]) << 4) | i32::from(d[i + 2] >> 4)
        };
        let calibration = *sensor.driver().calibration().expect("open");
        let expected = compensate(
            &calibration,
            adc(3),
            adc(0),
            i32::from(u16::from_be_bytes([d[6], d[7]])),
        )
        .unwrap();
        assert_eq!(reading.value("temperature"), Some(expected.temperature));
        assert_eq!(reading.value("pressure"), Some(expected.pressure));
        assert_eq!(reading.value("humidity"), Some(expected.humidity));
    }
}

#[test]
fn exchanges_match_the_spec_and_identical_reads_are_not_uploaded_again() {
    let (bus, clock) = fake(FaultPlan::new());
    let (mut session, mut sensor) = open(&bus, clock);
    let opened = session.link().counts;
    // Four transactions, each uploaded and run: 16 exchanges (spec: 12 to 18).
    assert_eq!((opened.uploads, opened.runs), (4, 4));
    sensor.read(&mut session).unwrap();
    sensor.read(&mut session).unwrap();
    let counts = session.link().counts;
    assert_eq!((counts.uploads, counts.runs), (5, 6));
    session.forget_program();
    sensor.read(&mut session).unwrap();
    assert_eq!(session.link().counts.uploads, 6);
}

#[test]
fn a_missing_device_is_board_refused_and_names_the_step() {
    let clock = leak_clock();
    let bus = Rc::new(RefCell::new(FakeBus::new(clock, BusConfig::default())));
    let mut session = session(&bus, clock);
    let mut sensor = sensor(&mut session);
    let error = sensor.open(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::BoardRefused);
    assert_eq!(error.effect(), Effect::Unknown);
    assert_eq!(error.board_code, Some(0x0200));
    assert!(error.offset.is_some());
    assert_eq!(
        error.step.as_deref(),
        Some("reading register 0xD0 at 0x76 on bus 1")
    );
    assert_located(&error, "open");
    assert_eq!(
        sensor.read(&mut session).unwrap_err().kind,
        ErrorKind::Closed
    );
}

#[test]
fn a_nack_on_one_read_is_refused_then_the_next_read_matches() {
    // Data reads of register 0xF7: the first succeeds, the second NACKs.
    let faults = FaultPlan::new().with(FaultRule::once(
        Selector::Register(0xF7),
        1,
        FaultKind::AddressNack,
    ));
    let (bus, clock) = fake(faults);
    let (mut session, mut sensor) = open(&bus, clock);
    let first = sensor.read(&mut session).unwrap();
    let error = sensor.read(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::BoardRefused);
    assert_located(&error, "read");
    let resets = session.link().counts.resets;
    let third = sensor.read(&mut session).unwrap();
    // The library resets the VM before the next operation.
    assert_eq!(session.link().counts.resets, resets + 1);
    assert_eq!(third.value("temperature"), first.value("temperature"));
    assert_eq!(bus.borrow().took_effect(1, 0x76, 0), 1);
}

#[test]
fn a_reset_that_fails_makes_the_board_unsafe() {
    let faults = FaultPlan::new().with(FaultRule::once(
        Selector::Register(0xF7),
        0,
        FaultKind::AddressNack,
    ));
    let (bus, clock) = fake(faults);
    let (mut session, mut sensor) = open(&bus, clock);
    sensor.read(&mut session).unwrap_err();
    session.link_mut().fail.push_back((
        Call::Reset,
        board_vm_drivers::session::LinkFailure::Transport,
    ));
    assert_eq!(
        sensor.read(&mut session).unwrap_err().kind,
        ErrorKind::BoardUnsafe
    );
    let runs = session.link().counts.runs;
    let error = sensor.read(&mut session).unwrap_err();
    assert_eq!(
        (error.kind, error.effect()),
        (ErrorKind::BoardUnsafe, Effect::NotSent)
    );
    assert_eq!(session.link().counts.runs, runs);
}

#[test]
fn a_stuck_bus_is_link_then_closed_and_a_new_session_recovers() {
    let faults = FaultPlan::new().with(FaultRule::once(
        Selector::Register(0xF7),
        0,
        FaultKind::StuckBus {
            release_after_pulses: None,
        },
    ));
    let (bus, clock) = fake(faults);
    let (mut session, mut sensor) = open(&bus, clock);
    let error = sensor.read(&mut session).unwrap_err();
    assert_eq!(
        (error.kind, error.effect()),
        (ErrorKind::Link, Effect::Unknown)
    );
    assert_eq!(
        sensor.read(&mut session).unwrap_err().kind,
        ErrorKind::Closed
    );
    bus.borrow_mut().clear_stuck(1);
    let (mut session, mut sensor) = open(&bus, clock);
    sensor.read(&mut session).expect("recovered");
}

#[test]
fn another_chip_is_wrong_chip_and_nothing_is_written_to_it() {
    for id in [0x58, 0x56, 0x00, 0xFF] {
        let (bus, clock) = fake(FaultPlan::new().with(FaultRule::forever(
            Selector::Register(0xD0),
            0,
            FaultKind::WrongChipId(id),
        )));
        let mut session = session(&bus, clock);
        let mut sensor = sensor(&mut session);
        let error = sensor.open(&mut session).unwrap_err();
        assert_eq!(error.kind, ErrorKind::WrongChip, "{id:#x}");
        assert_located(&error, "open");
        assert_eq!(session.link().counts.runs, 1);
    }
}

#[test]
fn blank_calibration_is_refused_at_open() {
    for fill in [0x00, 0xFF] {
        let (bus, clock) = fake(FaultPlan::new().with(FaultRule::forever(
            Selector::Register(0x88),
            0,
            FaultKind::BlankCalibration(fill),
        )));
        // The fault covers the first block; give the second one the same.
        let mut session = session(&bus, clock);
        let mut sensor = sensor(&mut session);
        let error = sensor.open(&mut session).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Calibration, "{fill:#x}");
        assert_eq!(
            sensor.read(&mut session).unwrap_err().kind,
            ErrorKind::Closed
        );
    }
}

#[test]
fn measuring_that_never_clears_is_not_ready_after_exactly_five_reads() {
    let faults = FaultPlan::new().with(FaultRule::forever(Selector::Any, 0, FaultKind::NeverReady));
    let clock = leak_clock();
    let mut inner = FakeBus::new(clock, BusConfig::default());
    inner
        .attach(
            1,
            0x76,
            Part::Bme280(FakeBme280::new(Environment::default())),
            faults,
        )
        .unwrap();
    let bus = Rc::new(RefCell::new(inner));
    let (mut session, mut sensor) = open(&bus, clock);
    let before = clock.now_us();
    let error = sensor.read(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::NotReady);
    assert_located(&error, "read");
    // 10 ms of measurement wait and four 1 ms pauses, plus the bytes.
    let spent = clock.now_us() - before;
    assert!((14_000..20_000).contains(&spent), "{spent}");
    // Still open: a second try is allowed and answers the same way.
    assert_eq!(
        sensor.read(&mut session).unwrap_err().kind,
        ErrorKind::NotReady
    );
}

#[test]
fn bad_raw_values_are_typed_and_the_next_sample_is_normal() {
    for (extreme, kind) in [
        (Extreme::High, ErrorKind::MalformedReading),
        (Extreme::Low, ErrorKind::ReadingOutOfRange),
        (Extreme::NoMeasurement, ErrorKind::NotReady),
    ] {
        let faults = FaultPlan::new().with(FaultRule::once(
            Selector::Register(0xF7),
            0,
            FaultKind::OutOfRange(extreme),
        ));
        let (bus, clock) = fake(faults);
        let (mut session, mut sensor) = open(&bus, clock);
        let error = sensor.read(&mut session).unwrap_err();
        assert_eq!(error.kind, kind, "{extreme:?}");
        assert_eq!(error.raw.as_ref().map(Vec::len), Some(8));
        sensor.read(&mut session).expect("next sample normal");
    }
}

#[test]
fn a_part_that_lost_power_reports_no_value_until_reopened() {
    let (bus, clock) = bench(
        Part::Bme280(FakeBme280::new(Environment::default())),
        FaultPlan::new().power_cycle_at(2_000_000),
    );
    let (mut session, mut sensor) = open(&bus, clock);
    sensor.read(&mut session).unwrap();
    clock.elapse_us(3_000_000);
    // Humidity oversampling reset to "skipped": no number is made up.
    assert_eq!(
        sensor.read(&mut session).unwrap_err().kind,
        ErrorKind::NotReady
    );
    sensor.open(&mut session).expect("reopen");
    sensor.read(&mut session).expect("reads again");
}

#[test]
fn an_unplugged_part_fails_and_replugging_and_reopening_works() {
    let (bus, clock) = bench(
        Part::Bme280(FakeBme280::new(Environment::default())),
        FaultPlan::new().unplugged(2_000_000, Some(4_000_000)),
    );
    let (mut session, mut sensor) = open(&bus, clock);
    clock.elapse_us(2_500_000);
    assert_eq!(
        sensor.read(&mut session).unwrap_err().kind,
        ErrorKind::BoardRefused
    );
    clock.elapse_us(3_000_000);
    sensor.open(&mut session).expect("reopen");
    sensor.read(&mut session).expect("reads again");
}

#[test]
fn a_board_reset_between_reads_is_board_reset() {
    let (bus, clock) = fake(FaultPlan::new());
    let (mut session, mut sensor) = open(&bus, clock);
    sensor.read(&mut session).unwrap();
    bus.borrow_mut().reset_board();
    let error = sensor.read(&mut session).unwrap_err();
    assert_eq!(
        (error.kind, error.board_code),
        (ErrorKind::BoardReset, Some(0x0007))
    );
    assert_eq!(
        sensor.read(&mut session).unwrap_err().kind,
        ErrorKind::Closed
    );
}

#[test]
fn closing_sends_nothing_and_a_closed_sensor_refuses_to_read() {
    let (bus, clock) = fake(FaultPlan::new());
    let (mut session, mut sensor) = open(&bus, clock);
    let before = session.link().counts;
    sensor.close();
    let error = sensor.read(&mut session).unwrap_err();
    assert_eq!(
        (error.kind, error.effect()),
        (ErrorKind::Closed, Effect::NotSent)
    );
    assert_eq!(session.link().counts, before);
}

// ------------------------------------------- known answers over the wire

/// The register image of a part with this calibration and these raw counts.
fn image(c: &Calibration, adc_t: i32, adc_p: i32, adc_h: i32) -> RegisterMap {
    let mut a = [0u8; 26];
    let words = [
        c.t1,
        c.t2 as u16,
        c.t3 as u16,
        c.p1,
        c.p2 as u16,
        c.p3 as u16,
        c.p4 as u16,
        c.p5 as u16,
        c.p6 as u16,
        c.p7 as u16,
        c.p8 as u16,
        c.p9 as u16,
    ];
    for (i, word) in words.iter().enumerate() {
        a[2 * i..2 * i + 2].copy_from_slice(&word.to_le_bytes());
    }
    a[25] = c.h1;
    let (h4, h5) = (c.h4 as u16, c.h5 as u16);
    let h2 = c.h2.to_le_bytes();
    let b = [
        h2[0],
        h2[1],
        c.h3,
        (h4 >> 4) as u8,
        ((h4 & 0x0F) | ((h5 & 0x0F) << 4)) as u8,
        (h5 >> 4) as u8,
        c.h6 as u8,
    ];
    let twenty = |v: i32| [(v >> 12) as u8, (v >> 4) as u8, (v << 4) as u8];
    let mut data = [0u8; 8];
    data[0..3].copy_from_slice(&twenty(adc_p));
    data[3..6].copy_from_slice(&twenty(adc_t));
    data[6..8].copy_from_slice(&(adc_h as u16).to_be_bytes());
    RegisterMap::new()
        .with_reset(0xD0, &[0x60])
        .with_reset(0x88, &a)
        .with_reset(0xE1, &b)
        .with_reset(0xF7, &data)
}

#[test]
fn every_fixture_vector_gives_the_same_answer_through_the_board() {
    let vectors = vectors();
    let mut checked = 0;
    for v in &vectors {
        // Values a register cannot hold cannot be put on a wire.
        let Some(c) = v.calibration else { continue };
        let part = Part::Scripted(ScriptedPart::Registers(image(
            &c, v.adc_t, v.adc_p, v.adc_h,
        )));
        let (bus, clock) = bench(part, FaultPlan::new());
        let mut session = session(&bus, clock);
        let mut sensor = sensor(&mut session);
        let result = sensor
            .open(&mut session)
            .and_then(|()| sensor.read(&mut session));
        // On the wire a field of all ones is refused before the arithmetic
        // (it is what a part lost mid-read leaves behind).
        let all_ones = v.adc_t == 0xF_FFFF || v.adc_p == 0xF_FFFF || v.adc_h == 0xFFFF;
        let expect = if all_ones {
            Err(String::from("malformed_reading"))
        } else {
            v.expect.clone()
        };
        match (&expect, result) {
            (Ok(want), Ok(got)) => {
                assert_eq!(
                    got.value("temperature"),
                    Some(want.temperature),
                    "{}",
                    v.name
                );
                assert_eq!(got.value("pressure"), Some(want.pressure), "{}", v.name);
                assert_eq!(got.value("humidity"), Some(want.humidity), "{}", v.name);
            }
            (Err(kind), Err(error)) => assert_eq!(error.kind.name(), kind, "{}", v.name),
            (want, got) => panic!("{}: expected {want:?}, got {got:?}", v.name),
        }
        checked += 1;
    }
    assert!(checked >= 25, "{checked}");
}

struct Vector {
    name: String,
    plausible: bool,
    calibration: Option<Calibration>,
    adc_t: i32,
    adc_p: i32,
    adc_h: i32,
    expect: Result<board_vm_drivers::bme280::Compensated, String>,
}

fn vectors() -> Vec<Vector> {
    let text = include_str!("../../../../fixtures/board-vm/devices/bme280_vectors.json");
    let json: serde_json::Value = serde_json::from_str(text).unwrap();
    json["vectors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            let c = &v["calibration"];
            let n = |name: &str| c[name].as_i64().unwrap();
            let build = || -> Option<Calibration> {
                Some(Calibration {
                    t1: n("dig_T1").try_into().ok()?,
                    t2: n("dig_T2").try_into().ok()?,
                    t3: n("dig_T3").try_into().ok()?,
                    p1: n("dig_P1").try_into().ok()?,
                    p2: n("dig_P2").try_into().ok()?,
                    p3: n("dig_P3").try_into().ok()?,
                    p4: n("dig_P4").try_into().ok()?,
                    p5: n("dig_P5").try_into().ok()?,
                    p6: n("dig_P6").try_into().ok()?,
                    p7: n("dig_P7").try_into().ok()?,
                    p8: n("dig_P8").try_into().ok()?,
                    p9: n("dig_P9").try_into().ok()?,
                    h1: n("dig_H1").try_into().ok()?,
                    h2: n("dig_H2").try_into().ok()?,
                    h3: n("dig_H3").try_into().ok()?,
                    h4: n("dig_H4").try_into().ok()?,
                    h5: n("dig_H5").try_into().ok()?,
                    h6: n("dig_H6").try_into().ok()?,
                })
            };
            let number = |k: &str| v[k].as_i64().unwrap() as i32;
            let expect = match v["expect"]["error"].as_str() {
                Some(kind) => Err(kind.to_owned()),
                None => {
                    let e = |k: &str| v["expect"][k].as_i64().unwrap() as i32;
                    Ok(board_vm_drivers::bme280::Compensated {
                        temperature: e("temperature"),
                        pressure: e("pressure"),
                        humidity: e("humidity"),
                    })
                }
            };
            Vector {
                name: v["name"].as_str().unwrap().to_owned(),
                plausible: v["plausible"].as_bool().unwrap(),
                calibration: build(),
                adc_t: number("adc_t"),
                adc_p: number("adc_p"),
                adc_h: number("adc_h"),
                expect,
            }
        })
        .collect()
}

#[test]
fn every_fixture_vector_matches_the_arithmetic_alone() {
    let vectors = vectors();
    assert_eq!(vectors.len(), 28);
    for v in &vectors {
        match v.calibration {
            None => assert_eq!(v.expect, Err("calibration".into()), "{}", v.name),
            Some(c) => {
                let got =
                    compensate(&c, v.adc_t, v.adc_p, v.adc_h).map_err(|k| k.name().to_owned());
                assert_eq!(got, v.expect, "{}", v.name);
            }
        }
    }
}

/// The data sheet's floating-point formulas, an implementation independent of
/// both the driver and the reference.
fn floating(c: &Calibration, adc_t: i32, adc_p: i32, adc_h: i32) -> (f64, f64, f64) {
    let f = |v: i16| f64::from(v);
    let t = f64::from(adc_t);
    let t1 = f64::from(c.t1);
    let var1 = (t / 16384.0 - t1 / 1024.0) * f(c.t2);
    let d = t / 131072.0 - t1 / 8192.0;
    let t_fine = var1 + d * d * f(c.t3);
    let mut var1 = t_fine / 2.0 - 64000.0;
    let mut var2 = var1 * var1 * f(c.p6) / 32768.0;
    var2 += var1 * f(c.p5) * 2.0;
    var2 = var2 / 4.0 + f(c.p4) * 65536.0;
    var1 = (f(c.p3) * var1 * var1 / 524288.0 + f(c.p2) * var1) / 524288.0;
    var1 = (1.0 + var1 / 32768.0) * f64::from(c.p1);
    let mut p = 1048576.0 - f64::from(adc_p);
    p = (p - var2 / 4096.0) * 6250.0 / var1;
    p += (f(c.p9) * p * p / 2147483648.0 + p * f(c.p8) / 32768.0 + f(c.p7)) / 16.0;
    let v = t_fine - 76800.0;
    let mut h = (f64::from(adc_h) - (f(c.h4) * 64.0 + f(c.h5) / 16384.0 * v))
        * (f(c.h2) / 65536.0
            * (1.0 + f64::from(c.h6) / 67108864.0 * v * (1.0 + f64::from(c.h3) / 67108864.0 * v)));
    h *= 1.0 - f64::from(c.h1) * h / 524288.0;
    (t_fine / 5120.0, p, h.clamp(0.0, 100.0))
}

#[test]
fn plausible_vectors_agree_with_the_floating_point_formulas() {
    let mut checked = 0;
    for v in vectors().iter().filter(|v| v.plausible) {
        let c = v.calibration.unwrap();
        let got = compensate(&c, v.adc_t, v.adc_p, v.adc_h).unwrap();
        let (t, p, h) = floating(&c, v.adc_t, v.adc_p, v.adc_h);
        assert!(
            (f64::from(got.temperature) / 100.0 - t).abs() <= 0.02,
            "{}",
            v.name
        );
        assert!(
            (f64::from(got.pressure) - p).abs() <= 6.0,
            "{}: {p}",
            v.name
        );
        assert!(
            (f64::from(got.humidity) / 1000.0 - h).abs() <= 0.1,
            "{}: {h}",
            v.name
        );
        checked += 1;
    }
    assert!(checked >= 5);
}

/// Cases computed by `bme280_reference.py` (the oracle), from seeded random
/// calibrations and raw counts. `tools/differential.py` regenerates them.
#[test]
fn seeded_cases_from_the_reference_match_exactly() {
    let text = include_str!("data/bme280_differential.txt");
    let (mut values, mut errors) = (0, 0);
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let (inputs, expect) = line.split_once(" = ").expect("case");
        let n: Vec<i64> = inputs.split(' ').map(|v| v.parse().unwrap()).collect();
        let c = Calibration {
            t1: n[0] as u16,
            t2: n[1] as i16,
            t3: n[2] as i16,
            p1: n[3] as u16,
            p2: n[4] as i16,
            p3: n[5] as i16,
            p4: n[6] as i16,
            p5: n[7] as i16,
            p6: n[8] as i16,
            p7: n[9] as i16,
            p8: n[10] as i16,
            p9: n[11] as i16,
            h1: n[12] as u8,
            h2: n[13] as i16,
            h3: n[14] as u8,
            h4: n[15] as i16,
            h5: n[16] as i16,
            h6: n[17] as i8,
        };
        let got = compensate(&c, n[18] as i32, n[19] as i32, n[20] as i32);
        let got = match got {
            Ok(v) => {
                values += 1;
                format!("{} {} {}", v.temperature, v.pressure, v.humidity)
            }
            Err(kind) => {
                errors += 1;
                kind.name().to_owned()
            }
        };
        assert_eq!(got, expect, "{line}");
    }
    assert!(values > 500 && errors > 500, "{values} {errors}");
}

#[test]
fn a_calibration_that_does_not_fit_twelve_bits_is_refused() {
    let mut c = *open_default_calibration();
    c.h4 = 2048;
    assert_eq!(c.check(), Err(ErrorKind::Calibration));
}

fn open_default_calibration() -> &'static Calibration {
    let (bus, clock) = fake(FaultPlan::new());
    let (_, sensor) = open(&bus, clock);
    Box::leak(Box::new(*sensor.driver().calibration().unwrap()))
}

#[test]
fn parsing_the_fake_parts_block_gives_its_calibration() {
    let parsed = open_default_calibration();
    let want = board_vm_fake_peripherals::Bme280Calibration::default();
    assert_eq!(
        (parsed.t1, parsed.t3, parsed.p9, parsed.h2, parsed.h4, parsed.h5, parsed.h6),
        (want.t1, want.t3, want.p9, want.h2, want.h4, want.h5, want.h6)
    );
    // Negative 12-bit fields sign-extend.
    let mut b = [0u8; 7];
    b[3] = 0xFF;
    b[4] = 0xFF;
    b[5] = 0xFF;
    let negative = Calibration::parse(&[1; 26], &b);
    assert_eq!((negative.h4, negative.h5), (-1, -1));
}

#[test]
fn data_that_a_vanished_part_leaves_behind_is_malformed() {
    let c = *open_default_calibration();
    // Every byte 0xFF, or only the tail of the block.
    for from in [0xF7u8, 0xF9, 0xFB] {
        let mut image = image(&c, 519_888, 415_148, 30_000);
        for register in from..=0xFE {
            image.set(register, 0xFF);
        }
        let (bus, clock) = bench(
            Part::Scripted(ScriptedPart::Registers(image)),
            FaultPlan::new(),
        );
        let (mut session, mut sensor) = open(&bus, clock);
        let error = sensor.read(&mut session).unwrap_err();
        assert_eq!(error.kind, ErrorKind::MalformedReading, "{from:#x}");
        assert_eq!(error.raw.as_ref().map(Vec::len), Some(8));
    }
}

/// The second block is checked on its own: with a good first block, zeros for
/// the second would make every humidity 0.
#[test]
fn a_blank_second_calibration_block_is_refused() {
    let c = *open_default_calibration();
    for fill in [0x00, 0xFF] {
        let mut image = image(&c, 519_888, 415_148, 30_000);
        for register in 0xE1..=0xE7 {
            image.set(register, fill);
        }
        let (bus, clock) = bench(
            Part::Scripted(ScriptedPart::Registers(image)),
            FaultPlan::new(),
        );
        let mut session = session(&bus, clock);
        let mut sensor = sensor(&mut session);
        let error = sensor.open(&mut session).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Calibration, "{fill:#x}");
    }
}

/// Each of the three fields on its own: all ones is refused, one count less is
/// not.
#[test]
fn an_adc_field_of_all_ones_is_malformed() {
    let c = *open_default_calibration();
    let (t, p, h) = (519_888, 415_148, 30_000);
    for (adc_t, adc_p, adc_h) in [(0xF_FFFF, p, h), (t, 0xF_FFFF, h), (t, p, 0xFFFF)] {
        let part = Part::Scripted(ScriptedPart::Registers(image(&c, adc_t, adc_p, adc_h)));
        let (bus, clock) = bench(part, FaultPlan::new());
        let (mut session, mut sensor) = open(&bus, clock);
        let error = sensor.read(&mut session).unwrap_err();
        assert_eq!(
            error.kind,
            ErrorKind::MalformedReading,
            "{adc_t} {adc_p} {adc_h}"
        );
    }
    let part = Part::Scripted(ScriptedPart::Registers(image(&c, t, p, 0xFFFE)));
    let (bus, clock) = bench(part, FaultPlan::new());
    let (mut session, mut sensor) = open(&bus, clock);
    assert_eq!(
        sensor.read(&mut session).unwrap().value("humidity"),
        Some(100_000)
    );
}

/// The part always sends zeros in the low half of 0xF9 and 0xFC: anything
/// else there is corrupt data, whether or not the tail was lost.
#[test]
fn a_set_bit_below_a_twenty_bit_field_is_malformed() {
    let c = *open_default_calibration();
    for (register, value) in [(0xF9u8, 0x01), (0xFC, 0x08)] {
        let mut image = image(&c, 519_888, 415_148, 30_000);
        image.set(register, value);
        let (bus, clock) = bench(
            Part::Scripted(ScriptedPart::Registers(image)),
            FaultPlan::new(),
        );
        let (mut session, mut sensor) = open(&bus, clock);
        let error = sensor.read(&mut session).unwrap_err();
        assert_eq!(error.kind, ErrorKind::MalformedReading, "{register:#x}");
    }
}
