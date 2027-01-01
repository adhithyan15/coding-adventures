//! Register-level behaviour of the fake LSM6DSOX.

mod support;

use board_vm_fake_peripherals::*;
use support::*;

fn setup<'c>(clock: &'c VirtualClock, motion: Motion) -> FakeBus<'c> {
    let mut bus = FakeBus::new(clock, BusConfig::default());
    attach(&mut bus, IMU, imu(motion), FaultPlan::new());
    bus
}

/// Accelerometer and gyroscope at 104 Hz, block data update, auto-increment.
fn start(bus: &mut FakeBus<'_>, clock: &VirtualClock, ctrl1: u8, ctrl2: u8) {
    write(bus, IMU, 0x12, 0x44);
    bus.i2c_write(1, IMU, &[0x10, ctrl1, ctrl2]).unwrap();
    clock.elapse_us(100_000);
}

fn moving() -> Motion {
    Motion {
        accel_mg: [
            Signal::constant(-250),
            Signal::constant(500),
            Signal::constant(1000),
        ],
        gyro_mdps: [
            Signal::constant(10_000),
            Signal::constant(-20_000),
            Signal::constant(100_000),
        ],
        temperature_centi_c: Signal::constant(3125),
    }
}

#[test]
fn identity_and_reset_values() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, Motion::default());
    assert_eq!(reg(&mut bus, IMU, 0x0F), 0x6C);
    // Table 21 defaults.
    assert_eq!(read::<4>(&mut bus, IMU, 0x10).unwrap(), [0, 0, 0x04, 0]);
    assert_eq!(reg(&mut bus, IMU, 0x02), 0x3F);
    assert_eq!(reg(&mut bus, IMU, 0x18), 0xE0);
    assert_eq!(reg(&mut bus, IMU, 0x1E), 0, "powered down");
    assert_eq!(imu_burst(&mut bus), [0; 6]);
    assert_eq!(reg(&mut bus, IMU, 0x70), 0, "outside the model");
}

/// Known answers from Table 2: sensitivity in micro-g and micro-dps per count.
#[test]
fn every_full_scale_decodes() {
    for (ctrl1, ug) in [(0x40, 61), (0x44, 488), (0x48, 122), (0x4C, 244)] {
        for (ctrl2, udps) in [
            (0x40, 8_750),
            (0x42, 4_375),
            (0x44, 17_500),
            (0x48, 35_000),
            (0x4C, 70_000),
        ] {
            let clock = VirtualClock::new();
            let mut bus = setup(&clock, moving());
            start(&mut bus, &clock, ctrl1, ctrl2);
            let words = imu_burst(&mut bus);
            for (axis, mg) in [(3, -250i64), (4, 500), (5, 1000)] {
                let decoded = i64::from(words[axis]) * ug / 1000;
                assert!((decoded - mg).abs() <= 1, "{ctrl1:x}: {decoded} {mg}");
            }
            // ±125 dps clips at about ±143 dps, so 100 dps still fits.
            for (axis, mdps) in [(0, 10_000i64), (1, -20_000), (2, 100_000)] {
                let decoded = i64::from(words[axis]) * udps / 1000;
                assert!((decoded - mdps).abs() <= 70, "{ctrl2:x}: {decoded} {mdps}");
            }
        }
    }
}

/// Table 4: 256 counts per degree, zero at 25 °C.
#[test]
fn temperature_word() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, moving());
    start(&mut bus, &clock, 0x40, 0);
    let raw = i16::from_le_bytes(read(&mut bus, IMU, 0x20).unwrap());
    assert_eq!(raw, 1600);
    // Gyroscope alone also runs the temperature sensor.
    let mut bus = setup(&clock, moving());
    start(&mut bus, &clock, 0, 0x40);
    assert_eq!(i16::from_le_bytes(read(&mut bus, IMU, 0x20).unwrap()), 1600);
}

#[test]
fn saturates_instead_of_wrapping() {
    let clock = VirtualClock::new();
    let mut motion = Motion::default();
    motion.accel_mg[0] = Signal::constant(5_000);
    motion.accel_mg[1] = Signal::constant(-5_000);
    let mut bus = setup(&clock, motion);
    start(&mut bus, &clock, 0x40, 0x40); // ±2 g
    let words = imu_burst(&mut bus);
    assert_eq!((words[3], words[4]), (i16::MAX, i16::MIN));
}

#[test]
fn data_ready_bits_follow_the_data_rate() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, Motion::default());
    write(&mut bus, IMU, 0x10, 0x10); // 12.5 Hz: one sample every 80 ms
    write(&mut bus, IMU, 0x11, 0x10);
    assert_eq!(reg(&mut bus, IMU, 0x1E), 0);
    clock.elapse_us(80_000);
    assert_eq!(reg(&mut bus, IMU, 0x1E) & 0x05, 0x05, "XLDA and TDA");
    assert_eq!(reg(&mut bus, IMU, 0x1E) & 0x02, 0, "gyro still turning on");
    read::<6>(&mut bus, IMU, 0x28).unwrap();
    assert_eq!(reg(&mut bus, IMU, 0x1E) & 0x01, 0, "read clears XLDA");
    clock.elapse_us(80_000);
    assert_eq!(reg(&mut bus, IMU, 0x1E), 0x07);
}

