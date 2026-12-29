//! # P10 on the wire: what each way a run ends releases on the device
//!
//! The runtime's `tests/release_p10.rs` checks BVM22's release table against
//! a HAL that models every pin and controller. This file checks the paths
//! only the device has: the RUN, STORE_PROGRAM and STOP requests, the
//! background run's own slices, and a paused background run that a later
//! request discards.
//!
//! | event on the device                                   | released            |
//! |-------------------------------------------------------|---------------------|
//! | a foreground RUN that faults or reaches its budget    | everything          |
//! | a RUN that halts without the keep flag                | everything          |
//! | a RUN that halts with the keep flag                   | nothing, until STOP |
//! | a background slice that pauses                        | nothing             |
//! | a background slice that faults                        | everything          |
//! | a paused background run, discarded by RUN or STORE_PROGRAM | everything, first |
//! | that discard's release failing                        | the request is refused with `BoardFault`, "resource cleanup failed"; every RUN is refused until STOP completes it |
//!
//! [`FakeBoard`] refuses to open a pin that is already open and panics on a
//! write to, or a close of, a pin that is not, so a release that is skipped
//! or doubled shows up as a refusal or a panic, not only as a count.

mod common;

use board_vm_device::{
    BackgroundRunError, ERROR_BOARD_FAULT, ERROR_INVALID_PROGRAM, KEPT_BUSY_MESSAGE,
};
use board_vm_ir::{Op, CAP_GPIO_OPEN, CAP_GPIO_WRITE, CAP_TIME_SLEEP_MS};
use board_vm_protocol::*;
use board_vm_runtime::{HalError, RuntimeError, RuntimeErrorKind};
use common::*;

fn storing_device() -> Device {
    let mut descriptor = board_vm_device::DeviceDescriptor::blink_mvp("fake-board", 1);
    descriptor.supports_store_program = true;
    board_vm_device::BoardVmDevice::new(descriptor, FakeBoard::default())
}

/// Open pin 2 and halt, leaving the handle on the stack.
fn open_and_halt_module() -> Vec<u8> {
    let code = assemble(&[
        Op::PushU16(2),
        Op::PushU8(1),
        Op::CallU16(CAP_GPIO_OPEN),
        Op::Halt,
    ]);
    module(0, 8, &code, &[])
}

/// Open pin 2, sleep, halt: a background run of it pauses when the sleep
/// returns and halts in the next slice, holding the pin.
fn open_sleep_halt_module() -> Vec<u8> {
    let code = assemble(&[
        Op::PushU16(2),
        Op::PushU8(1),
        Op::CallU16(CAP_GPIO_OPEN),
        Op::PushU16(1),
        Op::CallU16(CAP_TIME_SLEEP_MS),
        Op::Halt,
    ]);
    module(0, 8, &code, &[])
}

/// Open pin 2, then write it high for ever: every lap makes a HAL call, so
/// a later slice can be made to fault.
fn writing_loop_module() -> Vec<u8> {
    let code = assemble(&[
        Op::PushU16(2),
        Op::PushU8(1),
        Op::CallU16(CAP_GPIO_OPEN),
        Op::Dup,
        Op::PushTrue,
        Op::CallU16(CAP_GPIO_WRITE),
        Op::JumpS8(-7),
    ]);
    module(0, 8, &code, &[])
}

fn report(device: &mut Device, frame: &[u8], ctx: &str) -> RunReportHeader {
    let payload = expect_type(device, frame, MessageType::RUN_REPORT, ctx);
    decode_run_report_header(&payload).unwrap().0
}

fn error_code(device: &mut Device, frame: &[u8], ctx: &str) -> (u16, String) {
    let payload = expect_type(device, frame, MessageType::ERROR, ctx);
    let error = decode_error_payload(&payload).unwrap();
    (error.code, error.message.to_string())
}

/// Start `program` as a paused background run holding pin 2.
fn paused(device: &mut Device, program: &[u8]) {
    upload(device, program, "upload");
    let header = report(
        device,
        &run_frame(RUN_FLAG_BACKGROUND_RUN, 3),
        "background RUN",
    );
    assert_eq!(header.status, RunStatus::Running);
    assert_eq!(header.open_handles, 1);
    assert!(device.is_background_running());
    assert_eq!(device.hal().open.iter().copied().collect::<Vec<_>>(), [2]);
}

