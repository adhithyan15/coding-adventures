//! `analog`, `button` and `led` against the F1 pins, through the real runtime.
//!
//! The question every actuator test asks is the same: **what is the pin doing
//! now, and did the library say anything about it that is not true?**

mod support;

use board_vm_drivers::button::{Active, Button};
use board_vm_drivers::emit::{self, PinProgram, UploadCap};
use board_vm_drivers::error::{ErrorKind, ResetOutcome};
use board_vm_drivers::plan::{PinMode, Pull};
use board_vm_drivers::session::{Clock, LinkFailure, Value};
use board_vm_drivers::Analog;
use board_vm_drivers::{
    ActuatorState, BusTransaction, DeviceError, Led, LedOptions, Load, PinRef, ResourcePlan,
    RunMode, Session,
};
use board_vm_fake_peripherals::{
    AnalogShape, AnalogSource, BusConfig, Button as FakeButton, Extreme, FakeBus, FaultKind,
    FaultPlan, FaultRule, Input, Part, PinChange, PinDrive, RegisterMap, ScriptedPart, Selector,
    Timebase, VirtualClock,
};
use board_vm_ir::features::{Feature, FeatureSet};
use board_vm_ir::{parse_module, validate, CapabilitySet};
use serde_json::Value as Json;
use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::rc::Rc;
use support::*;

const LAMP: u8 = 13;
const DIMMER: u8 = 3;
const KEY: u8 = 2;
const WIPER: u8 = 14;

fn bench() -> (Bus, &'static VirtualClock) {
    let clock = leak_clock();
    let bus = FakeBus::new(clock, BusConfig::default());
    (Rc::new(RefCell::new(bus)), clock)
}

/// A clock whose answers can be scripted; after the script it is the bench's.
struct Scripted(&'static VirtualClock, Rc<RefCell<VecDeque<i64>>>);

impl Clock for Scripted {
    fn now_ms(&mut self) -> i64 {
        let next = self.1.borrow_mut().pop_front();
        next.unwrap_or((self.0.now_us() / 1000) as i64)
    }
    fn sleep_ms(&mut self, ms: u32) {
        self.0.elapse_us(u64::from(ms) * 1000);
    }
}

type Rig = Session<Link, Scripted>;
type Times = Rc<RefCell<VecDeque<i64>>>;

fn rig_with(features: FeatureSet, cap: UploadCap) -> (Rig, Bus, Times) {
    let (bus, clock) = bench();
    clock.elapse_us(5_000_000);
    let times = Times::default();
    let session = Session::new(
        Link::new(bus.clone(), clock),
        Scripted(clock, times.clone()),
        ResourcePlan::new(profile(), features),
        cap,
    );
    (session, bus, times)
}

fn rig() -> (Rig, Bus, Times) {
    rig_with(features(), cap())
}

fn drive_of(bus: &Bus, pin: u8) -> PinDrive {
    bus.borrow_mut().drive(pin.into())
}

fn options(active: Active, safe_on: bool) -> LedOptions {
    LedOptions {
        active,
        load: Load::Indicator,
        safe_on,
        brightness_permille: None,
    }
}

fn lamp(session: &mut Rig, options: LedOptions) -> Led {
    let (pin, mode) = match options.brightness_permille {
        None => (LAMP, PinMode::Output),
        Some(_) => (DIMMER, PinMode::Pwm),
    };
    let grant = session.plan_mut().pin(PinRef::Number(pin), mode).unwrap();
    Led::new(grant, options).unwrap()
}

fn key(session: &mut Rig, pull: Pull, active: Active) -> Button {
    let grant = session
        .plan_mut()
        .pin(PinRef::Number(KEY), PinMode::Input(pull))
        .unwrap();
    Button::new(grant, active).unwrap()
}

fn level(high: bool) -> PinDrive {
    if high {
        PinDrive::High
    } else {
        PinDrive::Low
    }
}

// ---------------------------------------------------------------- button

#[test]
fn a_button_reads_pressed_in_both_wirings_and_leaves_nothing_claimed() {
    for (pin, pull, active, part) in [
        (KEY, Pull::Up, Active::Low, FakeButton::to_ground(1)),
        (DIMMER, Pull::Down, Active::High, FakeButton::to_supply(1)),
    ] {
        let (bus, clock) = bench();
        clock.elapse_us(5_000_000);
        let mut session = Session::new(
            Link::new(bus.clone(), clock),
            Scripted(clock, Times::default()),
            ResourcePlan::new(profile(), features()),
            cap(),
        );
        let part = part.press(5_100_000, 100_000);
        bus.borrow_mut()
            .connect(pin.into(), Input::Button(part), FaultPlan::new())
            .unwrap();
        let grant = session
            .plan_mut()
            .pin(PinRef::Number(pin), PinMode::Input(pull))
            .unwrap();
        let mut button = Button::new(grant, active).unwrap();
        button.open(&mut session).unwrap();
        for (advance_us, pressed) in [(0, 0), (100_000, 1), (100_000, 0)] {
            clock.elapse_us(advance_us);
            let reading = button.read(&mut session).unwrap();
            assert_eq!(reading.value("pressed"), Some(pressed), "{pull:?}");
            let channel = reading.channel("pressed").unwrap();
            assert_eq!((channel.unit, channel.scale), ("bool", 1));
            let high = (pressed == 1) == (active == Active::High);
            assert_eq!(reading.raw(), [u8::from(high)]);
            assert!(reading.received_ms >= reading.requested_ms);
        }
        assert_eq!(drive_of(&bus, pin), PinDrive::Undriven);
        assert!(session.link().modes.iter().all(|m| *m == RunMode::Release));
    }
}

/// Every reading is the finger's position at the moment the pin was read.
#[test]
fn seeded_presses_read_as_they_happen() {
    let (bus, clock) = bench();
    let part = FakeButton::to_ground(SEED).seeded_presses(8, 1_000_000);
    bus.borrow_mut()
        .connect(KEY.into(), Input::Button(part), FaultPlan::new())
        .unwrap();
    let mut session = session(&bus, clock);
    let grant = session
        .plan_mut()
        .pin(PinRef::Number(KEY), PinMode::Input(Pull::Up))
        .unwrap();
    let mut button = Button::new(grant, Active::Low).unwrap();
    button.open(&mut session).unwrap();
    let mut rng = Rng::new(SEED);
    let mut seen = [0; 2];
    for _ in 0..400 {
        clock.elapse_us(rng.below(40_000) + 1);
        let down = part.is_pressed(clock.now_us());
        let reading = button.read(&mut session).unwrap();
        assert_eq!(reading.value("pressed"), Some(down.into()));
        seen[usize::from(down)] += 1;
    }
    assert!(seen[0] > 0 && seen[1] > 0, "{seen:?}");
}

#[test]
fn a_button_refuses_what_it_cannot_do_before_sending() {
    let (mut session, _, _) = rig();
    let output = session
        .plan_mut()
        .pin(PinRef::Number(LAMP), PinMode::Output)
        .unwrap();
    let error = Button::new(output, Active::Low).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Config);
    // Pins and modes the board's table rules out are refused at the claim.
    for (pin, mode) in [
        (0, PinMode::Input(Pull::Up)),
        (2, PinMode::Input(Pull::Down)),
        (2, PinMode::Pwm),
        (99, PinMode::Input(Pull::None)),
    ] {
        let error = session
            .plan_mut()
            .pin(PinRef::Number(pin), mode)
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Config, "{pin} {mode:?}");
    }

    let mut button = key(&mut session, Pull::Up, Active::Low);
    let error = button.read(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Closed);
    assert_eq!((error.part, error.pin), (Some("button"), Some(KEY)));
    button.open(&mut session).unwrap();
    button.close();
    assert_eq!(
        button.read(&mut session).unwrap_err().kind,
        ErrorKind::Closed
    );

    // Another board's handle.
    let (mut other, _, _) = rig();
    let error = button.open(&mut other).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Config);
    assert_eq!(other.link().counts.uploads, 0);

    // A cap too small for the read module: refused at open, not at read.
    for (bytes, fits) in [(18, false), (19, true)] {
        let (mut small, _, _) = rig_with(features(), UploadCap::from_board(bytes, 256));
        let mut button = key(&mut small, Pull::Up, Active::Low);
        match button.open(&mut small) {
            Ok(()) => {
                assert!(fits, "{bytes}");
                button.read(&mut small).unwrap();
            }
            Err(error) => {
                assert!(!fits, "{bytes}: {error}");
                assert_eq!(error.kind, ErrorKind::UnsupportedBoard);
                assert_eq!(small.link().counts.uploads, 0);
            }
        }
    }
}

