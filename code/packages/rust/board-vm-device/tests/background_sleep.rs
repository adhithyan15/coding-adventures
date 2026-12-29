//! # A background run of nothing but sleeps still answers its host
//!
//! `poll_background` is synchronous: while a slice runs, the device reads no
//! frame. A slice used to end only where a loop closes, so a program with no
//! loop was one slice, however long it slept:
//!
//! ```text
//!   PUSH_U16 65535
//!   DUP; CALL time.sleep_ms      65.5 s, three bytes
//!   DUP; CALL time.sleep_ms      65.5 s, three bytes
//!   ...                          about 49 hours in an 8 KB program
//! ```
//!
//! A slice now also ends when a call that may wait returns (BVM03,
//! "Instruction Budget"). These tests drive the device the way firmware
//! does (a frame, then a poll, then a frame) and count the board's sleeps:
//!
//! | Test | Claim |
//! |------|-------|
//! | `each_poll_sleeps_once_and_stop_between_polls_ends_the_run` | one sleep per slice; `PING` and `STOP` are served between sleeps; nothing sleeps after `STOP` |
//! | `left_alone_the_run_sleeps_exactly_as_often_as_the_program_says` | slicing changes when the program pauses, not what it does |
//! | `a_foreground_budget_also_stops_at_the_first_sleep_that_reaches_it` | the same check point in a foreground run |
//! | `reset_vm_between_polls_ends_the_run` | a `RESET_VM` that releases cleanly ends a background run too: the next poll resumes nothing |
//!
//! [`FakeBoard`] counts every HAL call, and these programs make no call but
//! `time.sleep_ms`, so `hal().calls` is the number of sleeps.

mod common;

use board_vm_ir::{Op, CAP_TIME_SLEEP_MS};
use board_vm_protocol::*;
use common::*;

/// How many times the program sleeps.
const SLEEPS: u32 = 20;
/// The longest sleep there is: the argument is a `u16` of milliseconds.
const LONGEST_SLEEP_MS: u16 = u16::MAX;

/// `PUSH 65535`, then `SLEEPS` times `DUP; CALL time.sleep_ms`, then `DROP`.
/// No jump anywhere.
fn sleeper_module() -> Vec<u8> {
    let mut ops = vec![Op::PushU16(LONGEST_SLEEP_MS)];
    for _ in 0..SLEEPS {
        ops.extend([Op::Dup, Op::CallU16(CAP_TIME_SLEEP_MS)]);
    }
    ops.push(Op::Drop);
    module(0, 8, &assemble(&ops), &[])
}

/// Instructions executed once `sleeps` sleeps have returned: the push, and
/// a `DUP` and a `CALL` for each.
fn executed_after(sleeps: u32) -> u32 {
    1 + 2 * sleeps
}

fn run_report(payload: &[u8]) -> RunReportHeader {
    decode_run_report_header(payload).expect("run report").0
}

/// Start the sleeper in the background, asking for far more than a slice.
fn start(device: &mut Device) {
    upload(device, &sleeper_module(), "sleeper");
    let payload = expect_type(
        device,
        &run_frame(RUN_FLAG_BACKGROUND_RUN, 100_000),
        MessageType::RUN_REPORT,
        "background run",
    );
    let report = run_report(&payload);
    assert_eq!(report.status, RunStatus::Running);
    // The RUN's own slice is one sleep, whatever budget was requested.
    assert_eq!(report.instructions_executed, executed_after(1));
    assert_eq!(device.hal().calls, 1);
}

