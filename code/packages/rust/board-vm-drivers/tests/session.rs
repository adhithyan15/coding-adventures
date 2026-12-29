//! The executor: link faults, board error codes, timeouts, resets, grants,
//! and a user's own transactions.

mod support;

use board_vm_drivers::emit::{self, UploadCap};
use board_vm_drivers::error::{classify_board_code, AnswerTo, Effect, ErrorKind, ResetOutcome};
use board_vm_drivers::plan::PinMode;
use board_vm_drivers::session::{
    BoardLink, Clock, LinkFailure, Outcome, RunReply, RunStatus, Value,
};
use board_vm_drivers::transaction::Bytes;
use board_vm_drivers::{
    Bme280, BoardProfile, BusTransaction, Driver, I2cDevice, PinCaps, PinRef, ResourcePlan, Sensor,
    Session,
};
use board_vm_fake_peripherals::{
    Bme280 as FakeBme280, BusConfig, Environment, FakeBus, FaultPlan, Part, RegisterMap, Script,
    ScriptStep, ScriptedPart,
};
use board_vm_ir::features::{Feature, FeatureSet};
use std::cell::RefCell;
use std::rc::Rc;
use support::*;

fn bench() -> (Bus, &'static board_vm_fake_peripherals::VirtualClock) {
    let clock = leak_clock();
    let mut bus = FakeBus::new(clock, BusConfig::default());
    bus.attach(
        1,
        0x76,
        Part::Bme280(FakeBme280::new(Environment::default())),
        FaultPlan::new(),
    )
    .unwrap();
    bus.attach(
        1,
        0x18,
        Part::Scripted(ScriptedPart::Registers(
            RegisterMap::new()
                .with_reset(0x07, &[0x04, 0x00])
                .with_reset(0x05, &[0xC1, 0x91]),
        )),
        FaultPlan::new(),
    )
    .unwrap();
    (Rc::new(RefCell::new(bus)), clock)
}

fn ready() -> (TestSession, Sensor<Bme280>) {
    let (bus, clock) = bench();
    let mut session = session(&bus, clock);
    let handle = session.plan_mut().i2c_device(1, 0x76).unwrap();
    let mut sensor = Sensor::new(Bme280::new(), handle);
    sensor.open(&mut session).unwrap();
    (session, sensor)
}

fn scratch(session: &mut TestSession) -> I2cDevice {
    session.plan_mut().i2c_device(1, 0x18).unwrap()
}

fn id_read() -> BusTransaction {
    BusTransaction::new().read(&[0x07], 2).unwrap()
}

#[test]
fn a_users_own_transaction_reads_writes_and_polls() {
    let (mut session, _) = ready();
    let device = scratch(&mut session);
    assert_eq!(session.transact(&device, &id_read()).unwrap(), [0x04, 0x00]);
    let write = BusTransaction::new().write(&[0x08, 1, 2]).unwrap();
    assert!(session.transact(&device, &write).unwrap().is_empty());
    let back = BusTransaction::new().read(&[0x08], 2).unwrap();
    assert_eq!(session.transact(&device, &back).unwrap(), [1, 2]);
    // A plain read continues from the register pointer.
    let plain = BusTransaction::new()
        .write(&[0x07])
        .unwrap()
        .read(&[], 1)
        .unwrap();
    assert_eq!(session.transact(&device, &plain).unwrap(), [0x04]);
    // A poll that succeeds, and one that never does.
    let ready = BusTransaction::new().poll(0x07, 0x04, 0x04, 3).unwrap();
    session.transact(&device, &ready).unwrap();
    let never = BusTransaction::new().poll(0x07, 0xFF, 0x55, 3).unwrap();
    let error = session.transact(&device, &never).unwrap_err();
    assert_eq!(error.kind, ErrorKind::NotReady);
    assert_eq!(error.operation, Some("transact"));
    assert_eq!((error.bus, error.address), (Some(1), Some(0x18)));
}

#[test]
fn the_same_bytes_appear_once_in_the_constant_pool() {
    let tx = BusTransaction::new()
        .write(&[9, 9, 9, 9])
        .unwrap()
        .write(&[9, 9, 9, 9])
        .unwrap();
    let module = emit::module(&tx, 1, 0x18, cap()).unwrap();
    let parsed = board_vm_ir::parse_module(&module.bytes).unwrap();
    assert_eq!(parsed.const_pool, [9, 9, 9, 9]);
}

