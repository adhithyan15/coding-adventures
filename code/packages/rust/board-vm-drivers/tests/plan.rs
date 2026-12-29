//! The resource plan, over the Uno R4 WiFi's own table.
//!
//! The drivers know nothing about boards; the table is built here, the way an
//! application would, from `board-vm-targets`.

mod support;

use board_vm_drivers::error::ErrorKind;
use board_vm_drivers::plan::{PinMode, Pull};
use board_vm_drivers::{BoardProfile, I2cRoute, PinCaps, PinRef, ResourcePlan};
use board_vm_ir::features::{Feature, FeatureSet};

fn uno_r4_wifi() -> (Vec<PinCaps<'static>>, Vec<I2cRoute>) {
    let target = board_vm_targets::find_target("arduino-uno-r4-wifi").expect("target");
    let pins = target
        .digital_pins
        .iter()
        .map(|p| PinCaps {
            number: p.pin,
            label: p.label,
            input: p.supports_input,
            output: p.supports_output,
            pullup: p.supports_pullup,
            pulldown: p.supports_pulldown,
            adc: p.supports_adc,
            pwm: p.supports_pwm,
            reserved: false,
        })
        .collect();
    let routes = target
        .i2c_buses
        .iter()
        .map(|b| I2cRoute {
            bus: b.bus,
            sda: b.sda_pin,
            scl: b.scl_pin,
        })
        .collect();
    (pins, routes)
}

fn all() -> FeatureSet {
    FeatureSet::EMPTY
        .with(Feature::I2c)
        .with(Feature::Gpio)
        .with(Feature::Adc)
        .with(Feature::Pwm)
}

fn kind<T: std::fmt::Debug>(result: Result<T, board_vm_drivers::DeviceError>) -> ErrorKind {
    result.unwrap_err().kind
}

#[test]
fn bus_zero_and_a4_as_an_analog_input_cannot_both_be_claimed() {
    let (pins, i2c) = uno_r4_wifi();
    let profile = BoardProfile {
        pwm_bits: 0,
        latch_before_direction: false,
        adc_reference_mv: None,
        pins: &pins,
        i2c: &i2c,
    };
    let a4 = i2c.iter().find(|r| r.bus == 0).unwrap().sda;

    let mut plan = ResourcePlan::new(profile, all());
    plan.i2c_device(0, 0x76).unwrap();
    assert_eq!(
        kind(plan.pin(PinRef::Number(a4), PinMode::Analog)),
        ErrorKind::Config
    );

    let mut plan = ResourcePlan::new(profile, all());
    plan.pin(PinRef::Number(a4), PinMode::Analog).unwrap();
    assert_eq!(kind(plan.i2c_device(0, 0x76)), ErrorKind::Config);
    // The other bus shares no pin with A4.
    plan.i2c_device(1, 0x76).unwrap();
}

#[test]
fn claims_are_single_and_range_checked() {
    let (pins, i2c) = uno_r4_wifi();
    let profile = BoardProfile {
        pwm_bits: 0,
        latch_before_direction: false,
        adc_reference_mv: None,
        pins: &pins,
        i2c: &i2c,
    };
    let mut plan = ResourcePlan::new(profile, all());
    let device = plan.i2c_device(1, 0x76).unwrap();
    assert_eq!((device.bus(), device.address()), (1, 0x76));
    assert_eq!(kind(plan.i2c_device(1, 0x76)), ErrorKind::Config);
    plan.i2c_device(1, 0x6A).unwrap();
    for (bus, address) in [(7, 0x76), (1, 0x80), (1, 0x07), (1, 0x78)] {
        assert_eq!(kind(plan.i2c_device(bus, address)), ErrorKind::Config);
    }
    plan.i2c_device(1, 0x08).unwrap();
    plan.i2c_device(1, 0x77).unwrap();

    let led = plan.pin(PinRef::Number(13), PinMode::Output).unwrap();
    assert_eq!((led.pin(), led.mode()), (13, PinMode::Output));
    assert_eq!(
        kind(plan.pin(PinRef::Number(13), PinMode::Output)),
        ErrorKind::Config
    );
    assert_eq!(
        kind(plan.pin(PinRef::Number(200), PinMode::Output)),
        ErrorKind::Config
    );
    assert_eq!(
        kind(plan.pin(PinRef::Label("Z9"), PinMode::Output)),
        ErrorKind::Config
    );
    assert_eq!(
        kind(plan.pin(PinRef::Label(""), PinMode::Output)),
        ErrorKind::Config
    );
}

