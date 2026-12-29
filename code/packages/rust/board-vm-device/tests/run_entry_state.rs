//! # P2 on the wire: a RUN starts at the validated depth or is refused
//!
//! BVM22, "Run entry state". The runtime refuses to start a new run unless
//! the operand stack is at the module's entry depth (0, or 1 for a module
//! flagged `FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES`); see the runtime's own
//! `tests/run_entry_state.rs` for the property over every way a run ends.
//! This file checks what the device makes of it:
//!
//! | RUN                                        | answer                                  |
//! |--------------------------------------------|-----------------------------------------|
//! | at the entry depth, or with the reset flag | `RUN_REPORT`                            |
//! | anywhere else                              | `ERROR` `InvalidProgram`, no offset, and nothing else changed (but see below) |
//!
//! Only a run that halted with the keep flag leaves a stack behind (BVM22's
//! release table); a halt without it, a fault and a foreground budget stop
//! release everything. A RUN first discards a paused background run, and
//! the discard releases it, so the depth a RUN sees is then 0. A
//! reset-flagged RUN likewise releases and resets before the check. Neither
//! is undone by a refusal: those are the two exceptions to "nothing else
//! changed" (BVM22, "Run entry state").
//!
//! A module flagged for persistent handles is therefore never started on the
//! live device: uploading it empties the stack (`PROGRAM_BEGIN` releases
//! everything), and only an earlier run of that same module could hand it the
//! value it needs. Before the rule it ran on an empty stack and underflowed
//! where it used the handle it was promised.
//!
//! The sequence test uses programs that cannot fail for any reason but the
//! stack: integers only, no HAL calls, no locals. So every `ERROR` to a RUN
//! that the rule lets start would be a stack error, which P2 forbids.

mod common;

use board_vm_device::ERROR_INVALID_PROGRAM;
use board_vm_ir::{validate, CapabilitySet, Module, Op, FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES};
use board_vm_protocol::*;
use common::*;

const STACK: u8 = 16;

fn entry_depth(flags: u8) -> usize {
    usize::from(flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0)
}

/// A random program over the stack and `u32` instructions only.
fn integer_program(rng: &mut Rng) -> Vec<u8> {
    let count = 1 + rng.below(10);
    let mut ops = Vec::new();
    for _ in 0..count {
        ops.push(match rng.below(11) {
            0 => Op::Halt,
            1 => Op::Nop,
            2 | 3 => Op::PushU32(rng.below(9) as u32),
            4 => Op::Dup,
            5 => Op::Drop,
            6 => Op::Swap,
            7 => Op::Over,
            8 => Op::AddU32,
            9 => Op::XorU32,
            _ => Op::ReturnTop,
        });
    }
    // A loop at the end, so some runs are cut by their budget.
    if rng.below(3) == 0 {
        ops.push(Op::Nop);
        ops.push(Op::JumpS8(-3));
    }
    assemble(&ops)
}

/// A validated module: what PROGRAM_END would accept.
fn admitted(rng: &mut Rng) -> (u8, Vec<u8>) {
    loop {
        let flags = if rng.below(3) == 0 {
            FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES
        } else {
            0
        };
        let code = integer_program(rng);
        let candidate = Module {
            flags,
            max_stack: STACK,
            code: &code,
            const_pool: &[],
        };
        if validate(&candidate, CapabilitySet::blink_mvp(), STACK).is_ok() {
            return (flags, module(flags, STACK, &code, &[]));
        }
    }
}

fn refusal(payload: &[u8]) -> Option<(u16, u32)> {
    decode_error_payload(payload)
        .ok()
        .map(|error| (error.code, error.bytecode_offset))
}