#[test]
fn a_script_part_hears_exactly_the_driver_bytes() {
    static STEPS: [ScriptStep<'static>; 2] = [
        ScriptStep {
            write: &[0x01, 0x02],
            reply: &[],
        },
        ScriptStep {
            write: &[0x05],
            reply: &[0xAB],
        },
    ];
    let clock = leak_clock();
    let mut bus = FakeBus::new(clock, BusConfig::default());
    bus.attach(
        1,
        0x18,
        Part::Scripted(ScriptedPart::Script(Script::new(&STEPS))),
        FaultPlan::new(),
    )
    .unwrap();
    let bus = Rc::new(RefCell::new(bus));
    let mut session = session(&bus, clock);
    let device = scratch(&mut session);
    let tx = BusTransaction::new()
        .write(&[0x01, 0x02])
        .unwrap()
        .read(&[0x05], 1)
        .unwrap();
    assert_eq!(session.transact(&device, &tx).unwrap(), [0xAB]);
    assert!(bus.borrow_mut().script_mut(1, 0x18).unwrap().finished());
}

#[test]
fn transport_loss_at_each_request_is_link_then_closed() {
    for call in [Call::Upload, Call::Run] {
        let (mut session, mut sensor) = ready();
        session.forget_program();
        session
            .link_mut()
            .fail
            .push_back((call, LinkFailure::Transport));
        let error = sensor.read(&mut session).unwrap_err();
        assert_eq!(
            (error.kind, error.effect()),
            (ErrorKind::Link, Effect::Unknown)
        );
        assert_eq!(
            sensor.read(&mut session).unwrap_err().kind,
            ErrorKind::Closed
        );
        assert_eq!(session.link().counts.resets, 0);
    }
}

#[test]
fn every_board_code_reaches_its_kind_and_follow_up() {
    let codes = [
        0x0001, 0x0002, 0x0003, 0x0004, 0x0005, 0x0006, 0x0007, 0x0008, 0x0100, 0x0101, 0x0102,
        0x0200, 0x0201, 0x0204, 0x0210, 0x0211, 0x0212, 0x0213, 0x0218, 0x0221, 0x0300, 0x0400,
        0x7777,
    ];
    for code in codes {
        for (call, answer) in [(Call::Upload, AnswerTo::Upload), (Call::Run, AnswerTo::Run)] {
            let (mut session, mut sensor) = ready();
            session.forget_program();
            let failure = LinkFailure::Board { code, offset: None };
            session.link_mut().fail.push_back((call, failure));
            let error = sensor.read(&mut session).unwrap_err();
            let kind = classify_board_code(code, answer);
            assert_eq!(error.kind, kind, "{code:#x} {answer:?}");
            assert_eq!(error.board_code, Some(code));
            let resets = session.link().counts.resets;
            let next = sensor.read(&mut session);
            match kind {
                ErrorKind::BoardFault => {
                    assert_eq!(error.reset, Some(ResetOutcome::Ok));
                    assert_eq!(resets, 1);
                    next.expect("the session continues");
                }
                ErrorKind::Internal => {
                    assert_eq!(error.reset, Some(ResetOutcome::Ok));
                    assert_eq!(next.unwrap_err().kind, ErrorKind::Closed);
                }
                ErrorKind::Link | ErrorKind::BoardReset => {
                    assert_eq!(resets, 0);
                    assert_eq!(next.unwrap_err().kind, ErrorKind::Closed);
                }
                ErrorKind::BoardRefused => {
                    assert_eq!(error.reset, None);
                    next.expect("after a reset");
                    assert_eq!(session.link().counts.resets, 1);
                }
                _ => {
                    next.expect("nothing else changes");
                    assert_eq!(session.link().counts.resets, 0);
                }
            }
        }
    }
}

#[test]
fn a_failed_reset_after_a_fault_or_a_defect_is_unsafe() {
    for code in [0x0400, 0x0201] {
        let (mut session, mut sensor) = ready();
        session.forget_program();
        session
            .link_mut()
            .fail
            .push_back((Call::Run, LinkFailure::Board { code, offset: None }));
        session
            .link_mut()
            .fail
            .push_back((Call::Reset, LinkFailure::Transport));
        let error = sensor.read(&mut session).unwrap_err();
        assert_eq!(error.reset, Some(ResetOutcome::Failed));
        assert_eq!(
            sensor.read(&mut session).unwrap_err().kind,
            ErrorKind::BoardUnsafe
        );
    }
}