#[test]
fn each_poll_sleeps_once_and_stop_between_polls_ends_the_run() {
    let mut device = device();
    start(&mut device);

    for sleeps in 2..=4 {
        // The caller asks for everything; the slice is still one sleep.
        let report = device
            .poll_background(u32::MAX)
            .expect("slice")
            .expect("still running");
        assert_eq!(report.status, RunStatus::Running, "sleep {sleeps}");
        assert_eq!(report.instructions_executed, executed_after(sleeps));
        assert_eq!(device.hal().calls, sleeps, "one sleep per poll");

        // Between two sleeps the device answers its host.
        expect_type(
            &mut device,
            &request(MessageType::PING, 40 + sleeps as u16, &[]),
            MessageType::PONG,
            "ping between sleeps",
        );
        assert_eq!(device.hal().calls, sleeps, "a ping sleeps nothing");
    }

    // STOP arrives between two polls and takes effect at once: the run
    // ends with sixteen of its twenty sleeps never made.
    let payload = expect_type(
        &mut device,
        &stop_frame(),
        MessageType::RUN_REPORT,
        "stop between polls",
    );
    assert_eq!(run_report(&payload).status, RunStatus::Stopped);
    assert!(!device.is_background_running());
    assert_eq!(device.poll_background(u32::MAX).expect("idle"), None);
    assert_eq!(device.poll_background(1).expect("idle"), None);
    assert_eq!(device.hal().calls, 4, "nothing sleeps after STOP");

    assert_still_usable(&mut device, "after the stopped sleeper");
}

#[test]
fn left_alone_the_run_sleeps_exactly_as_often_as_the_program_says() {
    let mut device = device();
    start(&mut device);

    // One slice per remaining sleep, each still running: the last sleep is
    // followed by a DROP, so the program is not over when it returns.
    for sleeps in 2..=SLEEPS {
        let report = device.poll_background(1).expect("slice").expect("running");
        assert_eq!(report.status, RunStatus::Running, "sleep {sleeps}");
        assert_eq!(device.hal().calls, sleeps);
    }
    // The slice after the last sleep runs the DROP and the program ends.
    let report = device.poll_background(1).expect("slice").expect("report");
    assert_eq!(report.status, RunStatus::Halted);
    assert_eq!(report.instructions_executed, executed_after(SLEEPS) + 1);
    assert_eq!(device.hal().calls, SLEEPS);
    assert!(!device.is_background_running());
    assert_eq!(device.poll_background(1).expect("idle"), None);
}

#[test]
fn a_foreground_budget_also_stops_at_the_first_sleep_that_reaches_it() {
    // Budgets and the sleep at which each is reached: `executed_after(n)`
    // is 3, 5, 7, ..., and the run stops at the first that is at least the
    // budget.
    for (budget, sleeps) in [(1, 1), (3, 1), (4, 2), (5, 2), (6, 3), (39, 19), (41, 20)] {
        let mut device = device();
        upload(&mut device, &sleeper_module(), "sleeper");
        let payload = expect_type(
            &mut device,
            &run_frame(0, budget),
            MessageType::RUN_REPORT,
            "foreground run",
        );
        let report = run_report(&payload);
        assert_eq!(report.status, RunStatus::BudgetExceeded, "budget {budget}");
        assert_eq!(
            report.instructions_executed,
            executed_after(sleeps),
            "budget {budget}"
        );
        assert_eq!(device.hal().calls, sleeps, "budget {budget}");
    }

    // A budget no sleep's return reaches lets the program finish.
    let mut device = device();
    upload(&mut device, &sleeper_module(), "sleeper");
    let payload = expect_type(
        &mut device,
        &run_frame(0, executed_after(SLEEPS) + 1),
        MessageType::RUN_REPORT,
        "foreground run to the end",
    );
    let report = run_report(&payload);
    assert_eq!(report.status, RunStatus::Halted);
    assert_eq!(report.instructions_executed, executed_after(SLEEPS) + 1);
    assert_eq!(device.hal().calls, SLEEPS);
}

/// A `RESET_VM` whose release succeeds ends a paused background run, as
/// `STOP` does: the reset forgets the run's cursor along with its handles,
/// so the next poll has nothing to resume and the program never sleeps
/// again.
#[test]
fn reset_vm_between_polls_ends_the_run() {
    let mut device = device();
    start(&mut device);
    device.poll_background(1).expect("slice").expect("running");
    assert_eq!(device.hal().calls, 2);

    let payload = expect_type(
        &mut device,
        &request(MessageType::RESET_VM, 60, &[]),
        MessageType::RESET_VM,
        "reset between polls",
    );
    assert!(payload.is_empty(), "a clean reset is the empty answer");
    assert!(!device.is_background_running());
    assert_eq!(device.poll_background(u32::MAX).expect("idle"), None);
    assert_eq!(device.hal().calls, 2, "nothing sleeps after RESET_VM");

    assert_still_usable(&mut device, "after the reset sleeper");
}
