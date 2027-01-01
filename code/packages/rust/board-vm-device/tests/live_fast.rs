//! Exercise the live opt-in through ordinary, CRC-checked wire requests.

#![cfg(feature = "fast-form")]

mod common;

use std::sync::atomic::{AtomicU32, Ordering};

use board_vm_device::{BoardVmDevice, DeviceDescriptor, ERROR_INVALID_PROGRAM};
use board_vm_ir::{Op, CAP_GPIO_OPEN, CAP_GPIO_WRITE};
use board_vm_protocol::*;
use board_vm_runtime::{fast::RanIn, HalError};
use common::*;

const TRANSLATION_CYCLES: u32 = 29;
static CYCLES: AtomicU32 = AtomicU32::new(u32::MAX - 10);

fn cycle_count() -> u32 {
    CYCLES.fetch_add(TRANSLATION_CYCLES, Ordering::Relaxed)
}

fn loop_for(pin: u16) -> Vec<u8> {
    let ops = [
        Op::PushU16(pin),
        Op::PushU8(1),
        Op::CallU16(CAP_GPIO_OPEN),
        Op::Dup,
        Op::PushTrue,
        Op::CallU16(CAP_GPIO_WRITE),
        Op::PushFalse,
        Op::JumpIfTrueS8(-3),
        Op::Halt,
    ];
    module(0, 16, &assemble(&ops), &[])
}

fn fixture<'a>(words: &'a mut [u32], clock: Option<fn() -> u32>) -> BorrowedDevice<'a> {
    let descriptor = DeviceDescriptor::blink_mvp("fake-board", 0x1234);
    let mut device = BoardVmDevice::new(descriptor, FakeBoard::default());
    device.attach_fast_cache(words, clock);
    device
}

fn run_without_keep(device: &mut BorrowedDevice<'_>, route: RanIn) {
    let report = expect_type(device, &run_frame(0, 100), MessageType::RUN_REPORT, "run");
    assert_eq!(
        decode_run_report_header(&report).unwrap().0.status,
        RunStatus::Halted
    );
    assert_eq!(device.runtime().ran_in(), Some(route));
    assert!(device.hal().open.is_empty());
    assert_eq!(device.runtime().stack_depth(), 0);
}

#[test]
fn live_translation_is_bound_to_each_successful_upload() {
    let mut cache = [0; 64];
    let mut device = fixture(&mut cache, Some(cycle_count));
    assert_eq!(device.last_translation_cycles(), None);
    upload(&mut device, &loop_for(2), "first");
    assert_eq!(device.last_translation_cycles(), Some(TRANSLATION_CYCLES));
    assert_eq!(device.hal().effects, 0, "upload must not touch a pin");
    run_without_keep(&mut device, RanIn::Fast);
    run_without_keep(&mut device, RanIn::Fast);
    assert_eq!(device.hal().opened, [2, 2]);
    assert_eq!(device.last_translation_cycles(), Some(TRANSLATION_CYCLES));

    // Reuse the public program ID with different bytes. During the upload
    // neither program may run, and after it only the new pin may open.
    let replacement = loop_for(4);
    let frames = upload_frames(&replacement);
    expect_type(
        &mut device,
        &frames[0],
        MessageType::PROGRAM_BEGIN,
        "replace",
    );
    assert_eq!(device.last_translation_cycles(), None);
    let refused = expect_type(
        &mut device,
        &run_frame(0, 100),
        MessageType::ERROR,
        "upload open",
    );
    assert_eq!(
        decode_error_payload(&refused).unwrap().code,
        ERROR_INVALID_PROGRAM
    );
    assert_eq!(device.hal().opened, [2, 2]);
    let mut corrupted = replacement.clone();
    corrupted[0] ^= 1;
    expect_type(
        &mut device,
        &chunk_frame(0, &corrupted),
        MessageType::PROGRAM_CHUNK,
        "corrupted bytes",
    );
    expect_type(&mut device, &end_frame(), MessageType::ERROR, "invalid CRC");
    assert_eq!(device.last_translation_cycles(), None);
    assert_eq!(device.hal().opened, [2, 2]);
    for frame in &frames[1..] {
        let kind = decode_frame(frame).unwrap().message_type;
        expect_type(&mut device, frame, kind, "replacement");
    }
    assert_eq!(device.last_translation_cycles(), Some(TRANSLATION_CYCLES));
    run_without_keep(&mut device, RanIn::Fast);
    assert_eq!(device.hal().opened, [2, 2, 4]);

    // A refused fast translation keeps the ordinary stack run available.
    upload(&mut device, &blink_module(), "stack fallback");
    assert_eq!(device.last_translation_cycles(), Some(TRANSLATION_CYCLES));
    run_without_keep(&mut device, RanIn::Stack(None));
    assert_eq!(device.hal().opened, [2, 2, 4, 2]);
}

#[test]
fn fast_wire_runs_keep_the_entry_and_fault_teardown_contracts() {
    let mut cache = [0; 64];
    let mut device = fixture(&mut cache, None);
    upload(&mut device, &loop_for(2), "loop");
    assert_eq!(device.last_translation_cycles(), None);
    expect_type(
        &mut device,
        &run_frame(RUN_FLAG_KEEP_HANDLES_AFTER_RUN, 100),
        MessageType::RUN_REPORT,
        "keep",
    );
    assert_eq!(device.runtime().ran_in(), Some(RanIn::Fast));
    assert_eq!(device.runtime().stack_depth(), 1);
    let effects = device.hal().effects;
    let refused = expect_type(
        &mut device,
        &run_frame(0, 100),
        MessageType::ERROR,
        "entry depth",
    );
    assert_eq!(
        decode_error_payload(&refused).unwrap().code,
        ERROR_INVALID_PROGRAM
    );
    assert_eq!(device.hal().effects, effects);
    assert_eq!(device.runtime().ran_in(), None);
    assert_eq!(device.runtime().stack_depth(), 1);

    expect_type(&mut device, &stop_frame(), MessageType::RUN_REPORT, "stop");
    assert!(device.hal().open.is_empty());
    let first_write = device.hal().calls + 2;
    device.hal_mut().fail_at = Some((first_write, HalError::BoardFault));
    expect_type(
        &mut device,
        &run_frame(0, 100),
        MessageType::ERROR,
        "GPIO fault",
    );
    assert_eq!(device.runtime().ran_in(), Some(RanIn::Fast));
    assert!(device.hal().open.is_empty());
    assert_eq!(device.runtime().stack_depth(), 0);
    run_without_keep(&mut device, RanIn::Fast);
}

#[test]
fn a_time_budget_or_background_request_uses_the_stack() {
    let mut cache = [0; 64];
    let mut device = fixture(&mut cache, None);
    upload(&mut device, &loop_for(2), "loop");
    run_without_keep(&mut device, RanIn::Fast);
    let mut payload = [0u8; 32];
    let len = encode_run_request(
        &RunRequest {
            program_id: PROGRAM_ID,
            flags: 0,
            instruction_budget: 100,
            time_budget_ms: 1,
        },
        &mut payload,
    )
    .unwrap();
    let timed = request(MessageType::RUN, 6, &payload[..len]);
    expect_type(&mut device, &timed, MessageType::RUN_REPORT, "time budget");
    assert_eq!(device.runtime().ran_in(), Some(RanIn::Stack(None)));
    let background = run_frame(RUN_FLAG_BACKGROUND_RUN, 100);
    expect_type(
        &mut device,
        &background,
        MessageType::RUN_REPORT,
        "background",
    );
    assert_eq!(device.runtime().ran_in(), Some(RanIn::Stack(None)));
}