#[test]
fn run_statuses() {
    for (status, kind) in [
        (RunStatus::Running, ErrorKind::Internal),
        (RunStatus::Stopped, ErrorKind::Internal),
        (RunStatus::BudgetExceeded, ErrorKind::BoardRefused),
        (RunStatus::Faulted, ErrorKind::BoardRefused),
    ] {
        let (mut session, mut sensor) = ready();
        session
            .link_mut()
            .rewrite
            .push_back(Box::new(move |reply| RunReply { status, ..reply }));
        assert_eq!(
            sensor.read(&mut session).unwrap_err().kind,
            kind,
            "{status:?}"
        );
    }
}

#[test]
fn short_long_or_mistyped_results_are_malformed() {
    let bytes = |n: usize| Value::Bytes(Bytes::new(&vec![1; n]).unwrap());
    for value in [
        bytes(7),
        bytes(9),
        bytes(0),
        Value::Unit,
        Value::Other,
        Value::U8(9),
    ] {
        let (mut session, mut sensor) = ready();
        session
            .link_mut()
            .rewrite
            .push_back(Box::new(move |reply| RunReply { value, ..reply }));
        let error = sensor.read(&mut session).unwrap_err();
        assert_eq!(error.kind, ErrorKind::MalformedReading, "{value:?}");
        sensor.read(&mut session).expect("still open");
    }
}

#[test]
fn a_bad_reply_to_any_step_of_open_leaves_the_sensor_closed() {
    for step in 0..4 {
        for value in [Value::Bytes(Bytes::new(&[1, 2, 3]).unwrap()), Value::Other] {
            let (bus, clock) = bench();
            let mut session = session(&bus, clock);
            let handle = session.plan_mut().i2c_device(1, 0x76).unwrap();
            let mut sensor = Sensor::new(Bme280::new(), handle);
            for _ in 0..step {
                session.link_mut().rewrite.push_back(Box::new(|r| r));
            }
            session
                .link_mut()
                .rewrite
                .push_back(Box::new(move |reply| RunReply { value, ..reply }));
            let error = sensor.open(&mut session).unwrap_err();
            assert_eq!(error.kind, ErrorKind::MalformedReading);
            assert_eq!(
                sensor.read(&mut session).unwrap_err().kind,
                ErrorKind::Closed
            );
        }
    }
}

#[test]
fn the_link_timeout_is_raised_for_a_long_run_and_restored() {
    let (mut session, _) = ready();
    let device = scratch(&mut session);
    let long = BusTransaction::new()
        .sleep_ms(8_000)
        .unwrap()
        .read(&[0x07], 1)
        .unwrap();
    session.transact(&device, &long).unwrap();
    let link = session.link_mut();
    assert_eq!(link.timeouts_seen.last(), Some(&8_031));
    assert_eq!(link.timeout, 5_000);
    assert_eq!(link.counts.sets_of_timeout, 2);

    // A failing run restores it too.
    session.link_mut().fail.push_back((
        Call::Run,
        LinkFailure::Board {
            code: 0x0200,
            offset: Some(0),
        },
    ));
    let error = session.transact(&device, &long).unwrap_err();
    assert_eq!(error.kind, ErrorKind::BoardRefused);
    assert_eq!(error.step.as_deref(), Some("opening bus 1"));
    assert_eq!(session.link_mut().timeout, 5_000);
}

#[test]
fn a_timeout_that_cannot_be_raised_sends_nothing() {
    let (mut session, _) = ready();
    let device = scratch(&mut session);
    let runs = session.link().counts.runs;
    let endless = BusTransaction::new()
        .sleep_ms(60_000)
        .unwrap()
        .sleep_ms(1_000)
        .unwrap();
    let error = session.transact(&device, &endless).unwrap_err();
    assert_eq!(
        (error.kind, error.effect()),
        (ErrorKind::Config, Effect::NotSent)
    );

    let long = BusTransaction::new().sleep_ms(8_000).unwrap();
    session
        .link_mut()
        .fail
        .push_back((Call::SetTimeout, LinkFailure::Transport));
    let error = session.transact(&device, &long).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Config);
    assert_eq!(session.link().counts.runs, runs);
}

