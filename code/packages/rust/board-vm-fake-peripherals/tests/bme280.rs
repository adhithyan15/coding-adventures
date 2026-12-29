//! Register-level behaviour of the fake BME280.

mod support;

use board_vm_fake_peripherals::*;
use support::*;

fn setup<'c>(clock: &'c VirtualClock, environment: Environment) -> FakeBus<'c> {
    let mut bus = FakeBus::new(clock, BusConfig::default());
    attach(&mut bus, BME, bme(environment), FaultPlan::new());
    bus
}

#[test]
fn chip_id_and_reset_values() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, Environment::default());
    assert_eq!(reg(&mut bus, BME, 0xD0), 0x60);
    // Table 18.
    assert_eq!(
        read::<8>(&mut bus, BME, 0xF7).unwrap(),
        [0x80, 0, 0, 0x80, 0, 0, 0x80, 0]
    );
    assert_eq!(read::<4>(&mut bus, BME, 0xF2).unwrap(), [0, 0, 0, 0]);
    assert_eq!(reg(&mut bus, BME, 0xF5), 0);
    assert_eq!(reg(&mut bus, BME, 0xE0), 0);
}

/// The bytes a driver must find, from the data sheet's Table 16 layout applied
/// to the BMP280 worked-example trimming values.
#[test]
fn calibration_block_layout() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, Environment::default());
    let a: [u8; 26] = read(&mut bus, BME, 0x88).unwrap();
    assert_eq!(&a[0..6], &[0x70, 0x6B, 0x43, 0x67, 0x18, 0xFC]); // T1 T2 T3
    assert_eq!(&a[6..8], &[0x7D, 0x8E]); // P1 = 36477
    assert_eq!(&a[22..24], &[0x70, 0x17]); // P9 = 6000
    assert_eq!(a[24], 0); // 0xA0 unused
    assert_eq!(a[25], 75); // H1
                           // H2 = 362, H3 = 0, H4 = 312 = 0x138, H5 = 50 = 0x032, H6 = 30.
    assert_eq!(
        read::<7>(&mut bus, BME, 0xE1).unwrap(),
        [0x6A, 0x01, 0x00, 0x13, 0x28, 0x03, 0x1E]
    );
}

#[test]
fn forced_measurement_takes_the_maximum_time() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, Environment::default());
    write(&mut bus, BME, 0xF2, 0x01);
    write(&mut bus, BME, 0xF4, 0x25);
    let triggered = clock.now_us();
    assert_eq!(reg(&mut bus, BME, 0xF3), 0x08);
    // 1.25 + 2.3 + (2.3 + 0.575) + (2.3 + 0.575) ms = 9.3 ms (section 9.1).
    clock.elapse_us(triggered + 9_300 - clock.now_us() - 500);
    assert_eq!(reg(&mut bus, BME, 0xF3), 0x08);
    assert_eq!(reg(&mut bus, BME, 0xF7), 0x80);
    clock.elapse_us(500);
    assert_eq!(reg(&mut bus, BME, 0xF3), 0x00);
    assert_ne!(read::<8>(&mut bus, BME, 0xF7).unwrap()[3], 0x80);
    assert_eq!(reg(&mut bus, BME, 0xF4), 0x24, "back to sleep");
}

fn close(decoded: &Decoded, t: i32, p: i32, h: i32) {
    assert!(
        (decoded.t_centi - f64::from(t)).abs() <= 1.5,
        "T {} {t}",
        decoded.t_centi
    );
    assert!(
        (decoded.p_pa - f64::from(p)).abs() <= 8.0,
        "P {} {p}",
        decoded.p_pa
    );
    assert!(
        (decoded.h_milli - f64::from(h)).abs() <= 60.0,
        "H {} {h}",
        decoded.h_milli
    );
}