#[test]
fn a_new_foreground_run_releases_a_paused_background_run_first() {
    let mut device = device();
    paused(&mut device, &held_pin_module());
    // Without the discard's release the new run would be refused at entry
    // (the paused run's handle is on the stack) or find pin 2 busy.
    let header = report(&mut device, &run_frame(0, 3), "foreground RUN");
    assert_eq!(header.status, RunStatus::BudgetExceeded);
    assert_eq!(header.open_handles, 0);
    assert_eq!(header.stack_depth, 0);
    assert!(device.hal().open.is_empty());
    assert!(!device.is_background_running());
}

#[test]
fn store_program_releases_a_paused_background_run_first() {
    let mut device = storing_device();
    paused(&mut device, &held_pin_module());
    expect_type(
        &mut device,
        &store_frame(),
        MessageType::STORE_PROGRAM,
        "store",
    );
    assert_eq!(device.hal().stored, 1);
    assert!(device.hal().open.is_empty());
    assert!(!device.is_background_running());
    assert_eq!(device.poll_background(100), Ok(None));
}

#[test]
fn a_failed_discard_refuses_the_request_until_stop_completes_the_release() {
    for store in [false, true] {
        let ctx = if store { "STORE_PROGRAM" } else { "RUN" };
        let mut device = storing_device();
        paused(&mut device, &held_pin_module());
        // The next HAL call is the discard's close of pin 2.
        let next = device.hal().calls + 1;
        device.hal_mut().fail_at = Some((next, HalError::BoardFault));
        let frame = if store {
            store_frame()
        } else {
            run_frame(0, 3)
        };
        assert_eq!(
            error_code(&mut device, &frame, ctx),
            (ERROR_BOARD_FAULT, "resource cleanup failed".to_string()),
            "{ctx}"
        );
        assert_eq!(
            device.hal().stored,
            0,
            "{ctx}: stored after a failed release"
        );
        // The failed release ran the fault-stop hook: the pin is undriven,
        // but the runtime still holds its handle until a release succeeds.
        assert_eq!(device.hal().fault_stops, 1, "{ctx}");
        assert!(device.hal().open.is_empty(), "{ctx}");
        assert_eq!(
            device.hal().stopped.iter().copied().collect::<Vec<_>>(),
            [2]
        );
        assert!(device.runtime().cleanup_pending(), "{ctx}");
        assert!(
            !device.is_background_running(),
            "{ctx}: the run was dropped"
        );

        // Every RUN is refused, with no HAL call, while the release is
        // pending.
        let calls = device.hal().calls;
        assert_eq!(
            error_code(&mut device, &run_frame(0, 3), ctx).0,
            ERROR_BOARD_FAULT
        );
        assert_eq!(
            device.hal().calls,
            calls,
            "{ctx}: a refused RUN touched the HAL"
        );

        // STOP retries the release; then the device is usable again.
        let header = report(&mut device, &stop_frame(), ctx);
        assert_eq!(header.open_handles, 0);
        assert!(device.hal().open.is_empty(), "{ctx}");
        assert!(device.hal().stopped.is_empty(), "{ctx}");
        assert!(!device.runtime().holds_resources(), "{ctx}");
        assert_still_usable(&mut device, ctx);
    }
}

#[test]
fn a_foreground_budget_stop_and_a_halt_without_keep_release_everything() {
    let mut device = device();
    upload(&mut device, &held_pin_module(), "held");
    let header = report(&mut device, &run_frame(0, 3), "budget");
    assert_eq!(header.status, RunStatus::BudgetExceeded);
    assert_eq!((header.open_handles, header.stack_depth), (0, 0));
    assert!(device.hal().open.is_empty());

    upload(&mut device, &open_and_halt_module(), "halt");
    let header = report(&mut device, &run_frame(0, 100), "halt");
    assert_eq!(header.status, RunStatus::Halted);
    assert_eq!((header.open_handles, header.stack_depth), (0, 0));
    assert!(device.hal().open.is_empty());
}

#[test]
fn a_halt_with_keep_releases_nothing_until_stop() {
    let mut device = device();
    upload(&mut device, &open_and_halt_module(), "halt");
    let header = report(
        &mut device,
        &run_frame(RUN_FLAG_KEEP_HANDLES_AFTER_RUN, 100),
        "keep",
    );
    assert_eq!(header.status, RunStatus::Halted);
    assert_eq!((header.open_handles, header.stack_depth), (1, 1));
    assert_eq!(device.hal().open.iter().copied().collect::<Vec<_>>(), [2]);
    let header = report(&mut device, &stop_frame(), "stop");
    assert_eq!(header.open_handles, 0);
    assert!(device.hal().open.is_empty());
}