/// A link that lets the timeout be raised but not put back.
struct StickyTimeout {
    inner: Link,
    sets: u32,
    run_fails: bool,
}

impl BoardLink for StickyTimeout {
    fn upload(&mut self, module: &[u8]) -> Result<(), LinkFailure> {
        self.inner.upload(module)
    }
    fn run(
        &mut self,
        budget: u32,
        mode: board_vm_drivers::RunMode,
    ) -> Result<RunReply, LinkFailure> {
        if self.run_fails {
            return Err(LinkFailure::Board {
                code: 0x0006,
                offset: None,
            });
        }
        self.inner.run(budget, mode)
    }
    fn reset_vm(&mut self) -> Result<(), LinkFailure> {
        self.inner.reset_vm()
    }
    fn timeout_ms(&self) -> u32 {
        self.inner.timeout_ms()
    }
    fn set_timeout_ms(&mut self, ms: u32) -> Result<(), LinkFailure> {
        self.sets += 1;
        if self.sets > 1 {
            return Err(LinkFailure::Transport);
        }
        self.inner.set_timeout_ms(ms)
    }
}

#[test]
fn a_timeout_that_cannot_be_put_back_is_link_unless_the_run_already_failed() {
    for (run_fails, kind) in [(false, ErrorKind::Link), (true, ErrorKind::Busy)] {
        let (bus, clock) = bench();
        let link = StickyTimeout {
            inner: Link::new(bus, clock),
            sets: 0,
            run_fails,
        };
        let mut session = Session::new(
            link,
            SharedClock(clock),
            ResourcePlan::new(profile(), features()),
            cap(),
        );
        let device = session.plan_mut().i2c_device(1, 0x18).unwrap();
        let long = BusTransaction::new().sleep_ms(8_000).unwrap();
        assert_eq!(session.transact(&device, &long).unwrap_err().kind, kind);
    }
}

#[test]
fn a_foreign_handle_and_an_oversized_module_are_refused_before_sending() {
    let (mut session, _) = ready();
    let mut other = ResourcePlan::new(profile(), features());
    let foreign = other.i2c_device(1, 0x18).unwrap();
    let runs = session.link().counts.runs;
    let error = session.transact(&foreign, &id_read()).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Config);
    let device = scratch(&mut session);
    let mut big = BusTransaction::new();
    for i in 0..8 {
        big = big.write(&[i; 32]).unwrap();
    }
    let error = session.transact(&device, &big).unwrap_err();
    assert_eq!(
        (error.kind, error.effect()),
        (ErrorKind::RuleTooLarge, Effect::NotSent)
    );
    assert_eq!(session.link().counts.runs, runs);
}

#[test]
fn a_board_lacking_a_driver_feature_is_refused_at_open() {
    let (bus, clock) = bench();
    let features = FeatureSet::EMPTY.with(Feature::I2c);
    let mut session = Session::new(
        Link::new(bus, clock),
        SharedClock(clock),
        ResourcePlan::new(profile(), features),
        cap(),
    );
    let handle = session.plan_mut().i2c_device(1, 0x76).unwrap();
    let mut sensor = Sensor::new(Bme280::new(), handle);
    let error = sensor.open(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::UnsupportedBoard);
    assert_eq!(error.part, Some(sensor.driver().part()));
    assert_eq!(session.link().counts.uploads, 0);
}

/// Answers with the listed times, then repeats the last.
struct Times(std::collections::VecDeque<i64>, i64);

impl Clock for Times {
    fn now_ms(&mut self) -> i64 {
        if let Some(next) = self.0.pop_front() {
            self.1 = next;
        }
        self.1
    }
    fn sleep_ms(&mut self, _: u32) {}
}

