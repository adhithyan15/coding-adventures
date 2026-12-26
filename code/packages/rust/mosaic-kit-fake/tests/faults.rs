//! The fault plan: the sink fails, the clock fails or misbehaves, the log
//! fills.

mod common;

use common::*;
use mosaic_kit::SinkRefused;
use mosaic_kit_fake::{ClockFault, KitError, Press, RecordKind, MAX_RECORDS};

#[test]
fn a_refused_dispatch_is_recorded_reported_and_not_retried() {
    let sink = Sink::default();
    sink.refuse.set(true);
    let mut ui = mount(vec![save(false)], &sink);
    let id = ui.buttons()[0];
    assert_eq!(ui.press(id), Err(KitError::Sink(SinkRefused)));
    assert!(sink.seen.borrow().is_empty());
    assert!(matches!(ui.log(), [r] if matches!(r.kind, RecordKind::DispatchFailed(_))));
    // The screen still works, and the failed press is not replayed.
    sink.refuse.set(false);
    assert_eq!(ui.press(id), Ok(Press::Dispatched));
    assert_eq!(*sink.seen.borrow(), ["onSave"]);
}

#[test]
fn a_failed_clock_means_nothing_happens() {
    let sink = Sink::default();
    let mut ui = {
        let clock = Clock::default();
        clock.script.borrow_mut().push(Err(ClockFault));
        mosaic_kit_fake::Mounted::new(
            1,
            mosaic_semantics::Limits::default(),
            [save(false)],
            clock,
            sink.clone(),
        )
        .unwrap()
    };
    let id = ui.buttons()[0];
    assert_eq!(ui.press(id), Err(KitError::Clock(ClockFault)));
    assert!(sink.seen.borrow().is_empty() && ui.log().is_empty());
    assert_eq!(ui.press(id), Ok(Press::Dispatched));
}

#[test]
fn a_clock_that_runs_backwards_is_recorded_as_it_is() {
    let sink = Sink::default();
    let clock = Clock::default();
    clock
        .script
        .borrow_mut()
        .extend([Ok(u64::MAX), Ok(0), Ok(0)]);
    let mut ui = mosaic_kit_fake::Mounted::new(
        1,
        mosaic_semantics::Limits::default(),
        [save(false)],
        clock,
        sink.clone(),
    )
    .unwrap();
    let id = ui.buttons()[0];
    for _ in 0..3 {
        assert_eq!(ui.press(id), Ok(Press::Dispatched));
    }
    let times: Vec<u64> = ui.log().iter().map(|r| r.at_millis).collect();
    assert_eq!(times, [u64::MAX, 0, 0]);
}

#[test]
fn a_full_log_refuses_before_anything_happens() {
    let sink = Sink::default();
    let mut ui = mount(vec![save(false)], &sink);
    let id = ui.buttons()[0];
    for _ in 0..MAX_RECORDS {
        ui.press(id).unwrap();
    }
    assert_eq!(ui.press(id), Err(KitError::LogFull));
    assert_eq!(sink.seen.borrow().len(), MAX_RECORDS);
    assert_eq!(ui.log().len(), MAX_RECORDS);
}

#[test]
fn errors_and_debug_output_carry_no_text() {
    let secret = || {
        let name = mosaic_kit::name_from_host(
            mosaic_kit::name_slot!("label"),
            "hunter2",
            mosaic_kit::Origin::User,
        )
        .unwrap();
        button(name, false, "a")
    };
    let ui = mount(vec![secret()], &Sink::default());
    assert!(!format!("{ui:?}").contains("hunter2"));
    assert!(!format!("{:?}", secret()).contains("hunter2"));
    for error in [
        KitError::Tree(mosaic_semantics::TreeError::Stale),
        KitError::Clock(ClockFault),
        KitError::Sink(SinkRefused),
        KitError::LogFull,
        KitError::NotPressable,
    ] {
        assert!(!error.to_string().is_empty());
    }
}
