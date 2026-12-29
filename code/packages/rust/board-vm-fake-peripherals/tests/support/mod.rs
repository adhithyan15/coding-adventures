//! A tiny driver written only against the wire, for the tests.
//!
//! It deliberately does **not** reuse the fake's arithmetic. BME280 raw values
//! are decoded with the data sheet's double-precision formulas
//! (BST-BME280-DS001-23, section 8.1), while the fake inverts the integer
//! ones; agreement is evidence that both transcriptions are right.

#![allow(dead_code)]

use board_vm_fake_peripherals::*;

pub const BME: u8 = 0x76;
pub const IMU: u8 = 0x6A;

pub fn attach<'p>(bus: &mut FakeBus<'p>, address: u8, part: Part<'p>, faults: FaultPlan) {
    assert!(bus.attach(1, address, part, faults).is_ok());
}

pub fn bme<'p>(environment: Environment) -> Part<'p> {
    Part::Bme280(Bme280::new(environment))
}

pub fn imu<'p>(motion: Motion) -> Part<'p> {
    Part::Lsm6dsox(Lsm6dsox::new(motion))
}

pub fn read<const N: usize>(
    bus: &mut FakeBus<'_>,
    address: u8,
    register: u8,
) -> Result<[u8; N], BusError> {
    let mut out = [0; N];
    bus.i2c_write_read(1, address, &[register], &mut out)?;
    Ok(out)
}

pub fn reg(bus: &mut FakeBus<'_>, address: u8, register: u8) -> u8 {
    read::<1>(bus, address, register).unwrap()[0]
}

pub fn write(bus: &mut FakeBus<'_>, address: u8, register: u8, value: u8) {
    bus.i2c_write(1, address, &[register, value]).unwrap();
}

/// Oversampling ×1 for all three, then one forced measurement.
pub fn measure(bus: &mut FakeBus<'_>, clock: &VirtualClock) -> [u8; 8] {
    write(bus, BME, 0xF2, 0x01);
    write(bus, BME, 0xF4, 0x25);
    clock.elapse_us(10_000);
    read(bus, BME, 0xF7).unwrap()
}

pub struct Decoded {
    pub t_centi: f64,
    pub p_pa: f64,
    pub h_milli: f64,
}

/// Read the calibration block and decode `raw` in floating point.
pub fn decode(bus: &mut FakeBus<'_>, raw: [u8; 8]) -> Decoded {
    let a: [u8; 26] = read(bus, BME, 0x88).unwrap();
    let b: [u8; 7] = read(bus, BME, 0xE1).unwrap();
    let u = |i: usize| f64::from(u16::from_le_bytes([a[i], a[i + 1]]));
    let s = |i: usize| f64::from(i16::from_le_bytes([a[i], a[i + 1]]));
    let twenty =
        |m: u8, l: u8, x: u8| f64::from(u32::from(m) << 12 | u32::from(l) << 4 | u32::from(x) >> 4);
    let adc_p = twenty(raw[0], raw[1], raw[2]);
    let adc_t = twenty(raw[3], raw[4], raw[5]);
    let adc_h = f64::from(u16::from_be_bytes([raw[6], raw[7]]));

    let var1 = (adc_t / 16384.0 - u(0) / 1024.0) * s(2);
    let d = adc_t / 131072.0 - u(0) / 8192.0;
    let t_fine = var1 + d * d * s(4);
    let t_centi = t_fine / 5120.0 * 100.0;

    let mut var1 = t_fine / 2.0 - 64000.0;
    let mut var2 = var1 * var1 * s(16) / 32768.0;
    var2 += var1 * s(14) * 2.0;
    var2 = var2 / 4.0 + s(12) * 65536.0;
    var1 = (s(10) * var1 * var1 / 524288.0 + s(8) * var1) / 524288.0;
    var1 = (1.0 + var1 / 32768.0) * u(6);
    let mut p = 1048576.0 - adc_p;
    p = (p - var2 / 4096.0) * 6250.0 / var1;
    let var1 = s(22) * p * p / 2147483648.0;
    let var2 = p * s(20) / 32768.0;
    let p_pa = p + (var1 + var2 + s(18)) / 16.0;

    let h1 = f64::from(a[25]);
    let h2 = f64::from(i16::from_le_bytes([b[0], b[1]]));
    let h3 = f64::from(b[2]);
    let h4 = f64::from((i16::from(b[3] as i8) << 4) | i16::from(b[4] & 0x0F));
    let h5 = f64::from((i16::from(b[5] as i8) << 4) | i16::from(b[4] >> 4));
    let h6 = f64::from(b[6] as i8);
    let mut h = t_fine - 76800.0;
    h = (adc_h - (h4 * 64.0 + h5 / 16384.0 * h))
        * (h2 / 65536.0 * (1.0 + h6 / 67108864.0 * h * (1.0 + h3 / 67108864.0 * h)));
    h *= 1.0 - h1 * h / 524288.0;
    Decoded {
        t_centi,
        p_pa,
        h_milli: h.clamp(0.0, 100.0) * 1000.0,
    }
}

/// The six gyroscope and accelerometer words from one burst.
pub fn imu_burst(bus: &mut FakeBus<'_>) -> [i16; 6] {
    let raw: [u8; 12] = read(bus, IMU, 0x22).unwrap();
    core::array::from_fn(|i| i16::from_le_bytes([raw[2 * i], raw[2 * i + 1]]))
}