#[test]
fn a_pin_can_only_do_what_the_table_says() {
    let pins = [
        PinCaps {
            number: 3,
            label: "D3",
            input: true,
            output: false,
            pullup: false,
            pulldown: true,
            adc: false,
            pwm: true,
            reserved: false,
        },
        PinCaps {
            number: 4,
            label: "D4",
            input: true,
            output: true,
            pullup: true,
            pulldown: false,
            adc: true,
            pwm: false,
            reserved: true,
        },
    ];
    let i2c = [I2cRoute {
        bus: 0,
        sda: 4,
        scl: 5,
    }];
    let profile = BoardProfile {
        pwm_bits: 0,
        latch_before_direction: false,
        adc_reference_mv: None,
        pins: &pins,
        i2c: &i2c,
    };
    let mut plan = ResourcePlan::new(profile, all());
    let three = PinRef::Label("D3");
    assert_eq!(kind(plan.pin(three, PinMode::Output)), ErrorKind::Config);
    assert_eq!(
        kind(plan.pin(three, PinMode::Input(Pull::Up))),
        ErrorKind::Config
    );
    assert_eq!(kind(plan.pin(three, PinMode::Analog)), ErrorKind::Config);
    for mode in [PinMode::Input(Pull::None), PinMode::Output] {
        // Reserved, and a reserved bus line refuses the bus too.
        assert_eq!(kind(plan.pin(PinRef::Number(4), mode)), ErrorKind::Config);
    }
    assert_eq!(kind(plan.i2c_device(0, 0x20)), ErrorKind::Config);
    plan.pin(three, PinMode::Input(Pull::Down)).unwrap();
}

#[test]
fn two_buses_on_one_line_cannot_both_be_claimed() {
    let i2c = [
        I2cRoute {
            bus: 0,
            sda: 1,
            scl: 2,
        },
        I2cRoute {
            bus: 1,
            sda: 2,
            scl: 3,
        },
    ];
    let mut plan = ResourcePlan::new(
        BoardProfile {
            pwm_bits: 0,
            latch_before_direction: false,
            adc_reference_mv: None,
            pins: &[],
            i2c: &i2c,
        },
        all(),
    );
    plan.i2c_device(0, 0x20).unwrap();
    assert_eq!(kind(plan.i2c_device(1, 0x20)), ErrorKind::Config);
}

#[test]
fn a_board_without_the_feature_refuses_the_claim() {
    let (pins, i2c) = uno_r4_wifi();
    let profile = BoardProfile {
        pwm_bits: 0,
        latch_before_direction: false,
        adc_reference_mv: None,
        pins: &pins,
        i2c: &i2c,
    };
    let mut plan = ResourcePlan::new(profile, FeatureSet::EMPTY);
    assert_eq!(kind(plan.i2c_device(1, 0x76)), ErrorKind::UnsupportedBoard);
    for mode in [PinMode::Output, PinMode::Analog, PinMode::Pwm] {
        assert_eq!(
            kind(plan.pin(PinRef::Number(13), mode)),
            ErrorKind::UnsupportedBoard
        );
    }
}

#[test]
fn a_grant_from_another_plan_is_not_recognised() {
    let (pins, i2c) = uno_r4_wifi();
    let profile = BoardProfile {
        pwm_bits: 0,
        latch_before_direction: false,
        adc_reference_mv: None,
        pins: &pins,
        i2c: &i2c,
    };
    let mut ours = ResourcePlan::new(profile, all());
    let mut theirs = ResourcePlan::new(profile, all());
    let foreign = theirs.i2c_device(1, 0x76).unwrap();
    let pin = theirs
        .pin(PinRef::Number(2), PinMode::Input(Pull::Up))
        .unwrap();
    let mine = ours.i2c_device(1, 0x76).unwrap();
    assert!(ours.issued(&mine));
    assert!(!ours.issued(&foreign));
    assert!(!ours.issued_pin(&pin));
    assert!(theirs.issued_pin(&pin));
    assert_eq!(ours.features(), all());
}