#[test]
fn a_background_pause_releases_nothing() {
    let mut device = device();
    paused(&mut device, &held_pin_module());
    for _ in 0..3 {
        let slice = device.poll_background(3).unwrap().unwrap();
        assert_eq!(slice.status, RunStatus::Running);
        assert_eq!(slice.open_handles, 1);
        assert_eq!(device.hal().open.iter().copied().collect::<Vec<_>>(), [2]);
    }
    report(&mut device, &stop_frame(), "stop");
    assert!(device.hal().open.is_empty());
}

#[test]
fn a_fault_releases_on_the_foreground_and_both_background_paths() {
    // Foreground: the write (the second HAL call) fails.
    let mut device = common::device();
    upload(&mut device, &writing_loop_module(), "fg");
    device.hal_mut().fail_at = Some((2, HalError::BoardFault));
    assert_eq!(
        error_code(&mut device, &run_frame(0, 100), "fg").0,
        ERROR_BOARD_FAULT
    );
    assert!(device.hal().open.is_empty(), "foreground fault kept pin 2");
    assert_still_usable(&mut device, "fg");

    // The background RUN's own slice.
    let mut device = common::device();
    upload(&mut device, &writing_loop_module(), "bg");
    device.hal_mut().fail_at = Some((2, HalError::BoardFault));
    assert_eq!(
        error_code(&mut device, &run_frame(RUN_FLAG_BACKGROUND_RUN, 100), "bg").0,
        ERROR_BOARD_FAULT
    );
    assert!(
        device.hal().open.is_empty(),
        "background RUN fault kept pin 2"
    );
    assert!(!device.is_background_running());
    assert_still_usable(&mut device, "bg");

    // A later slice, scheduled by the device's owner.
    let mut device = common::device();
    paused(&mut device, &writing_loop_module());
    let next = device.hal().calls + 1;
    device.hal_mut().fail_at = Some((next, HalError::BoardFault));
    assert!(matches!(
        device.poll_background(3),
        Err(BackgroundRunError::Runtime(RuntimeError {
            kind: RuntimeErrorKind::BoardFault,
            ..
        }))
    ));
    assert!(device.hal().open.is_empty(), "slice fault kept pin 2");
    assert!(!device.is_background_running());
    assert_still_usable(&mut device, "slice");
}

#[test]
fn a_background_run_that_halts_in_a_later_slice_releases_unless_kept() {
    for keep in [false, true] {
        let mut device = device();
        upload(&mut device, &open_sleep_halt_module(), "upload");
        let flags = RUN_FLAG_BACKGROUND_RUN
            | if keep {
                RUN_FLAG_KEEP_HANDLES_AFTER_RUN
            } else {
                0
            };
        let header = report(&mut device, &run_frame(flags, 100), "RUN");
        assert_eq!(header.status, RunStatus::Running, "keep {keep}");
        assert_eq!(header.open_handles, 1, "keep {keep}");
        let slice = device.poll_background(100).unwrap().unwrap();
        assert_eq!(slice.status, RunStatus::Halted, "keep {keep}");
        let held: Vec<u32> = device.hal().open.iter().copied().collect();
        if keep {
            assert_eq!(slice.open_handles, 1);
            assert_eq!(held, [2]);
        } else {
            assert_eq!((slice.open_handles, slice.stack_depth), (0, 0));
            assert!(held.is_empty(), "a halt without keep kept pin 2");
        }
        report(&mut device, &stop_frame(), "stop");
        assert!(device.hal().open.is_empty());
    }
}

/// A budget stop releases everything, every time, with no RESET_VM between
/// runs. The device has four handle slots ([`Device`]'s last parameter), so
/// a budget stop that leaked even one handle would fill the table by the
/// fifth run and the next open would fail. Three hundred runs is far past
/// that point; each must end with nothing open on the board or the stack,
/// and every run must have opened pin 2 afresh (300 opens, none refused).
#[test]
fn many_budget_ended_runs_without_a_reset_never_fill_the_handle_table() {
    let mut device = device();
    upload(&mut device, &held_pin_module(), "held");
    for run in 0..300 {
        let header = report(&mut device, &run_frame(0, 3), "budget");
        assert_eq!(header.status, RunStatus::BudgetExceeded, "run {run}");
        assert_eq!(
            (header.open_handles, header.stack_depth),
            (0, 0),
            "run {run}"
        );
        assert!(device.hal().open.is_empty(), "run {run}");
    }
    assert!(!device.runtime().holds_resources());
    assert_eq!(device.hal().opened.len(), 300);
}