#[test]
fn a_driver_decodes_the_scenario() {
    let clock = VirtualClock::new();
    let environment = Environment {
        temperature_centi_c: Signal::ramp(2000, 3000, 1_000_000),
        pressure_pa: Signal::constant(98_765),
        humidity_milli_pct: Signal::constant(61_500),
    };
    let mut bus = setup(&clock, environment);
    for _ in 0..12 {
        let raw = measure(&mut bus, &clock);
        let at = clock.now_us().min(1_000_000);
        let decoded = decode(&mut bus, raw);
        // The measurement finished up to a few milliseconds before `at`.
        let expected = 2000 + (at / 1000) as i32;
        assert!(
            (decoded.t_centi - f64::from(expected)).abs() < 8.0,
            "{} {expected}",
            decoded.t_centi
        );
        assert!((decoded.p_pa - 98_765.0).abs() <= 8.0);
        assert!((decoded.h_milli - 61_500.0).abs() <= 60.0);
        clock.elapse_us(90_000);
    }
}

/// A property test: random environments across the part's rated range.
#[test]
fn any_environment_decodes() {
    for seed in 0..200u64 {
        let pick = |stream, low: i32, high: i32| {
            low + (noise(seed, stream, 0) % (high - low) as u64) as i32
        };
        let (t, p, h) = (
            pick(0, -4000, 8500),
            pick(1, 30_000, 110_000),
            pick(2, 1_000, 99_000),
        );
        let clock = VirtualClock::new();
        let mut bus = setup(
            &clock,
            Environment {
                temperature_centi_c: Signal::constant(t),
                pressure_pa: Signal::constant(p),
                humidity_milli_pct: Signal::constant(h),
            },
        );
        let raw = measure(&mut bus, &clock);
        close(&decode(&mut bus, raw), t, p, h);
    }
}

#[test]
fn noise_repeats_with_the_seed_and_changes_with_it() {
    let trace = |seed| {
        let clock = VirtualClock::new();
        let environment = Environment {
            temperature_centi_c: Signal::constant(2500).with_noise(50),
            ..Environment::default()
        };
        let mut bus = FakeBus::new(&clock, BusConfig::default());
        attach(
            &mut bus,
            BME,
            Part::Bme280(Bme280::new(environment).with_seed(seed)),
            FaultPlan::new(),
        );
        core::array::from_fn::<_, 6, _>(|_| measure(&mut bus, &clock))
    };
    assert_eq!(trace(7), trace(7));
    assert_ne!(trace(7), trace(8));
}

#[test]
fn writes_are_register_data_pairs() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, Environment::default());
    // Two pairs in one write; the second is not "F5 = F4".
    bus.i2c_write(1, BME, &[0xF5, 0xA0, 0xF4, 0x24]).unwrap();
    assert_eq!(read::<2>(&mut bus, BME, 0xF4).unwrap(), [0x24, 0xA0]);
    // A lone byte only sets the pointer, and a plain read continues from it.
    bus.i2c_write(1, BME, &[0xD0]).unwrap();
    let mut id = [0];
    bus.i2c_read(1, BME, &mut id).unwrap();
    assert_eq!(id, [0x60]);
    // Read-only registers ignore writes.
    write(&mut bus, BME, 0xD0, 0x12);
    assert_eq!(reg(&mut bus, BME, 0xD0), 0x60);
}

#[test]
fn humidity_setting_waits_for_ctrl_meas() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, Environment::default());
    write(&mut bus, BME, 0xF4, 0x25);
    write(&mut bus, BME, 0xF2, 0x01); // ignored: a measurement is running
    assert_eq!(reg(&mut bus, BME, 0xF2), 0);
    clock.elapse_us(10_000);
    write(&mut bus, BME, 0xF2, 0x01); // accepted, not yet in effect
    clock.elapse_us(10_000);
    assert_eq!(
        read::<2>(&mut bus, BME, 0xFD).unwrap(),
        [0x80, 0],
        "humidity was skipped"
    );
    write(&mut bus, BME, 0xF4, 0x25);
    clock.elapse_us(10_000);
    assert_ne!(read::<2>(&mut bus, BME, 0xFD).unwrap(), [0x80, 0]);
}

