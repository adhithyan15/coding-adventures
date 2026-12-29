//! # What a board refuses before anything runs
//!
//! BVM22a, step 3.1c: what a board can run is a constant of its HAL
//! (`BoardHal::FEATURES`). A program with a call the set lacks is refused at
//! `PROGRAM_END`, and a refusal costs the hardware nothing and the endpoint
//! nothing.

mod common;

use board_vm_device::{BoardVmDevice, DeviceDescriptor, ERROR_INVALID_BYTECODE};
use board_vm_ir::{Feature, FeatureSet, Op, CAP_PWM_WRITE};
use board_vm_protocol::*;
use common::*;

const WITH_PWM: u64 = FeatureSet::blink_mvp().with(Feature::Pwm).bits();

/// A device over a board with the set `BITS`, which may store programs.
fn board<const BITS: u64>() -> Device<BITS> {
    let mut descriptor = DeviceDescriptor::blink_mvp("fake-board", 1);
    descriptor.supports_store_program = true;
    BoardVmDevice::new(descriptor, FakeHal::of_set(FakeBoardModel::default()))
}

/// The two pushes are 3 bytes each, so the `CALL_U16` sits at offset 6.
fn pwm_module() -> Vec<u8> {
    let code = assemble(&[
        Op::PushU16(2),
        Op::PushU16(128),
        Op::CallU16(CAP_PWM_WRITE),
        Op::Halt,
    ]);
    module(0, 8, &code, &[])
}

/// Upload and expect PROGRAM_END to be refused with nothing having happened.
fn expect_refused(device: &mut Device, program: &[u8], ctx: &str) -> (u16, u32) {
    let calls = device.hal().calls;
    let frames = upload_frames(program);
    let (end, setup) = frames.split_last().unwrap();
    for frame in setup {
        send(device, frame).expect(ctx);
    }
    let payload = expect_type(device, end, MessageType::ERROR, ctx);
    for flags in [0, RUN_FLAG_BACKGROUND_RUN] {
        expect_type(device, &run_frame(flags, 100), MessageType::ERROR, ctx);
    }
    expect_type(device, &store_frame(), MessageType::ERROR, ctx);
    assert_eq!(device.loaded_program_id(), None, "{ctx}");
    assert_eq!(device.hal().calls, calls, "{ctx}: hardware was touched");
    assert_eq!(device.hal().stored, 0, "{ctx}");
    let error = decode_error_payload(&payload).unwrap();
    assert_eq!(
        error.message, "capability not callable on this board",
        "{ctx}"
    );
    (error.code, error.bytecode_offset)
}

#[test]
fn a_call_the_board_has_is_admitted() {
    let mut device = board::<WITH_PWM>();
    upload(&mut device, &pwm_module(), "pwm");
    expect_type(
        &mut device,
        &run_frame(0, 100),
        MessageType::RUN_REPORT,
        "run",
    );
    assert_eq!(device.hal().effects, 1);
}

#[test]
fn a_call_the_board_lacks_is_refused_and_named() {
    let mut device = board::<FROM_MODEL>();
    let refusal = expect_refused(&mut device, &pwm_module(), "no pwm");
    assert_eq!(refusal, (ERROR_INVALID_BYTECODE, 6));
    // The endpoint is not poisoned: an honest program uploads and runs.
    assert_still_usable(&mut device, "no pwm");
}

/// Skipping over the call at run time does not make it admissible, and the
/// short `CALL_U8` form is checked like `CALL_U16`.
#[test]
fn unreachable_and_short_form_calls_are_checked_too() {
    let code = assemble(&[Op::Halt, Op::CallU8(CAP_PWM_WRITE as u8)]);
    // Static stack checking is linear, so feed the dead call its operands.
    let mut fed = assemble(&[Op::PushU16(2), Op::PushU16(1)]);
    fed.extend(code);
    let mut device = board::<FROM_MODEL>();
    let (code, _) = expect_refused(&mut device, &module(0, 8, &fed, &[]), "dead call_u8");
    assert_eq!(code, ERROR_INVALID_BYTECODE);
}