#[test]
fn a_button_types_its_faults_and_recovers() {
    let (mut session, bus, _) = rig();
    let faults = FaultPlan::new().with(FaultRule::once(Selector::Any, 1, FaultKind::AddressNack));
    bus.borrow_mut().set_pin_faults(KEY.into(), faults).unwrap();
    let mut button = key(&mut session, Pull::Up, Active::Low);
    button.open(&mut session).unwrap();
    button.read(&mut session).unwrap();
    let error = button.read(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::BoardRefused);
    assert_eq!(error.step.as_deref(), Some("reading pin 2"));
    assert_eq!(bus.borrow().pin_took_effect(KEY.into(), 0), 1);
    button.read(&mut session).unwrap();

    session.link_mut().rewrite.push_back(Box::new(|mut reply| {
        reply.value = Value::U8(1);
        reply
    }));
    let error = button.read(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::MalformedReading);
    button.read(&mut session).unwrap();

    bus.borrow_mut().reset_board();
    let error = button.read(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::BoardReset);
    assert_eq!(
        button.read(&mut session).unwrap_err().kind,
        ErrorKind::Closed
    );
}

// ---------------------------------------------------------------- analog

fn analog(session: &mut Rig, reference_mv: Option<u16>) -> Analog {
    let grant = session
        .plan_mut()
        .pin(PinRef::Label("A0"), PinMode::Analog)
        .unwrap();
    Analog::new(grant, reference_mv).unwrap()
}

fn wired(bus: &Bus, shape: AnalogShape<'static>, faults: FaultPlan) {
    let source = AnalogSource::new(shape, SEED);
    bus.borrow_mut()
        .connect(WIPER.into(), Input::Analog(source), faults)
        .unwrap();
}

/// Worked by hand: `floor(code x reference / 65535)`.
#[test]
fn known_codes_give_known_millivolts() {
    let cases: [(u16, u16, i32); 8] = [
        (0, 3300, 0),
        (1, 3300, 0),
        (20, 3300, 1),
        (32_767, 3300, 1649),
        (32_768, 3300, 1650),
        (65_535, 3300, 3300),
        (65_534, 5500, 5499),
        (65_535, 1, 1),
    ];
    for (code, reference, millivolts) in cases {
        let (mut session, bus, _) = rig();
        wired(&bus, AnalogShape::Constant(code), FaultPlan::new());
        let mut input = analog(&mut session, Some(reference));
        input.open(&mut session).unwrap();
        let reading = input.read(&mut session).unwrap();
        assert_eq!(reading.value("sample"), Some(code.into()));
        assert_eq!(reading.value("voltage"), Some(millivolts), "{code}");
        let voltage = reading.channel("voltage").unwrap();
        assert_eq!((voltage.unit, voltage.scale), ("mV", 1));
        assert_eq!(reading.channel("sample").unwrap().unit, "raw");
        assert_eq!(reading.raw(), code.to_be_bytes());
    }
}

/// Over every reference and a spread of codes: the voltage is the floor of
/// the exact quotient, never above the reference, and samples come through
/// in order.
#[test]
fn every_reading_is_the_floor_of_its_code() {
    let (mut session, bus, _) = rig();
    wired(
        &bus,
        AnalogShape::Noise {
            mean: 32_768,
            spread: 32_767,
        },
        FaultPlan::new(),
    );
    let mut expected = AnalogSource::new(
        AnalogShape::Noise {
            mean: 32_768,
            spread: 32_767,
        },
        SEED,
    );
    let mut rng = Rng::new(SEED);
    let grant = session
        .plan_mut()
        .pin(PinRef::Number(WIPER), PinMode::Analog)
        .unwrap();
    let reference = 1 + rng.below(5500) as u16;
    let mut input = Analog::new(grant, Some(reference)).unwrap();
    input.open(&mut session).unwrap();
    expected.sample();
    for _ in 0..500 {
        let code = expected.sample();
        let reading = input.read(&mut session).unwrap();
        assert_eq!(reading.value("sample"), Some(code.into()));
        let exact = u64::from(code) * u64::from(reference) / 65_535;
        assert_eq!(reading.value("voltage"), Some(exact as i32));
        assert!(exact <= u64::from(reference));
    }
    assert_eq!(drive_of(&bus, WIPER), PinDrive::Undriven);
    assert!(session.link().modes.iter().all(|m| *m == RunMode::Release));
}

#[test]
fn the_reference_is_the_option_or_the_boards_table_and_never_a_guess() {
    for (option, table, expect) in [
        (Some(3300), None, Some(3300)),
        (None, Some(5000), Some(5000)),
        (Some(1100), Some(5000), Some(1100)),
        (None, None, None),
        (None, Some(0), None),
        (None, Some(5501), None),
    ] {
        let (bus, clock) = bench();
        let mut board = profile();
        board.adc_reference_mv = table;
        let mut session = Session::new(
            Link::new(bus, clock),
            Scripted(clock, Times::default()),
            ResourcePlan::new(board, features()),
            cap(),
        );
        let mut input = analog(&mut session, option);
        match input.open(&mut session) {
            Ok(()) => assert_eq!(input.reference_mv(), expect),
            Err(error) => {
                assert_eq!(expect, None, "{error}");
                assert_eq!(error.kind, ErrorKind::Config);
                assert_eq!(session.link().counts.uploads, 0);
            }
        }
    }
}

#[test]
fn an_analog_input_refuses_what_it_cannot_do_before_sending() {
    let (mut session, _, _) = rig();
    let grant = |session: &mut Rig, pin, mode| session.plan_mut().pin(PinRef::Number(pin), mode);
    for reference in [0, 5501] {
        let handle = grant(&mut rig().0, WIPER, PinMode::Analog).unwrap();
        let error = Analog::new(handle, Some(reference)).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Config);
    }
    let handle = grant(&mut session, KEY, PinMode::Output).unwrap();
    assert_eq!(
        Analog::new(handle, Some(3300)).unwrap_err().kind,
        ErrorKind::Config
    );
    // A pin with no ADC is refused at the claim.
    let error = grant(&mut session, LAMP, PinMode::Analog).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Config);
    let mut plan = ResourcePlan::new(profile(), FeatureSet::EMPTY.with(Feature::Gpio));
    let error = plan
        .pin(PinRef::Number(WIPER), PinMode::Analog)
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::UnsupportedBoard);

    let mut input = analog(&mut session, Some(3300));
    let error = input.read(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Closed);
    assert_eq!((error.part, error.pin), (Some("analog"), Some(WIPER)));
    input.open(&mut session).unwrap();
    input.close();
    assert_eq!(input.reference_mv(), None);
    assert_eq!(
        input.read(&mut session).unwrap_err().kind,
        ErrorKind::Closed
    );

    for (bytes, fits) in [(14, false), (15, true)] {
        let (mut small, _, _) = rig_with(features(), UploadCap::from_board(bytes, 256));
        let mut input = analog(&mut small, Some(3300));
        match input.open(&mut small) {
            Ok(()) => assert!(fits, "{bytes}"),
            Err(error) => {
                assert!(!fits, "{bytes}: {error}");
                assert_eq!(error.kind, ErrorKind::UnsupportedBoard);
                assert_eq!(small.link().counts.uploads, 0);
            }
        }
    }
}

