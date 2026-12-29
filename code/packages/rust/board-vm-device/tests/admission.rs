//! # Who may call what: advertised AND supported
//!
//! BVM03 "Callable capabilities and admission".  The descriptor is what the
//! board told the host; the HAL set is what the firmware can do.  A program may
//! call an id only if it is in both, and a refusal must cost the hardware
//! nothing and the endpoint nothing.

mod common;

use board_vm_device::{
    BoardVmDevice, DeviceDescriptor, BLINK_MVP_CAPABILITIES, BLINK_MVP_WITH_PWM_CAPABILITIES,
    ERROR_INVALID_BYTECODE,
};
use board_vm_ir::{CapabilitySet, Op, CAP_PWM_WRITE};
use board_vm_protocol::*;
use common::*;

fn pwm() -> CapabilitySet {
    CapabilitySet::blink_mvp().with_pwm()
}

/// A device whose descriptor and HAL abilities are chosen independently.
fn board(advertised: &'static [CapabilityDescriptor<'static>], hal: CapabilitySet) -> Device {
    let mut descriptor = DeviceDescriptor::blink_mvp("fake-board", 1);
    descriptor.capabilities = advertised;
    descriptor.supports_store_program = true;
    BoardVmDevice::new(
        descriptor,
        FakeBoard {
            capabilities: Some(hal),
            ..FakeBoard::default()
        },
    )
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
fn advertised_and_supported_is_admitted() {
    let mut device = board(&BLINK_MVP_WITH_PWM_CAPABILITIES, pwm());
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
fn either_half_alone_is_refused_and_names_the_call() {
    for (ctx, advertised, hal) in [
        (
            "advertised, not supported",
            &BLINK_MVP_WITH_PWM_CAPABILITIES[..],
            CapabilitySet::blink_mvp(),
        ),
        (
            "supported, not advertised",
            &BLINK_MVP_CAPABILITIES[..],
            pwm(),
        ),
    ] {
        let mut device = board(advertised, hal);
        let refusal = expect_refused(&mut device, &pwm_module(), ctx);
        assert_eq!(refusal, (ERROR_INVALID_BYTECODE, 6), "{ctx}");
        // The endpoint is not poisoned: an honest program uploads and runs.
        assert_still_usable(&mut device, ctx);
    }
}

#[test]
fn an_empty_descriptor_refuses_every_call() {
    let mut device = board(&[], pwm());
    for (ctx, program) in [("pwm", pwm_module()), ("blink", blink_module())] {
        let (code, _) = expect_refused(&mut device, &program, ctx);
        assert_eq!(code, ERROR_INVALID_BYTECODE, "{ctx}");
    }
    // A program that asks for nothing still runs: the rule is about calls.
    upload(
        &mut device,
        &module(0, 8, &assemble(&[Op::Halt]), &[]),
        "no calls",
    );
    expect_type(
        &mut device,
        &run_frame(0, 10),
        MessageType::RUN_REPORT,
        "halt",
    );
    assert_eq!(device.hal().calls, 0);
}

/// A descriptor entry without the bytecode-callable flag offers nothing to
/// bytecode, whatever its id.
#[test]
fn a_non_callable_descriptor_entry_does_not_grant_the_id() {
    const FEATURE: [CapabilityDescriptor<'static>; 1] = [CapabilityDescriptor {
        id: CAP_PWM_WRITE,
        version: 1,
        flags: CAP_FLAG_PROTOCOL_FEATURE,
        name: "pwm.write",
    }];
    let mut device = board(&FEATURE, pwm());
    let (code, _) = expect_refused(&mut device, &pwm_module(), "feature flag");
    assert_eq!(code, ERROR_INVALID_BYTECODE);
}

/// Skipping over the call at run time does not make it admissible, and the
/// short `CALL_U8` form is checked like `CALL_U16`.
#[test]
fn unreachable_and_short_form_calls_are_checked_too() {
    let code = assemble(&[Op::Halt, Op::CallU8(CAP_PWM_WRITE as u8)]);
    // Static stack checking is linear, so feed the dead call its operands.
    let mut fed = assemble(&[Op::PushU16(2), Op::PushU16(1)]);
    fed.extend(code);
    let mut device = board(&BLINK_MVP_CAPABILITIES, pwm());
    let (code, _) = expect_refused(&mut device, &module(0, 8, &fed, &[]), "dead call_u8");
    assert_eq!(code, ERROR_INVALID_BYTECODE);
}

/// The HAL can lose an ability after PROGRAM_END (a probe fails, a module is
/// unplugged).  A program that was admitted then is neither persisted nor run.
#[test]
fn a_loaded_program_is_rechecked_before_store_and_run() {
    let mut device = board(&BLINK_MVP_WITH_PWM_CAPABILITIES, pwm());
    upload(&mut device, &pwm_module(), "pwm");
    device.hal_mut().capabilities = Some(CapabilitySet::blink_mvp());
    for frame in [
        store_frame(),
        run_frame(0, 100),
        run_frame(RUN_FLAG_BACKGROUND_RUN, 100),
    ] {
        let payload = expect_type(&mut device, &frame, MessageType::ERROR, "lost pwm");
        assert_eq!(
            decode_error_payload(&payload).unwrap().code,
            ERROR_INVALID_BYTECODE
        );
    }
    assert_eq!(device.hal().calls, 0);
    assert_eq!(device.poll_background(100), Ok(None));

    device.hal_mut().capabilities = Some(pwm());
    expect_type(
        &mut device,
        &store_frame(),
        MessageType::STORE_PROGRAM,
        "back",
    );
    assert_eq!(device.hal().stored, 1);
}