#[test]
fn skipped_channels_and_oversampling() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, Environment::default());
    write(&mut bus, BME, 0xF4, 0x01); // forced, everything skipped
    clock.elapse_us(2_000);
    assert_eq!(
        read::<8>(&mut bus, BME, 0xF7).unwrap(),
        [0x80, 0, 0, 0x80, 0, 0, 0x80, 0]
    );
    // ×1: 16 bits, so the low nibble is empty. ×16 fills all 20.
    let raw = measure(&mut bus, &clock);
    assert_eq!(raw[5], 0);
    write(&mut bus, BME, 0xF2, 0x05);
    write(&mut bus, BME, 0xF4, 0xB5);
    clock.elapse_us(120_000);
    let fine: [u8; 8] = read(&mut bus, BME, 0xF7).unwrap();
    close(&decode(&mut bus, fine), 2500, 101_325, 45_000);
    // The filter also gives 20 bits.
    write(&mut bus, BME, 0xF5, 0x04);
    let filtered = measure(&mut bus, &clock);
    close(&decode(&mut bus, filtered), 2500, 101_325, 45_000);
}

#[test]
fn soft_reset_loses_configuration_and_copies_nvm() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, Environment::default());
    measure(&mut bus, &clock);
    write(&mut bus, BME, 0xE0, 0x55); // not the reset word
    assert_eq!(reg(&mut bus, BME, 0xF2), 1);
    write(&mut bus, BME, 0xE0, 0xB6);
    assert_eq!(reg(&mut bus, BME, 0xF3), 0x01, "im_update");
    assert_eq!(read::<2>(&mut bus, BME, 0x88).unwrap(), [0, 0]);
    clock.elapse_us(2_000);
    assert_eq!(reg(&mut bus, BME, 0xF3), 0);
    assert_eq!(reg(&mut bus, BME, 0xF2), 0);
    assert_eq!(read::<2>(&mut bus, BME, 0x88).unwrap(), [0x70, 0x6B]);
    assert_eq!(reg(&mut bus, BME, 0xF7), 0x80);
}

#[test]
fn normal_mode_cycles_and_two_reads_may_differ() {
    let clock = VirtualClock::new();
    let environment = Environment {
        temperature_centi_c: Signal::ramp(2000, 4000, 2_000_000),
        ..Environment::default()
    };
    let mut bus = setup(&clock, environment);
    write(&mut bus, BME, 0xF5, 0x20); // standby 62.5 ms
    write(&mut bus, BME, 0xF4, 0x27); // normal mode, T and P ×1
    write(&mut bus, BME, 0xF5, 0xE0); // ignored in normal mode
    assert_eq!(reg(&mut bus, BME, 0xF5), 0x20);
    assert_eq!(reg(&mut bus, BME, 0xF3), 0x08);
    clock.elapse_us(10_000);
    assert_eq!(reg(&mut bus, BME, 0xF3), 0, "standing by");
    let first: [u8; 8] = read(&mut bus, BME, 0xF7).unwrap();
    clock.elapse_us(1_000_000); // many cycles later
    let second: [u8; 8] = read(&mut bus, BME, 0xF7).unwrap();
    let (first, second) = (decode(&mut bus, first), decode(&mut bus, second));
    assert!(second.t_centi > first.t_centi + 800.0);
    assert_eq!(reg(&mut bus, BME, 0xF4), 0x27, "stays in normal mode");
    write(&mut bus, BME, 0xF4, 0x24); // sleep
    assert_eq!(reg(&mut bus, BME, 0xF3), 0);
}

#[test]
fn a_custom_calibration_is_stored_and_decodes() {
    let clock = VirtualClock::new();
    let calibration = Bme280Calibration {
        t1: 28_000,
        h4: -5,
        h5: -7,
        ..Bme280Calibration::default()
    };
    let part = Bme280::new(Environment::default()).with_calibration(calibration);
    let mut bus = FakeBus::new(&clock, BusConfig::default());
    attach(&mut bus, BME, Part::Bme280(part), FaultPlan::new());
    let raw = measure(&mut bus, &clock);
    close(&decode(&mut bus, raw), 2500, 101_325, 45_000);
}

#[test]
fn humidity_words_must_fit_twelve_bits() {
    let build = |h4, h5| {
        let calibration = Bme280Calibration {
            h4,
            h5,
            ..Bme280Calibration::default()
        };
        std::panic::catch_unwind(|| {
            Bme280::new(Environment::default()).with_calibration(calibration)
        })
        .is_ok()
    };
    assert!(build(-2048, 2047) && build(2047, -2048));
    for (h4, h5) in [(2048, 0), (-2049, 0), (0, 2048), (0, -2049)] {
        assert!(!build(h4, h5), "{h4} {h5}");
    }
}