#[test]
fn an_analog_input_types_its_faults_and_recovers() {
    let (mut session, bus, _) = rig();
    let faults = FaultPlan::new()
        .with(FaultRule::once(Selector::Any, 1, FaultKind::AddressNack))
        .with(FaultRule::once(
            Selector::Any,
            2,
            FaultKind::OutOfRange(Extreme::High),
        ));
    wired(&bus, AnalogShape::Constant(100), faults);
    let mut input = analog(&mut session, Some(3300));
    input.open(&mut session).unwrap();
    let error = input.read(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::BoardRefused);
    assert_eq!(error.step.as_deref(), Some("sampling pin 14"));
    // A railed converter is a reading, not an error: the code is what it is.
    let railed = input.read(&mut session).unwrap();
    assert_eq!(railed.value("voltage"), Some(3300));
    assert_eq!(input.read(&mut session).unwrap().value("sample"), Some(100));
    for rule in [0, 1] {
        assert_eq!(bus.borrow().pin_took_effect(WIPER.into(), rule), 1);
    }

    session.link_mut().rewrite.push_back(Box::new(|mut reply| {
        reply.value = Value::Bool(true);
        reply
    }));
    assert_eq!(
        input.read(&mut session).unwrap_err().kind,
        ErrorKind::MalformedReading
    );
    input.read(&mut session).unwrap();

    bus.borrow_mut().reset_board();
    assert_eq!(
        input.read(&mut session).unwrap_err().kind,
        ErrorKind::BoardReset
    );
    assert_eq!(
        input.read(&mut session).unwrap_err().kind,
        ErrorKind::Closed
    );
}

/// Sampling is a module like any other, so an open lamp forbids it.
#[test]
fn an_open_lamp_refuses_a_sample() {
    let (mut session, bus, _) = rig();
    let mut input = analog(&mut session, Some(3300));
    input.open(&mut session).unwrap();
    let mut led = lamp(&mut session, options(Active::High, true));
    led.open(&mut session).unwrap();
    let before = session.link().counts;
    assert_eq!(
        input.read(&mut session).unwrap_err().kind,
        ErrorKind::UnsupportedBoard
    );
    assert_eq!(
        input.open(&mut session).unwrap_err().kind,
        ErrorKind::UnsupportedBoard
    );
    assert_eq!(session.link().counts, before);
    assert_eq!(drive_of(&bus, LAMP), PinDrive::High);
}

// ---------------------------------------------------------------- led

#[test]
fn a_gpio_lamp_stays_as_told_after_its_module_halts_and_close_lets_go() {
    for active in [Active::High, Active::Low] {
        for safe_on in [false, true] {
            let (mut session, bus, _) = rig();
            let mut led = lamp(&mut session, options(active, safe_on));
            let high = |on: bool| level(on == (active == Active::High));

            let state = led.open(&mut session).unwrap();
            assert!(matches!(
                state,
                ActuatorState::Driven { value, age_ms: 0, .. } if value == safe_on
            ));
            assert_eq!(drive_of(&bus, LAMP), high(safe_on));
            assert_eq!(led.last_commanded(&session), Ok(safe_on));
            // No glitch: the first thing the pin ever did was the safe level.
            let first = bus.borrow_mut().pin_events().next().unwrap().change;
            assert_eq!(first, PinChange::Drive(high(safe_on)));

            for value in [true, false, false, true] {
                let state = led.set(&mut session, value).unwrap();
                assert!(matches!(state, ActuatorState::Driven { value: v, .. } if v == value));
                assert_eq!(drive_of(&bus, LAMP), high(value), "{active:?} {value}");
                assert!(matches!(
                    led.state(&mut session),
                    Ok(ActuatorState::Unknown { .. })
                ));
                assert_eq!(led.last_commanded(&session), Ok(value));
            }
            led.close(&mut session).unwrap();
            assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
            // It wrote "off" on the way out.
            let drives: Vec<PinDrive> = bus
                .borrow_mut()
                .pin_events()
                .filter_map(|e| match e.change {
                    PinChange::Drive(drive) => Some(drive),
                    PinChange::Release(_) => None,
                })
                .collect();
            assert_eq!(drives.last(), Some(&high(false)));
            assert_eq!(led.state(&mut session).unwrap_err().kind, ErrorKind::Closed);
            assert_eq!(
                led.last_commanded(&session).unwrap_err().kind,
                ErrorKind::Closed
            );
            led.close(&mut session).unwrap();
        }
    }
}