#[test]
fn a_clock_that_goes_wrong_is_config() {
    // open asks once; each read asks before and after.
    for times in [vec![-1], vec![1 << 53], vec![10, 9], vec![10, 20, 19]] {
        let (bus, clock) = bench();
        let mut session = Session::new(
            Link::new(bus, clock),
            Times(times.clone().into(), 0),
            ResourcePlan::new(profile(), features()),
            cap(),
        );
        let handle = session.plan_mut().i2c_device(1, 0x76).unwrap();
        let mut sensor = Sensor::new(Bme280::new(), handle);
        let error = match sensor.open(&mut session) {
            Ok(()) => sensor.read(&mut session).unwrap_err(),
            Err(error) => error,
        };
        assert_eq!(error.kind, ErrorKind::Config, "{times:?}");
    }
}

/// A driver that never finishes, to show the executor stops it.
struct Endless;

impl Driver for Endless {
    fn part(&self) -> &'static str {
        "endless"
    }
    fn requirements(&self) -> board_vm_drivers::driver::Requirements {
        board_vm_drivers::driver::Requirements {
            features: FeatureSet::EMPTY,
            max_read_bytes: 0,
            max_module_bytes: 0,
        }
    }
    fn begin(&mut self, _: board_vm_drivers::Request) -> board_vm_drivers::Step {
        board_vm_drivers::Step::Run(BusTransaction::new().read(&[0x07], 1).unwrap())
    }
    fn resume(&mut self, _: board_vm_drivers::driver::TxResult<'_>) -> board_vm_drivers::Step {
        self.begin(board_vm_drivers::Request::Read)
    }
}

#[test]
fn a_driver_that_never_finishes_is_internal_and_the_board_is_reset() {
    let (mut session, _) = ready();
    let mut sensor = Sensor::new(Endless, scratch(&mut session));
    let error = sensor.open(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Internal);
    assert_eq!(error.reset, Some(ResetOutcome::Ok));
}

#[test]
fn outcomes_are_plain_values() {
    let (mut session, _) = ready();
    let device = scratch(&mut session);
    let outcome = session.execute(&device, &id_read()).unwrap();
    assert_eq!(outcome, Outcome::Bytes(Bytes::new(&[4, 0]).unwrap()));
    assert_eq!(UploadCap::from_board(1024, 256).bytes(), 248);
    assert_eq!(UploadCap::from_board(200, 256).bytes(), 200);
    assert_eq!(UploadCap::from_board(1024, 4).bytes(), 0);
}

/// A link whose `run` panics, to show the timeout is put back on unwind.
struct Panics<'a> {
    timeout: &'a std::cell::Cell<u32>,
}

impl BoardLink for Panics<'_> {
    fn upload(&mut self, _: &[u8]) -> Result<(), LinkFailure> {
        Ok(())
    }
    fn run(&mut self, _: u32, _: board_vm_drivers::RunMode) -> Result<RunReply, LinkFailure> {
        panic!("the transport blew up")
    }
    fn reset_vm(&mut self) -> Result<(), LinkFailure> {
        Ok(())
    }
    fn timeout_ms(&self) -> u32 {
        self.timeout.get()
    }
    fn set_timeout_ms(&mut self, ms: u32) -> Result<(), LinkFailure> {
        self.timeout.set(ms);
        Ok(())
    }
}

#[test]
fn a_panicking_link_still_gets_its_timeout_back() {
    let timeout = std::cell::Cell::new(5_000);
    let mut session = Session::new(
        Panics { timeout: &timeout },
        SharedClock(leak_clock()),
        ResourcePlan::new(profile(), features()),
        cap(),
    );
    let device = session.plan_mut().i2c_device(1, 0x18).unwrap();
    let long = BusTransaction::new().sleep_ms(8_000).unwrap();
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = session.transact(&device, &long);
    }));
    assert!(unwound.is_err());
    assert_eq!(timeout.get(), 5_000);
}

/// After any error the slot's contents are no longer trusted.
#[test]
fn the_module_is_uploaded_again_after_an_error() {
    for code in [0x0101, 0x0006, 0x0400] {
        let (mut session, _) = ready();
        let device = scratch(&mut session);
        session.transact(&device, &id_read()).unwrap();
        let failure = LinkFailure::Board { code, offset: None };
        session.link_mut().fail.push_back((Call::Run, failure));
        session.transact(&device, &id_read()).unwrap_err();
        // Counted after the failing run, which `link_mut` above made upload.
        let uploads = session.link().counts.uploads;
        session.transact(&device, &id_read()).unwrap();
        assert_eq!(session.link().counts.uploads, uploads + 1, "{code:#x}");
    }
}

