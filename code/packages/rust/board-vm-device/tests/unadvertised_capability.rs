//! # Admission must honour the *advertised* capability list
//!
//! The device tells the host what it can do through its descriptor.  Here the
//! descriptor is the blink MVP list, which has no `pwm.write`, while the HAL
//! underneath happens to support PWM.  A program calling it must be refused.
//! BVM03 "Callable capabilities and admission": a program may call only what
//! is both advertised and supported.

mod common;

use board_vm_ir::{CapabilitySet, Op, CAP_PWM_WRITE};
use board_vm_protocol::MessageType;
use common::*;

#[test]
fn a_capability_the_descriptor_does_not_advertise_is_refused() {
    let mut device = device_with(FakeBoard {
        capabilities: Some(CapabilitySet::blink_mvp().with_pwm()),
        ..FakeBoard::default()
    });
    assert!(
        device
            .descriptor()
            .capabilities
            .iter()
            .all(|c| c.id != CAP_PWM_WRITE),
        "premise: pwm.write is not advertised"
    );
    let code = assemble(&[
        Op::PushU16(2),
        Op::PushU16(128),
        Op::CallU16(CAP_PWM_WRITE),
        Op::Halt,
    ]);
    let frames = upload_frames(&module(0, 8, &code, &[]));
    let (end, setup) = frames.split_last().unwrap();
    for frame in setup {
        send(&mut device, frame).expect("upload");
    }
    let (kind, _) = send(&mut device, end).expect("PROGRAM_END");
    let _ = send(&mut device, &run_frame(1, 100));
    assert!(
        kind == MessageType::ERROR && device.hal().effects == 0,
        "a program calling unadvertised capability \
         {CAP_PWM_WRITE:#06x} was admitted (PROGRAM_END answered {kind:?}) and reached the \
         hardware {} time(s)",
        device.hal().effects
    );
}