#[test]
fn the_same_value_again_is_one_run_and_a_new_value_passes_through_undriven() {
    let (mut session, bus, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    led.open(&mut session).unwrap();
    led.set(&mut session, true).unwrap();
    let before = session.link().counts;
    led.set(&mut session, true).unwrap();
    let after = session.link().counts;
    assert_eq!(
        (after.uploads, after.runs),
        (before.uploads, before.runs + 1)
    );
    let seen = bus.borrow_mut().pin_events().count();
    led.set(&mut session, false).unwrap();
    let changes: Vec<PinChange> = bus
        .borrow_mut()
        .pin_events()
        .skip(seen)
        .map(|e| e.change)
        .collect();
    assert!(matches!(
        changes.as_slice(),
        [PinChange::Release(_), PinChange::Drive(PinDrive::Low)]
    ));
    assert!(session.link().modes.iter().all(|m| *m == RunMode::Keep));
}

#[test]
fn a_pwm_lamp_drives_the_stated_duty() {
    for (active, permille, on, off) in [
        (Active::High, 1000, 65_535, 0),
        (Active::High, 500, 32_767, 0),
        (Active::Low, 500, 32_768, 65_535),
        (Active::Low, 1000, 0, 65_535),
        (Active::High, 4, 262, 0),
    ] {
        let (mut session, bus, _) = rig();
        let mut led = lamp(
            &mut session,
            LedOptions {
                brightness_permille: Some(permille),
                ..options(active, false)
            },
        );
        led.open(&mut session).unwrap();
        assert_eq!(drive_of(&bus, DIMMER), PinDrive::Pwm(off));
        led.set(&mut session, true).unwrap();
        assert_eq!(drive_of(&bus, DIMMER), PinDrive::Pwm(on), "{permille}");
        led.set(&mut session, false).unwrap();
        assert_eq!(drive_of(&bus, DIMMER), PinDrive::Pwm(off));
        led.close(&mut session).unwrap();
        assert_eq!(drive_of(&bus, DIMMER), PinDrive::Undriven);
    }
}

#[test]
fn options_that_do_not_fit_are_refused_before_anything_is_sent() {
    let (mut session, _, _) = rig();
    let claim = |session: &mut Rig, mode| {
        session
            .plan_mut()
            .pin(PinRef::Number(DIMMER), mode)
            .unwrap()
    };
    let bright = |b| LedOptions {
        brightness_permille: b,
        ..options(Active::High, false)
    };
    for (mode, opts) in [
        (PinMode::Pwm, bright(None)),
        (PinMode::Pwm, bright(Some(0))),
        (PinMode::Pwm, bright(Some(1001))),
        (PinMode::Output, bright(Some(10))),
        (PinMode::Analog, bright(None)),
        (PinMode::Input(Pull::Up), bright(None)),
        (
            PinMode::Output,
            LedOptions {
                load: Load::Power,
                ..options(Active::High, true)
            },
        ),
    ] {
        if mode == PinMode::Analog {
            continue; // D3 has no ADC: the claim itself is refused.
        }
        let grant = claim(&mut rig().0, mode);
        let error = Led::new(grant, opts).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Config, "{mode:?} {opts:?}");
    }

    // 3 per mille of 65,535 is 196: no step of an 8-bit timer.
    let grant = claim(&mut session, PinMode::Pwm);
    let mut led = Led::new(grant, bright(Some(3))).unwrap();
    let error = led.open(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Config);
    assert_eq!(session.link().counts.uploads, 0);

    // A table that gives no resolution.
    let (bus, clock) = bench();
    let mut silent = profile();
    silent.pwm_bits = 0;
    let mut session = Session::new(
        Link::new(bus, clock),
        Scripted(clock, Times::default()),
        ResourcePlan::new(silent, features()),
        cap(),
    );
    let grant = claim(&mut session, PinMode::Pwm);
    let mut led = Led::new(grant, bright(Some(500))).unwrap();
    let error = led.open(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::UnsupportedBoard);
    assert_eq!(session.link().counts.uploads, 0);

    // A cap one byte short of the drive module.
    for (bytes, fits) in [(18, false), (19, true)] {
        let (mut small, _, _) = rig_with(features(), UploadCap::from_board(bytes, 256));
        let mut led = lamp(&mut small, options(Active::High, false));
        match led.open(&mut small) {
            Ok(_) => assert!(fits, "{bytes}"),
            Err(error) => {
                assert!(!fits, "{bytes}: {error}");
                assert_eq!(error.kind, ErrorKind::UnsupportedBoard);
                assert_eq!(small.link().counts.uploads, 0);
            }
        }
    }

    // A board without the feature refuses the claim.
    let mut plan = ResourcePlan::new(profile(), FeatureSet::EMPTY.with(Feature::Gpio));
    let error = plan.pin(PinRef::Number(DIMMER), PinMode::Pwm).unwrap_err();
    assert_eq!(error.kind, ErrorKind::UnsupportedBoard);
}

#[test]
fn a_power_load_needs_both_a_link_loss_release_and_a_qualified_port() {
    for (release, latch) in [(false, false), (false, true), (true, false), (true, true)] {
        let (bus, clock) = bench();
        let mut board = profile();
        board.latch_before_direction = latch;
        let mut features = features();
        if release {
            features = features.with(Feature::LinkLossRelease);
        }
        let mut session = Session::new(
            Link::new(bus.clone(), clock),
            Scripted(clock, Times::default()),
            ResourcePlan::new(board, features),
            cap(),
        );
        let opts = LedOptions {
            load: Load::Power,
            ..options(Active::High, false)
        };
        let mut led = lamp(&mut session, opts);
        match led.open(&mut session) {
            Ok(_) => assert!(release && latch),
            Err(error) => {
                assert!(!(release && latch), "{error}");
                assert_eq!(error.kind, ErrorKind::Config);
                assert_eq!(session.link().counts.uploads, 0);
                assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
            }
        }
    }
}