#[test]
fn p2_every_run_on_the_wire_starts_at_its_entry_depth_or_is_refused() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let (mut refused, mut started, mut flagged_started) = (0, 0, 0);
    for sequence in 0..400 {
        let mut device = device();
        let mut flags = 0;
        let mut loaded = false;
        for step in 0..14 {
            let ctx = format!("sequence {sequence}, step {step}");
            match rng.below(8) {
                0 | 1 => {
                    let (module_flags, program) = admitted(&mut rng);
                    upload(&mut device, &program, &ctx);
                    flags = module_flags;
                    loaded = true;
                }
                2 => {
                    expect_type(&mut device, &stop_frame(), MessageType::RUN_REPORT, &ctx);
                }
                3 => {
                    let _ = device.poll_background(20);
                }
                _ if loaded => {
                    let reset = rng.below(4) == 0;
                    let background = rng.below(3) == 0;
                    let keep = rng.below(2) == 0;
                    let run_flags = (u8::from(reset) * RUN_FLAG_RESET_VM_BEFORE_RUN)
                        | (u8::from(background) * RUN_FLAG_BACKGROUND_RUN)
                        | (u8::from(keep) * RUN_FLAG_KEEP_HANDLES_AFTER_RUN);
                    // The reset flag and the discard of a paused background
                    // run both release everything before the depth check.
                    let discards = device.is_background_running();
                    let depth = if reset || discards {
                        0
                    } else {
                        device.runtime().stack_depth()
                    };
                    let expect_refused = depth != entry_depth(flags);
                    let calls = device.hal().calls;
                    let depth_before = device.runtime().stack_depth();
                    let (kind, payload) =
                        send(&mut device, &run_frame(run_flags, 1 + rng.below(30) as u32))
                            .expect("RUN is answered");
                    if expect_refused {
                        refused += 1;
                        assert_eq!(kind, MessageType::ERROR, "{ctx}: started at depth {depth}");
                        assert_eq!(
                            refusal(&payload),
                            Some((ERROR_INVALID_PROGRAM, NO_BYTECODE_OFFSET)),
                            "{ctx}"
                        );
                        // A refusal changes nothing, with the two
                        // exceptions BVM22 writes down ("Run entry state"):
                        // the discard of a paused background run and the
                        // reset flag both release everything before the
                        // check, and the refusal does not undo them.
                        if !discards && !reset {
                            assert_eq!(
                                device.hal().calls,
                                calls,
                                "{ctx}: a refusal touched the HAL"
                            );
                            assert_eq!(device.runtime().stack_depth(), depth_before, "{ctx}");
                        } else {
                            assert_eq!(device.runtime().stack_depth(), 0, "{ctx}");
                        }
                        assert_eq!(device.loaded_program_id(), Some(PROGRAM_ID), "{ctx}");
                        assert!(!device.is_background_running(), "{ctx}");
                    } else {
                        started += 1;
                        flagged_started += usize::from(flags != 0);
                        assert_eq!(
                            kind,
                            MessageType::RUN_REPORT,
                            "{ctx}: a run at its entry depth failed: {:?}",
                            refusal(&payload)
                        );
                    }
                }
                _ => {}
            }
        }
    }
    assert!(refused > 200, "only {refused} refusals");
    assert!(started > 500, "only {started} started runs");
    // A consequence of the rule, recorded in BVM22: PROGRAM_BEGIN releases
    // everything and empties the stack, and a flagged module needs one value
    // handed over, which only an earlier run of the *same* loaded module could
    // leave, and that run would itself have needed one. So on the live device
    // a flagged module is always refused, never started below its depth.
    assert_eq!(flagged_started, 0, "a flagged module started on the device");
}

#[test]
fn a_refused_run_is_invalid_program_and_the_reset_flag_recovers() {
    let mut device = device();
    let leave_two = module(
        0,
        8,
        &assemble(&[Op::PushU8(1), Op::PushU8(2), Op::Halt]),
        &[],
    );
    upload(&mut device, &leave_two, "upload");
    // Without the keep flag the halt releases the stack: a second RUN runs.
    for _ in 0..2 {
        expect_type(
            &mut device,
            &run_frame(0, 100),
            MessageType::RUN_REPORT,
            "a run that keeps nothing",
        );
        assert_eq!(device.runtime().stack_depth(), 0);
    }
    expect_type(
        &mut device,
        &run_frame(RUN_FLAG_KEEP_HANDLES_AFTER_RUN, 100),
        MessageType::RUN_REPORT,
        "first run",
    );
    assert_eq!(device.runtime().stack_depth(), 2);

    for flags in [0, RUN_FLAG_BACKGROUND_RUN] {
        let payload = expect_type(
            &mut device,
            &run_frame(flags, 100),
            MessageType::ERROR,
            "refused",
        );
        let error = decode_error_payload(&payload).unwrap();
        assert_eq!(error.code, ERROR_INVALID_PROGRAM);
        assert_eq!(
            error.message,
            "entry stack depth 2, expected 0 \
             (a kept handle is still on the stack; reset first)"
        );
        assert_eq!(error.bytecode_offset, NO_BYTECODE_OFFSET);
        assert_eq!(
            device.runtime().stack_depth(),
            2,
            "the board does not clear the stack"
        );
    }

    // The host recovers with the reset flag (or RESET_VM).
    expect_type(
        &mut device,
        &run_frame(RUN_FLAG_RESET_VM_BEFORE_RUN, 100),
        MessageType::RUN_REPORT,
        "reset-flagged run",
    );
}

#[test]
fn a_background_slice_resumes_without_an_entry_check() {
    // Pushes, then loops for ever: every slice after the first resumes from
    // its own cursor on the stack it left, which is deeper than the entry
    // depth and must not be refused.
    let program = module(
        0,
        8,
        &assemble(&[Op::PushU8(1), Op::Nop, Op::JumpS8(-3)]),
        &[],
    );
    let mut device = device();
    upload(&mut device, &program, "upload");
    expect_type(
        &mut device,
        &run_frame(RUN_FLAG_BACKGROUND_RUN, 3),
        MessageType::RUN_REPORT,
        "first slice",
    );
    assert_eq!(device.runtime().stack_depth(), 1);
    for slice in 0..5 {
        let report = device
            .poll_background(4)
            .expect("a paused run resumes")
            .expect("a run is in progress");
        assert_eq!(report.status, RunStatus::Running, "slice {slice}");
    }
}