/// A user's own read is checked too, not only the built-in drivers'.
#[test]
fn a_users_read_of_the_wrong_length_is_malformed() {
    for len in [1, 3] {
        let (mut session, _) = ready();
        let device = scratch(&mut session);
        let value = Value::Bytes(Bytes::new(&vec![7; len]).unwrap());
        session
            .link_mut()
            .rewrite
            .push_back(Box::new(move |reply| RunReply { value, ..reply }));
        let error = session.transact(&device, &id_read()).unwrap_err();
        assert_eq!(error.kind, ErrorKind::MalformedReading, "{len}");
        assert_eq!(error.raw, Some(vec![7; len]));
    }
}

/// A caller's own upload through `link_mut` must not be run as the next
/// granted transaction, which looks identical to the last one.
#[test]
fn using_the_link_directly_forces_the_next_upload() {
    let (mut session, _) = ready();
    let device = scratch(&mut session);
    let first = session.transact(&device, &id_read()).unwrap();
    // Somebody else's module goes into the board's program slot.
    let other = BusTransaction::new().write(&[0x08, 0xEE]).unwrap();
    let other = emit::module(&other, 1, 0x18, cap()).unwrap();
    session.link_mut().upload(&other.bytes).unwrap();
    let uploads = session.link().counts.uploads;
    assert_eq!(session.transact(&device, &id_read()).unwrap(), first);
    assert_eq!(session.link().counts.uploads, uploads + 1);
}

/// Built from a table that is gone by the time it is used, and moved to
/// another thread: what a native extension needs.
#[test]
fn a_session_owns_its_plan_and_can_be_sent() {
    fn assert_send<T: Send>() {}
    assert_send::<ResourcePlan>();
    assert_send::<I2cDevice>();
    let mut plan = {
        let label = String::from("A0");
        let pins = vec![PinCaps {
            number: 14,
            label: &label,
            input: true,
            output: true,
            pullup: false,
            pulldown: false,
            adc: true,
            pwm: false,
            reserved: false,
        }];
        ResourcePlan::new(
            BoardProfile {
                pwm_bits: 0,
                latch_before_direction: false,
                adc_reference_mv: None,
                pins: &pins,
                i2c: &[],
            },
            features(),
        )
    };
    assert_eq!(
        plan.pin(PinRef::Label("A0"), PinMode::Analog)
            .unwrap()
            .pin(),
        14
    );
}

/// A board too small for the driver is refused before anything is sent, so no
/// operation fails halfway for want of room.
#[test]
fn a_cap_below_the_drivers_largest_module_is_unsupported_board_at_open() {
    for (bytes, fits) in [(91, false), (92, true)] {
        let (bus, clock) = bench();
        let mut session = Session::new(
            Link::new(bus, clock),
            SharedClock(clock),
            ResourcePlan::new(profile(), features()),
            UploadCap::from_board(bytes, 256),
        );
        let handle = session.plan_mut().i2c_device(1, 0x76).unwrap();
        let mut sensor = Sensor::new(Bme280::new(), handle);
        let opened = sensor.open(&mut session);
        if fits {
            opened.unwrap();
            sensor.read(&mut session).unwrap();
        } else {
            let error = opened.unwrap_err();
            assert_eq!(error.kind, ErrorKind::UnsupportedBoard);
            assert_eq!(session.link().counts.uploads, 0);
        }
    }
}

/// A session that has ended says `closed`, whatever else is wrong with the
/// driver: the board is not there to be too small.
#[test]
fn a_closed_session_answers_closed_before_the_boards_fit_is_judged() {
    let (bus, clock) = bench();
    let mut session = Session::new(
        Link::new(bus.clone(), clock),
        SharedClock(clock),
        ResourcePlan::new(profile(), features()),
        UploadCap::from_board(64, 256),
    );
    let device = scratch(&mut session);
    session.execute(&device, &id_read()).unwrap();
    bus.borrow_mut().reset_board();
    session.execute(&device, &id_read()).unwrap_err();
    let handle = session.plan_mut().i2c_device(1, 0x76).unwrap();
    let mut sensor = Sensor::new(Bme280::new(), handle);
    let error = sensor.open(&mut session).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Closed);
}