#[test]
fn while_a_lamp_is_open_nothing_else_runs_and_it_stays_lit() {
    let (mut session, bus, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    let mut button = key(&mut session, Pull::Up, Active::Low);
    button.open(&mut session).unwrap();
    let mut other = lamp_on(&mut session, DIMMER);
    let device = session.plan_mut().i2c_device(1, 0x40).unwrap();
    led.open(&mut session).unwrap();
    led.set(&mut session, true).unwrap();

    let before = session.link().counts;
    let refused = |error: DeviceError| {
        assert_eq!(error.kind, ErrorKind::UnsupportedBoard, "{error}");
    };
    refused(button.read(&mut session).unwrap_err());
    refused(button.open(&mut session).unwrap_err());
    refused(other.open(&mut session).unwrap_err());
    let ask = BusTransaction::new().read(&[0], 1).unwrap();
    refused(session.transact(&device, &ask).unwrap_err());
    assert_eq!(session.link().counts, before);
    assert_eq!(drive_of(&bus, LAMP), PinDrive::High);

    // Still so after a refused run has left the session wanting a reset:
    // that reset would put the lamp out.
    let faults = FaultPlan::new().with(FaultRule::once(Selector::Any, 0, FaultKind::AddressNack));
    bus.borrow_mut()
        .set_pin_faults(LAMP.into(), faults)
        .unwrap();
    led.set(&mut session, false).unwrap_err();
    let before = session.link().counts;
    refused(button.open(&mut session).unwrap_err());
    assert_eq!(session.link().counts, before);

    led.close(&mut session).unwrap();
    button.open(&mut session).unwrap();
    other.open(&mut session).unwrap();
}

fn lamp_on(session: &mut Rig, pin: u8) -> Led {
    let grant = session
        .plan_mut()
        .pin(PinRef::Number(pin), PinMode::Output)
        .unwrap();
    Led::new(grant, options(Active::High, false)).unwrap()
}

#[test]
fn a_fault_means_not_driven_and_a_failed_reset_means_unknown() {
    let (mut session, bus, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    led.open(&mut session).unwrap();
    led.set(&mut session, true).unwrap();

    // The pin refuses the write: the board faults and releases everything.
    let faults = FaultPlan::new().with(FaultRule::once(Selector::Any, 0, FaultKind::AddressNack));
    bus.borrow_mut()
        .set_pin_faults(LAMP.into(), faults)
        .unwrap();
    let error = led.set(&mut session, true).unwrap_err();
    assert_eq!(error.kind, ErrorKind::BoardRefused);
    assert_eq!(error.step.as_deref(), Some("writing pin 13"));
    assert_eq!((error.pin, error.operation), (Some(LAMP), Some("set")));
    assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
    let state = led.state(&mut session).unwrap();
    assert!(
        matches!(state, ActuatorState::NotDriven { .. }),
        "{state:?}"
    );
    assert_eq!(led.last_commanded(&session), Ok(true));
    // And it can be driven again.
    led.set(&mut session, true).unwrap();
    assert_eq!(drive_of(&bus, LAMP), PinDrive::High);

    // A board fault whose reset fails: nothing is claimed about the pin.
    let link = session.link_mut();
    link.fail.push_back((Call::Run, board(0x0400)));
    link.fail.push_back((Call::Reset, board(0x0400)));
    let error = led.set(&mut session, false).unwrap_err();
    assert_eq!(error.kind, ErrorKind::BoardFault);
    assert_eq!(error.reset, Some(ResetOutcome::Failed));
    assert!(matches!(
        led.state(&mut session),
        Ok(ActuatorState::Unknown { .. })
    ));
    assert_eq!(
        led.set(&mut session, false).unwrap_err().kind,
        ErrorKind::BoardUnsafe
    );
    assert_eq!(
        led.close(&mut session).unwrap_err().kind,
        ErrorKind::BoardUnsafe
    );
    assert!(matches!(
        led.state(&mut session),
        Ok(ActuatorState::Unknown { .. })
    ));
    assert_eq!(
        led.open(&mut session).unwrap_err().kind,
        ErrorKind::BoardUnsafe
    );
}

/// An error answer releases nothing by itself: the board may have refused
/// before touching anything. `not_driven` waits for a reset that succeeds.
#[test]
fn a_refused_cached_run_is_not_driven_only_because_a_reset_was_sent() {
    for reset_fails in [false, true] {
        let (mut session, bus, _) = rig();
        let mut led = lamp(&mut session, options(Active::High, false));
        led.open(&mut session).unwrap();
        led.set(&mut session, true).unwrap();
        let injected = session.link().injected.clone();
        injected
            .borrow_mut()
            .fail
            .push_back((Call::Run, board(0x0200)));
        if reset_fails {
            injected
                .borrow_mut()
                .fail
                .push_back((Call::Reset, board(0x0400)));
        }
        let before = session.link().counts;
        let error = led.set(&mut session, true).unwrap_err();
        assert_eq!(error.kind, ErrorKind::BoardRefused);
        let after = session.link().counts;
        assert_eq!(after.uploads, before.uploads, "the run was cached");
        assert_eq!(after.resets, before.resets + 1);
        let state = led.state(&mut session).unwrap();
        if reset_fails {
            assert!(matches!(state, ActuatorState::Unknown { .. }), "{state:?}");
            assert_eq!(drive_of(&bus, LAMP), PinDrive::High);
        } else {
            assert!(
                matches!(state, ActuatorState::NotDriven { .. }),
                "{state:?}"
            );
            assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
        }
    }
}

/// A report that the run spent its budget is the board saying it let go: no
/// reset is needed before saying so.
#[test]
fn a_run_report_of_a_spent_budget_is_not_driven() {
    let (mut session, bus, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    led.open(&mut session).unwrap();
    led.set(&mut session, true).unwrap();
    session.link().injected.borrow_mut().budget_exceeded = true;
    let before = session.link().counts;
    let error = led.set(&mut session, true).unwrap_err();
    assert_eq!(
        (error.kind, error.board_code),
        (ErrorKind::BoardRefused, None)
    );
    assert_eq!(session.link().counts.resets, before.resets);
    assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
    assert!(matches!(
        led.state(&mut session),
        Ok(ActuatorState::NotDriven { .. })
    ));

    // And it is withdrawn if a later fault cannot be reset.
    let injected = session.link().injected.clone();
    injected
        .borrow_mut()
        .fail
        .extend([(Call::Run, board(0x0400)), (Call::Reset, board(0x0400))]);
    led.set(&mut session, true).unwrap_err();
    assert!(matches!(
        led.state(&mut session),
        Ok(ActuatorState::Unknown { .. })
    ));
}

/// Closed means closed: if the board can still be told, the pin is let go.
#[test]
fn a_failed_close_still_lets_go_of_the_pin() {
    for (call, code) in [
        (Call::Upload, 0x0006),
        (Call::Run, 0x0006),
        (Call::Run, 0x0200),
        (Call::Run, 0x0400),
        (Call::Upload, 0x0100),
    ] {
        let (mut session, bus, _) = rig();
        let mut led = lamp(&mut session, options(Active::High, false));
        led.open(&mut session).unwrap();
        led.set(&mut session, true).unwrap();
        session
            .link()
            .injected
            .borrow_mut()
            .fail
            .push_back((call, board(code)));
        let before = session.link().counts.resets;
        led.close(&mut session).unwrap_err();
        assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven, "{code:#06x}");
        assert_eq!(session.link().counts.resets, before + 1, "{code:#06x}");
        assert!(matches!(
            led.state(&mut session),
            Ok(ActuatorState::Unknown { .. })
        ));
        // The retry is open, then close.
        led.open(&mut session).unwrap();
        led.close(&mut session).unwrap();
    }
}

/// Two boards, the same pin number on each. A lamp handed the other board's
/// session changes nothing on either, and each board's hold stands.
#[test]
fn a_lamp_given_another_boards_session_changes_nothing() {
    let (mut here, bus_here, _) = rig();
    let (mut there, bus_there, _) = rig();
    let mut mine = lamp(&mut here, options(Active::High, false));
    let mut theirs = lamp(&mut there, options(Active::High, false));
    mine.open(&mut here).unwrap();
    mine.set(&mut here, true).unwrap();
    theirs.open(&mut there).unwrap();
    theirs.set(&mut there, true).unwrap();

    refused_by_both(&mut mine, &mut there);
    for session in [&mut here, &mut there] {
        let device = session.plan_mut().i2c_device(1, 0x40).unwrap();
        let ask = BusTransaction::new().read(&[0], 1).unwrap();
        let error = session.transact(&device, &ask).unwrap_err();
        assert_eq!(error.kind, ErrorKind::UnsupportedBoard, "still held");
    }
    assert_eq!(drive_of(&bus_here, LAMP), PinDrive::High);
    assert_eq!(drive_of(&bus_there, LAMP), PinDrive::High);
    mine.set(&mut here, false).unwrap();
    mine.close(&mut here).unwrap();
    theirs.close(&mut there).unwrap();
}

/// The same when the plan is replaced under an open lamp: its handle is no
/// longer this session's, the hold stands, and `release_all` is the way out.
#[test]
fn a_replaced_plan_leaves_the_hold_until_release_all() {
    let (mut session, bus, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    led.open(&mut session).unwrap();
    led.set(&mut session, true).unwrap();
    *session.plan_mut() = ResourcePlan::new(profile(), features());
    refused_by_both(&mut led, &mut session);
    let mut button = key(&mut session, Pull::Up, Active::Low);
    assert_eq!(
        button.open(&mut session).unwrap_err().kind,
        ErrorKind::UnsupportedBoard
    );
    assert_eq!(drive_of(&bus, LAMP), PinDrive::High);
    session.release_all().unwrap();
    assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
    button.open(&mut session).unwrap();
}

/// The other session may have counted a release of its own; that says
/// nothing about this lamp, and must not turn a foreign close into `Ok`.
#[test]
fn a_foreign_session_that_released_everything_still_refuses_close() {
    let (mut here, bus, _) = rig();
    let (mut there, _, _) = rig();
    let mut led = lamp(&mut here, options(Active::High, false));
    led.open(&mut here).unwrap();
    there.release_all().unwrap();
    refused_by_both(&mut led, &mut there);
    led.set(&mut here, true).unwrap();
    assert_eq!(drive_of(&bus, LAMP), PinDrive::High);
}

/// A session that has ended can be told nothing: closing a lamp on it sends
/// no `RESET_VM`.
#[test]
fn a_close_on_an_ended_session_sends_no_reset() {
    let (mut session, _, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    led.open(&mut session).unwrap();
    session
        .link()
        .injected
        .borrow_mut()
        .fail
        .push_back((Call::Run, LinkFailure::Transport));
    led.set(&mut session, true).unwrap_err();
    let before = session.link().counts;
    assert_eq!(led.close(&mut session).unwrap_err().kind, ErrorKind::Closed);
    assert_eq!(session.link().counts.resets, before.resets);
}

/// The reset sent for an error answer is the reset the refusal owed: the next
/// operation does not send another.
#[test]
fn the_operation_after_an_error_answer_sends_no_second_reset() {
    let (mut session, _, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    led.open(&mut session).unwrap();
    session
        .link()
        .injected
        .borrow_mut()
        .fail
        .push_back((Call::Run, board(0x0200)));
    let before = session.link().counts;
    led.set(&mut session, true).unwrap_err();
    led.set(&mut session, true).unwrap();
    assert_eq!(session.link().counts.resets, before.resets + 1);
}

/// `confirmed_ms` is when the pin's state was last learned. `busy`, and an
/// error answer whose reset fails, teach nothing: the time stays and the age
/// grows. A later release does move it.
#[test]
fn an_answer_that_says_nothing_of_the_pin_leaves_confirmed_ms() {
    for failures in [
        vec![(Call::Run, board(0x0006))],
        vec![(Call::Run, board(0x0200)), (Call::Reset, board(0x0400))],
    ] {
        let (mut session, _, times) = rig();
        let mut led = lamp(&mut session, options(Active::High, false));
        times.borrow_mut().extend([6_000, 6_000]);
        led.open(&mut session).unwrap();
        session.link().injected.borrow_mut().fail.extend(failures);
        times.borrow_mut().push_back(8_000);
        led.set(&mut session, true).unwrap_err();
        // Whatever the failed call did not read, this state does not use.
        times.borrow_mut().clear();
        times.borrow_mut().push_back(9_000);
        assert_eq!(
            led.state(&mut session).unwrap(),
            ActuatorState::Unknown {
                confirmed_ms: 6_000,
                age_ms: 3_000
            }
        );
    }

    let (mut session, _, times) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    times.borrow_mut().extend([6_000, 6_000]);
    led.open(&mut session).unwrap();
    session
        .link()
        .injected
        .borrow_mut()
        .fail
        .push_back((Call::Run, board(0x0200)));
    times.borrow_mut().extend([8_000, 8_000]);
    led.set(&mut session, true).unwrap_err();
    times.borrow_mut().clear();
    times.borrow_mut().push_back(9_000);
    assert_eq!(
        led.state(&mut session).unwrap(),
        ActuatorState::NotDriven {
            confirmed_ms: 8_000,
            age_ms: 1_000
        }
    );
}

/// A second lamp is refused while the first holds the session, and the
/// refusal must not cost the first its pin.
#[test]
fn a_second_lamp_refused_leaves_the_first_lit() {
    let (mut session, bus, _) = rig();
    let mut first = lamp(&mut session, options(Active::High, false));
    let mut second = lamp_on(&mut session, DIMMER);
    first.open(&mut session).unwrap();
    first.set(&mut session, true).unwrap();
    let before = session.link().counts;
    let error = second.open(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::UnsupportedBoard);
    assert_eq!(session.link().counts, before, "nothing is sent");
    assert_eq!(drive_of(&bus, LAMP), PinDrive::High);
    assert_eq!(
        second.state(&mut session).unwrap_err().kind,
        ErrorKind::Closed
    );
    first.set(&mut session, true).unwrap();
    first.close(&mut session).unwrap();
    second.open(&mut session).unwrap();
}

/// Every operation of a lamp on a session that did not issue its pin.
fn refused_by_both(led: &mut Led, session: &mut Rig) {
    let before = session.link().counts;
    for error in [
        led.close(session).unwrap_err(),
        led.open(session).unwrap_err(),
        led.set(session, false).unwrap_err(),
        led.state(session).unwrap_err(),
        led.last_commanded(session).unwrap_err(),
    ] {
        assert_eq!(error.kind, ErrorKind::Config, "{error}");
    }
    assert_eq!(session.link().counts, before);
}

#[test]
fn release_all_frees_a_session_whose_lamp_is_lost() {
    let (mut session, bus, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    led.open(&mut session).unwrap();
    led.set(&mut session, true).unwrap();
    drop(led);
    let device = session.plan_mut().i2c_device(1, 0x40).unwrap();
    let ask = BusTransaction::new().write(&[0]).unwrap();
    assert!(session.transact(&device, &ask).is_err());
    session.release_all().unwrap();
    assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
    let mut button = key(&mut session, Pull::Up, Active::Low);
    button.open(&mut session).unwrap();
}

#[test]
fn after_release_all_a_lamp_is_no_longer_open_and_unknown() {
    let (mut session, bus, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    led.open(&mut session).unwrap();
    led.set(&mut session, true).unwrap();
    session.release_all().unwrap();
    assert!(matches!(
        led.state(&mut session),
        Ok(ActuatorState::Unknown { .. })
    ));
    assert_eq!(
        led.last_commanded(&session).unwrap_err().kind,
        ErrorKind::Closed
    );
    assert_eq!(
        led.set(&mut session, true).unwrap_err().kind,
        ErrorKind::Closed
    );
    assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
    let before = session.link().counts;
    led.close(&mut session).unwrap();
    assert_eq!(session.link().counts, before);
    // Another lamp's hold is not this one's to give up.
    let mut other = lamp_on(&mut session, DIMMER);
    other.open(&mut session).unwrap();
    led.close(&mut session).unwrap();
    assert_eq!(
        led.open(&mut session).unwrap_err().kind,
        ErrorKind::UnsupportedBoard
    );
    other.close(&mut session).unwrap();
    led.open(&mut session).unwrap();
}

#[test]
fn release_all_says_when_it_cannot() {
    let (mut session, _, _) = rig();
    session
        .link()
        .injected
        .borrow_mut()
        .fail
        .push_back((Call::Reset, LinkFailure::Transport));
    let error = session.release_all().unwrap_err();
    assert_eq!(error.kind, ErrorKind::BoardUnsafe);
    assert_eq!(error.operation, Some("release_all"));
    assert_eq!(
        session.release_all().unwrap_err().kind,
        ErrorKind::BoardUnsafe
    );

    let (mut session, _, _) = rig();
    let device = session.plan_mut().i2c_device(1, 0x40).unwrap();
    let ask = BusTransaction::new().write(&[0]).unwrap();
    session
        .link_mut()
        .fail
        .push_back((Call::Upload, LinkFailure::Transport));
    session.transact(&device, &ask).unwrap_err();
    let before = session.link().counts;
    assert_eq!(session.release_all().unwrap_err().kind, ErrorKind::Closed);
    assert_eq!(session.link().counts, before);
}

/// Bus transactions are held to their list like every other operation.
#[test]
fn every_kind_a_transaction_lists_is_raised_and_no_other() {
    let api = api();
    let strings = |value: &Json| -> BTreeSet<String> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap().into())
            .collect()
    };
    let exchange = strings(&api["errors"]["exchange_raises"]);
    let listed = strings(&api["bus"]["transaction"]["raises"]);
    let read = BusTransaction::new().read(&[0], 1).unwrap();
    let poll = BusTransaction::new().poll(0, 1, 1, 1).unwrap();
    let mut raised = BTreeSet::new();
    let mut note = |result: Result<Vec<u8>, DeviceError>| {
        if let Err(error) = result {
            assert_eq!(error.operation, Some("transact"), "{error}");
            let kind = error.kind.name().to_string();
            if !exchange.contains(&kind) {
                raised.insert(kind);
            }
        }
    };
    let fresh = |bytes| {
        let (mut session, bus, _) = rig_with(features(), UploadCap::from_board(bytes, 256));
        bus.borrow_mut()
            .attach(
                1,
                0x40,
                Part::Scripted(ScriptedPart::Registers(RegisterMap::new())),
                FaultPlan::new(),
            )
            .unwrap();
        let device = session.plan_mut().i2c_device(1, 0x40).unwrap();
        (session, device)
    };
    for tx in [&read, &poll] {
        for what in troubles() {
            let (mut session, device) = fresh(256);
            trouble(&mut session, &Times::default(), what);
            note(session.transact(&device, tx));
            // The session may have ended: ask again.
            note(session.transact(&device, tx));
        }
        let (mut session, device) = fresh(16);
        note(session.transact(&device, tx));
        let (mut session, device) = fresh(256);
        note(session.transact(&device, tx));
        // A handle of another board.
        let (mut other, _) = fresh(256);
        note(other.transact(&device, tx));
        note(session.transact(&device, tx));
    }
    assert_eq!(raised, listed);
}

fn board(code: u16) -> LinkFailure {
    LinkFailure::Board { code, offset: None }
}

#[test]
fn a_lost_link_leaves_the_pin_driven_and_says_only_closed() {
    let (mut session, bus, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    led.open(&mut session).unwrap();
    led.set(&mut session, true).unwrap();
    session
        .link_mut()
        .fail
        .push_back((Call::Upload, LinkFailure::Transport));
    assert_eq!(
        led.set(&mut session, false).unwrap_err().kind,
        ErrorKind::Link
    );
    // Nothing in V1 releases it: this is why a power load is refused.
    assert_eq!(drive_of(&bus, LAMP), PinDrive::High);
    assert_eq!(led.state(&mut session).unwrap_err().kind, ErrorKind::Closed);
    assert_eq!(
        led.last_commanded(&session).unwrap_err().kind,
        ErrorKind::Closed
    );
    let error = led.close(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Closed);
    assert!(matches!(
        led.state(&mut session),
        Ok(ActuatorState::Unknown { .. })
    ));
    led.close(&mut session).unwrap();
}

#[test]
fn dropping_the_lamp_and_the_session_releases_nothing() {
    let (mut session, bus, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    led.open(&mut session).unwrap();
    led.set(&mut session, true).unwrap();
    drop(led);
    drop(session);
    assert_eq!(drive_of(&bus, LAMP), PinDrive::High);
}

#[test]
fn a_board_reset_puts_the_lamp_out_and_ends_the_session() {
    let (mut session, bus, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, true));
    led.open(&mut session).unwrap();
    bus.borrow_mut().reset_board();
    assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
    assert_eq!(
        led.set(&mut session, true).unwrap_err().kind,
        ErrorKind::BoardReset
    );
    assert_eq!(led.state(&mut session).unwrap_err().kind, ErrorKind::Closed);
}

#[test]
fn an_open_that_cannot_be_believed_leaves_nothing_lit() {
    // The answer is of the wrong type.
    let (mut session, bus, _) = rig();
    let mut led = lamp(&mut session, options(Active::High, true));
    session.link_mut().rewrite.push_back(Box::new(|mut reply| {
        reply.value = Value::U8(0);
        reply
    }));
    let error = led.open(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::MalformedReading);
    assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
    assert_eq!(led.state(&mut session).unwrap_err().kind, ErrorKind::Closed);
    led.open(&mut session).unwrap();
    assert_eq!(
        led.open(&mut session).unwrap_err().kind,
        ErrorKind::Config,
        "already open"
    );
    assert_eq!(drive_of(&bus, LAMP), PinDrive::High);

    // The clock goes wrong after the board has lit the lamp.
    let (mut session, bus, times) = rig();
    let mut led = lamp(&mut session, options(Active::High, true));
    times.borrow_mut().extend([5_000, -1]);
    let error = led.open(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Config);
    assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
    // The session is not reserved for a lamp that never opened.
    let mut button = key(&mut session, Pull::Up, Active::Low);
    button.open(&mut session).unwrap();
}

#[test]
fn a_bad_clock_is_config_and_a_set_the_board_did_is_remembered() {
    let (mut session, bus, times) = rig();
    let mut led = lamp(&mut session, options(Active::High, false));
    led.open(&mut session).unwrap();
    let before = session.link().counts;
    times.borrow_mut().push_back(-1);
    assert_eq!(
        led.set(&mut session, true).unwrap_err().kind,
        ErrorKind::Config
    );
    assert_eq!(session.link().counts, before);
    times.borrow_mut().extend([20_000, -1]);
    assert_eq!(
        led.set(&mut session, true).unwrap_err().kind,
        ErrorKind::Config
    );
    assert_eq!(drive_of(&bus, LAMP), PinDrive::High);
    assert_eq!(led.last_commanded(&session), Ok(true));
    times.borrow_mut().push_back(-1);
    assert_eq!(led.state(&mut session).unwrap_err().kind, ErrorKind::Config);
    // A bad clock never stops a close.
    times.borrow_mut().extend([-1, -1, -1]);
    led.close(&mut session).unwrap();
    assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
}

#[test]
fn a_close_that_fails_is_closed_all_the_same_and_unknown() {
    for failure in [LinkFailure::Transport, board(0x0400), board(0x0006)] {
        let (mut session, _, _) = rig();
        let mut led = lamp(&mut session, options(Active::High, false));
        led.open(&mut session).unwrap();
        led.set(&mut session, true).unwrap();
        session.link_mut().fail.push_back((Call::Upload, failure));
        led.close(&mut session).unwrap_err();
        assert!(matches!(
            led.state(&mut session),
            Ok(ActuatorState::Unknown { .. })
        ));
        assert_eq!(
            led.set(&mut session, true).unwrap_err().kind,
            ErrorKind::Closed
        );
        led.close(&mut session).unwrap();
    }
}

/// Whatever happens: `driven(v)` returned means the pin is at `v`,
/// `not_driven` means it is undriven, and a successful close lets go.
#[test]
fn the_library_never_says_something_untrue_about_the_pin() {
    let mut rng = Rng::new(SEED);
    let mut seen = [0u32; 4];
    for _ in 0..600 {
        let (mut session, bus, _) = rig();
        let active = if rng.below(2) == 0 {
            Active::High
        } else {
            Active::Low
        };
        let on = |value: bool| level(value == (active == Active::High));
        let mut led = lamp(&mut session, options(active, rng.below(2) == 0));
        // Not `link_mut`, which would forget the module the board holds.
        let injected = session.link().injected.clone();
        for _ in 0..30 {
            if rng.below(6) == 0 {
                let call = [Call::Upload, Call::Run, Call::Reset][rng.below(3) as usize];
                let failure = [
                    LinkFailure::Transport,
                    board(0x0200),
                    board(0x0400),
                    board(0x0006),
                    board(0x0007),
                ][rng.below(5) as usize];
                injected.borrow_mut().fail.push_back((call, failure));
            }
            match rng.below(24) {
                0 => injected.borrow_mut().wrong_value = true,
                1 => injected.borrow_mut().budget_exceeded = true,
                _ => {}
            }
            let value = rng.below(2) == 0;
            let outcome = match rng.below(9) {
                0 => led.open(&mut session).map(Some),
                1 => {
                    let open = led.last_commanded(&session).is_ok();
                    let reset_may_fail = injected
                        .borrow()
                        .fail
                        .iter()
                        .any(|(call, _)| *call == Call::Reset);
                    let closed = led.close(&mut session);
                    // Closed, or failed in a way that leaves the session
                    // able to speak: either way the pin was let go.
                    let lets_go = match &closed {
                        Ok(()) => true,
                        Err(e) => matches!(
                            e.kind,
                            ErrorKind::Busy | ErrorKind::BoardRefused | ErrorKind::MalformedReading
                        ),
                    };
                    if open && lets_go && !reset_may_fail {
                        assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
                    }
                    closed.map(|()| None)
                }
                2 => session.release_all().map(|()| {
                    assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
                    None
                }),
                _ => led.set(&mut session, value).map(Some),
            };
            if let Ok(Some(ActuatorState::Driven { value, .. })) = outcome {
                assert_eq!(drive_of(&bus, LAMP), on(value));
                seen[0] += 1;
            }
            match led.state(&mut session) {
                Ok(ActuatorState::NotDriven { .. }) => {
                    assert_eq!(drive_of(&bus, LAMP), PinDrive::Undriven);
                    seen[1] += 1;
                }
                Ok(ActuatorState::Unknown { .. }) => seen[2] += 1,
                Ok(state) => panic!("a later read is never driven: {state:?}"),
                Err(_) => seen[3] += 1,
            }
        }
    }
    assert!(seen.iter().all(|&n| n > 20), "{seen:?}");
}

// ---------------------------------------------------------------- contract

fn api() -> Json {
    serde_json::from_str(include_str!(
        "../../../../fixtures/board-vm/devices/api.json"
    ))
    .unwrap()
}

/// What api.json lists for one operation, without the exchange set.
fn listed(api: &Json, part: &str, operation: &str) -> BTreeSet<String> {
    let devices = api["devices"].as_array().unwrap();
    let device = devices.iter().find(|d| d["name"] == part).unwrap();
    let methods = device["methods"].as_array().unwrap();
    let method = methods.iter().find(|m| m["name"] == operation).unwrap();
    let raises = method["raises"].as_array().unwrap();
    raises.iter().map(|k| k.as_str().unwrap().into()).collect()
}

/// Every way a test can make an operation fail.
#[derive(Debug, Clone, Copy)]
enum Trouble {
    WrongValue,
    Refused,
    BadClock,
    Link(Call, LinkFailure),
}

fn troubles() -> Vec<Trouble> {
    let mut all = vec![
        Trouble::WrongValue,
        Trouble::BadClock,
        Trouble::Refused,
        Trouble::Link(Call::Upload, LinkFailure::Transport),
        Trouble::Link(Call::Run, LinkFailure::Transport),
    ];
    for code in [0x0006, 0x0007, 0x0100, 0x0200, 0x0400] {
        for call in [Call::Upload, Call::Run] {
            all.push(Trouble::Link(call, board(code)));
        }
    }
    all
}

fn trouble(session: &mut Rig, times: &Times, trouble: Trouble) {
    match trouble {
        Trouble::WrongValue => session.link_mut().rewrite.push_back(Box::new(|mut reply| {
            reply.value = Value::Other;
            reply
        })),
        Trouble::Refused => session.link_mut().rewrite.push_back(Box::new(|mut reply| {
            reply.status = board_vm_drivers::session::RunStatus::Faulted;
            reply
        })),
        Trouble::BadClock => times.borrow_mut().push_back(-1),
        Trouble::Link(call, failure) => session.link_mut().fail.push_back((call, failure)),
    }
}

/// The kinds each operation really raises, held against api.json both ways.
#[test]
fn every_listed_kind_is_raised_and_no_other() {
    let api = api();
    let exchange: BTreeSet<String> = api["errors"]["exchange_raises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap().into())
        .collect();
    for (part, operation) in [
        ("button", "open"),
        ("button", "read"),
        ("analog", "open"),
        ("analog", "read"),
        ("led", "open"),
        ("led", "set"),
        ("led", "close"),
    ] {
        let mut raised = BTreeSet::new();
        // The operation handed another board's session.
        {
            let (mut session, _, _) = rig();
            let (mut other, _, _) = rig();
            let mut led = lamp(&mut session, options(Active::High, false));
            let mut button = key(&mut session, Pull::Up, Active::Low);
            let mut input = analog(&mut session, Some(3300));
            match (part, operation) {
                ("button", "read") => button.open(&mut session).unwrap(),
                ("analog", "read") => input.open(&mut session).unwrap(),
                ("led", "set" | "close") => {
                    led.open(&mut session).unwrap();
                }
                _ => {}
            }
            let result = match (part, operation) {
                ("button", "open") => button.open(&mut other).err(),
                ("button", "read") => button.read(&mut other).err(),
                ("analog", "open") => input.open(&mut other).err(),
                ("analog", "read") => input.read(&mut other).err(),
                ("led", "open") => led.open(&mut other).err(),
                ("led", "set") => led.set(&mut other, true).err(),
                _ => led.close(&mut other).err(),
            };
            let error = result.expect("another board's handle");
            assert_eq!(error.kind, ErrorKind::Config, "{part} {operation}");
            raised.insert(error.kind.name().to_string());
        }
        for what in troubles() {
            // A session that ended before the operation, and one that is
            // whole when it starts.
            for ended in [false, true] {
                let (mut session, _, times) = rig();
                let mut led = lamp(&mut session, options(Active::High, false));
                let mut button = key(&mut session, Pull::Up, Active::Low);
                let mut input = analog(&mut session, Some(3300));
                match (part, operation) {
                    ("button", "read") => button.open(&mut session).unwrap(),
                    ("analog", "read") => input.open(&mut session).unwrap(),
                    ("led", "set" | "close") => {
                        led.open(&mut session).unwrap();
                    }
                    _ => {}
                }
                if ended {
                    end_session(&mut session, &mut led);
                }
                trouble(&mut session, &times, what);
                let result = match (part, operation) {
                    ("button", "open") => button.open(&mut session).err(),
                    ("button", "read") => button.read(&mut session).err(),
                    ("analog", "open") => input.open(&mut session).err(),
                    ("analog", "read") => input.read(&mut session).err(),
                    ("led", "open") => led.open(&mut session).err(),
                    ("led", "set") => led.set(&mut session, true).err(),
                    _ => led.close(&mut session).err(),
                };
                if let Some(error) = result {
                    assert_eq!(error.operation, Some(operation), "{error}");
                    assert_eq!(error.part, Some(part));
                    let kind = error.kind.name().to_string();
                    if !exchange.contains(&kind) {
                        raised.insert(kind);
                    }
                }
            }
        }
        assert_eq!(raised, listed(&api, part, operation), "{part} {operation}");
    }
}

/// Lose the link, through whichever operation the session still allows: the
/// lamp's own if it is open, anyone's if not.
fn end_session(session: &mut Rig, led: &mut Led) {
    session
        .link_mut()
        .fail
        .push_back((Call::Upload, LinkFailure::Transport));
    if led.last_commanded(session).is_ok() {
        led.set(session, true).unwrap_err();
    } else {
        let device = session.plan_mut().i2c_device(1, 0x40).unwrap();
        let ask = BusTransaction::new().read(&[0], 1).unwrap();
        session.transact(&device, &ask).unwrap_err();
    }
}

// ---------------------------------------------------------------- sizes

/// Every module a pin device can send, at its exact size, accepted by the
/// board's own validator.
#[test]
fn every_pin_module_is_pinned_and_within_the_cap() {
    let programs = [
        (PinProgram::GpioOpen(Pull::Up), 16),
        (PinProgram::GpioRead(Pull::Up), 19),
        (PinProgram::GpioDrive(true), 19),
        (PinProgram::GpioDrive(false), 19),
        (PinProgram::AdcRead, 15),
        (PinProgram::PwmDrive(0), 16),
        (PinProgram::PwmDrive(65_535), 17),
    ];
    let mut caps = CapabilitySet::empty();
    caps.gpio_digital = true;
    caps.pwm = true;
    caps.adc = true;
    for (program, size) in programs {
        // The largest pin number the handle can carry.
        for pin in [2, 255] {
            let module = emit::pin_module(program, pin, cap()).unwrap();
            assert_eq!(module.bytes.len(), size, "{program:?}");
            let parsed = parse_module(&module.bytes).unwrap();
            validate(&parsed, caps, 8).unwrap();
        }
        let tight = UploadCap::from_board(size as u32 - 1, 256);
        assert_eq!(
            emit::pin_module(program, 2, tight).unwrap_err().kind,
            ErrorKind::RuleTooLarge
        );
    }
}