/// Read one axis as two transactions while the value is changing.
fn split_read(bdu: bool) -> (i16, i16, i16) {
    let clock = VirtualClock::new();
    let mut motion = Motion::default();
    motion.accel_mg[0] = Signal::ramp(0, 2_000, 2_000_000);
    let mut bus = setup(&clock, motion);
    write(&mut bus, IMU, 0x12, if bdu { 0x44 } else { 0x04 });
    write(&mut bus, IMU, 0x10, 0x40);
    clock.elapse_us(496_000);
    let before = i16::from_le_bytes(read(&mut bus, IMU, 0x28).unwrap());
    let low = reg(&mut bus, IMU, 0x28);
    clock.elapse_us(500_000);
    let high = reg(&mut bus, IMU, 0x29);
    let after = i16::from_le_bytes(read(&mut bus, IMU, 0x28).unwrap());
    (before, i16::from_le_bytes([low, high]), after)
}

#[test]
fn block_data_update_prevents_torn_reads() {
    let (before, whole, after) = split_read(true);
    assert!((whole - before).abs() < 200, "{before} {whole}");
    assert!(after - whole > 7_000);
    let (before, torn, after) = split_read(false);
    // The high byte comes from half a second later.
    assert!(torn.to_le_bytes()[1] > before.to_le_bytes()[1] + 20);
    assert!(torn <= after + 255);
}

#[test]
fn auto_increment_can_be_turned_off() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, Motion::default());
    write(&mut bus, IMU, 0x12, 0x00);
    assert_eq!(read::<3>(&mut bus, IMU, 0x0F).unwrap(), [0x6C; 3]);
    // With it off, further bytes of a write land in the same register.
    bus.i2c_write(1, IMU, &[0x10, 0x40, 0x50]).unwrap();
    assert_eq!(reg(&mut bus, IMU, 0x10), 0x50);
    assert_eq!(reg(&mut bus, IMU, 0x11), 0);
}

#[test]
fn software_reset_and_read_only_registers() {
    let clock = VirtualClock::new();
    let mut bus = setup(&clock, Motion::default());
    write(&mut bus, IMU, 0x0F, 0x00);
    write(&mut bus, IMU, 0x1E, 0xFF);
    write(&mut bus, IMU, 0x19, 0x20);
    write(&mut bus, IMU, 0x70, 0x20);
    assert_eq!(reg(&mut bus, IMU, 0x0F), 0x6C);
    assert_eq!(reg(&mut bus, IMU, 0x1E), 0);
    assert_eq!(reg(&mut bus, IMU, 0x19), 0x20);
    start(&mut bus, &clock, 0x40, 0x40);
    bus.i2c_write(1, IMU, &[0x12, 0x01]).unwrap();
    // The bit is visible only for the reset time, shorter than a transaction
    // at 100 kHz, so it has already cleared.
    assert_eq!(reg(&mut bus, IMU, 0x12), 0x04);
    assert_eq!(read::<2>(&mut bus, IMU, 0x10).unwrap(), [0, 0]);
    assert_eq!(reg(&mut bus, IMU, 0x19), 0);
}

#[test]
fn a_fast_bus_can_see_the_reset_bit() {
    let clock = VirtualClock::new();
    let config = BusConfig {
        i2c_hz: 1_000_000,
        ..BusConfig::default()
    };
    let mut bus = FakeBus::new(&clock, config);
    attach(&mut bus, IMU, imu(Motion::default()), FaultPlan::new());
    write(&mut bus, IMU, 0x12, 0x01);
    assert_eq!(reg(&mut bus, IMU, 0x12), 0x05);
    clock.elapse_us(50);
    assert_eq!(reg(&mut bus, IMU, 0x12), 0x04);
}

#[test]
fn the_same_seed_gives_the_same_samples() {
    let trace = |seed| {
        let clock = VirtualClock::new();
        let mut motion = Motion::default();
        motion.accel_mg[2] = Signal::constant(1000).with_noise(20);
        let part = Part::Lsm6dsox(Lsm6dsox::new(motion).with_seed(seed));
        let mut bus = FakeBus::new(&clock, BusConfig::default());
        attach(&mut bus, IMU, part, FaultPlan::new());
        start(&mut bus, &clock, 0x40, 0);
        core::array::from_fn::<_, 8, _>(|_| {
            clock.elapse_us(10_000);
            imu_burst(&mut bus)[5]
        })
    };
    assert_eq!(trace(1), trace(1));
    assert_ne!(trace(1), trace(2));
}