/// Open pin 2, drop the handle and halt: with the keep flag the handle stays
/// open in the table, with nothing on the stack, so the next run starts at
/// its entry depth and opens pin 2 again.
fn open_drop_halt_module() -> Vec<u8> {
    let code = assemble(&OPEN_PIN_2_DROP_HALT);
    module(0, 8, &code, &[])
}

const OPEN_PIN_2_DROP_HALT: [Op; 5] = [
    Op::PushU16(2),
    Op::PushU8(1),
    Op::CallU16(CAP_GPIO_OPEN),
    Op::Drop,
    Op::Halt,
];

/// The error a RUN gets, whole: (code, offset, message).
fn run_error(device: &mut Device, flags: u8, ctx: &str) -> (u16, u32, String) {
    let payload = expect_type(device, &run_frame(flags, 100), MessageType::ERROR, ctx);
    let error = decode_error_payload(&payload).unwrap();
    (error.code, error.bytecode_offset, error.message.to_string())
}

/// "Open, keep" run twice: the second run's open of pin 2 finds the handle
/// the first kept (BVM22, "One owner per pin"). The host is told so and
/// the way out, under the code and offset of any `ResourceBusy` fault; the
/// fault released the kept handle, so a third run opens the pin again.
/// The same holds for a background RUN's first slice. A RUN with
/// `RESET_VM_BEFORE_RUN` releases the kept handle before it starts, so it
/// is not refused at all.
#[test]
fn a_reopen_of_a_kept_pin_is_told_why_it_is_busy() {
    // The words are the device's and the loopback's alike; each crate pins them.
    assert_eq!(
        KEPT_BUSY_MESSAGE,
        "resource busy while kept handles or outputs are held: STOP, RESET_VM or close them"
    );
    let keep = RUN_FLAG_KEEP_HANDLES_AFTER_RUN;
    let call_offset = assemble(&OPEN_PIN_2_DROP_HALT[..2]).len() as u32;
    for background in [false, true] {
        let ctx = if background {
            "background"
        } else {
            "foreground"
        };
        let mut device = device();
        upload(&mut device, &open_drop_halt_module(), ctx);
        let header = report(&mut device, &run_frame(keep, 100), ctx);
        assert_eq!(header.status, RunStatus::Halted, "{ctx}");
        assert_eq!((header.open_handles, header.stack_depth), (1, 0), "{ctx}");

        let flags = keep
            | if background {
                RUN_FLAG_BACKGROUND_RUN
            } else {
                0
            };
        let (code, offset, message) = run_error(&mut device, flags, ctx);
        assert_eq!(code, ERROR_INVALID_PROGRAM, "{ctx}");
        assert_eq!(offset, call_offset, "{ctx}");
        assert_eq!(message, KEPT_BUSY_MESSAGE, "{ctx}");
        assert!(device.hal().open.is_empty(), "{ctx}: the fault kept pin 2");
        assert!(!device.runtime().holds_resources(), "{ctx}");
        assert!(!device.is_background_running(), "{ctx}");

        let header = report(&mut device, &run_frame(keep, 100), ctx);
        assert_eq!(header.status, RunStatus::Halted, "{ctx}: after the fault");
        let header = report(
            &mut device,
            &run_frame(keep | RUN_FLAG_RESET_VM_BEFORE_RUN, 100),
            ctx,
        );
        assert_eq!(
            header.status,
            RunStatus::Halted,
            "{ctx}: with a reset first"
        );
        report(&mut device, &stop_frame(), ctx);
        assert!(device.hal().open.is_empty(), "{ctx}");
    }
}

/// With nothing kept, a pin a run already holds is plain "resource busy":
/// the kept-handle words are only for a run that started holding something.
#[test]
fn a_run_that_takes_its_own_pin_twice_is_plain_resource_busy() {
    let mut ops = OPEN_PIN_2_DROP_HALT[..4].to_vec();
    ops.extend_from_slice(&OPEN_PIN_2_DROP_HALT);
    let mut device = device();
    upload(&mut device, &module(0, 8, &assemble(&ops), &[]), "twice");
    let second_call = assemble(&ops[..6]).len() as u32;
    let (code, offset, message) = run_error(&mut device, 0, "twice");
    assert_eq!(
        (code, offset, message.as_str()),
        (ERROR_INVALID_PROGRAM, second_call, "resource busy")
    );
    assert!(device.hal().open.is_empty());
}
