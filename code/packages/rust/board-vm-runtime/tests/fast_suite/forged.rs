//! BVM25 verification 3, containment: what words nobody translated can do.
//!
//! Three claims are kept apart, as the specification keeps them. An image the
//! check **accepts** ends, and calls only what the module calls; an image
//! that breaks a rule is **refused**; and a cache the check never saw is
//! memory safe, uses only live handles of the right kind and calls only what
//! the board can.

use std::collections::BTreeSet;

use board_vm_asm::Assembler;
use board_vm_ir::signature::call_signature;
use board_vm_ir::{Op, *};
use board_vm_runtime::fast::check::{check, CheckError, CheckWorkspace};
use board_vm_runtime::fast::model::{FastBoard, Refusal, Slice};
use board_vm_runtime::fast::{op, ImageKey, Workspace};
use board_vm_runtime::{RunEnd, Runtime};

use super::check::well_formed;
use super::common::*;

fn ops(asm: &mut Assembler, list: &[Op]) {
    for &op in list {
        asm.op(op);
    }
}

/// `for counter in (1..=turns).rev() { body }`.
fn repeat(asm: &mut Assembler, counter: u8, turns: u16, body: impl FnOnce(&mut Assembler)) {
    ops(asm, &[Op::PushU16(turns), Op::LocalSet(counter)]);
    let top = asm.label();
    asm.bind(top);
    body(asm);
    ops(
        asm,
        &[
            Op::LocalGet(counter),
            Op::PushU8(1),
            Op::SubU32,
            Op::LocalSet(counter),
            Op::LocalGet(counter),
            Op::NezU32,
        ],
    );
    asm.jump_if_true(top);
}

fn open(asm: &mut Assembler, pin: u8) {
    ops(asm, &[Op::PushU8(pin), Op::PushU8(1), call(CAP_GPIO_OPEN)]);
}

/// A program using every shape of operation the checker has rules for.
fn busy_program() -> Vec<u8> {
    module_of(0, |asm| {
        ops(asm, &[Op::PushU32(100_000), Op::LocalSet(0)]);
        open(asm, 2);
        asm.op(Op::LocalSet(6));
        repeat(asm, 5, 3, |asm| {
            ops(asm, &[Op::LocalGet(6), Op::PushTrue, call(CAP_GPIO_WRITE)]);
            ops(asm, &[Op::LocalGet(6), call(CAP_GPIO_READ), Op::Drop]);
            ops(asm, &[Op::PushU8(3), call(CAP_TIME_SLEEP_MS)]);
            ops(asm, &[call(CAP_TIME_NOW_MS), Op::LocalSet(1)]);
            ops(asm, &[Op::LocalGet(1), Op::PushU32(70_000), Op::Swap]);
            ops(asm, &[call(CAP_RTC_SET), call(CAP_RTC_SET)]);
            ops(asm, &[Op::PushU8(0), Op::LocalGet(0), Op::PushU8(80)]);
            asm.op(call(CAP_NETWORK_TCP_OPEN));
            ops(asm, &[Op::Dup, Op::PushU8(1), call(CAP_NETWORK_TCP_WRITE)]);
            asm.op(call(CAP_NETWORK_TCP_CLOSE));
        });
        ops(asm, &[Op::LocalGet(6), call(CAP_GPIO_CLOSE)]);
        ops(asm, &[Op::LocalGet(1), Op::ReturnTop]);
    })
}

fn verdict(words: &[u32], bytes: &[u8]) -> Result<(), CheckError> {
    check(
        &parse(bytes),
        caps(),
        port(),
        words,
        &mut CheckWorkspace::new(),
    )
}

/// The other shapes: bytes arguments, a swap of computed values, a call with
/// no result and no arguments, and a sleep that ends the program.
fn other_shapes() -> Vec<u8> {
    module_of(0, |asm| {
        ops(asm, &[Op::PushU8(0), call(CAP_I2C_OPEN), Op::LocalSet(6)]);
        repeat(asm, 5, 3, |asm| {
            ops(asm, &[Op::LocalGet(6), Op::PushU8(80)]);
            asm.op(Op::PushBytes { offset: 1, len: 3 });
            asm.op(call(CAP_I2C_WRITE));
            ops(asm, &[Op::LocalGet(5), Op::LocalGet(5), Op::PushU8(1)]);
            ops(
                asm,
                &[Op::AddU32, Op::Swap, call(CAP_RTC_SET), call(CAP_RTC_SET)],
            );
            asm.op(call(CAP_WATCHDOG_KICK));
        });
        ops(asm, &[Op::PushU8(1), call(CAP_TIME_SLEEP_MS)]);
    })
}

/// Every single-field change of every word of real images.
///
/// Each byte of each word takes every other value. The check must refuse
/// exactly the changes that break a rule, as [`well_formed`] states them; an
/// accepted change (another slot, another constant) is then run, and must end
/// and call only what the module calls.
#[test]
fn every_single_field_mutation_that_breaks_a_rule_is_refused() {
    let mut programs = vec![busy_program(), other_shapes()];
    // Generated programs, kept while they add an operation code.
    let mut seen = BTreeSet::new();
    let mut bench = Bench::new();
    for seed in 0..400 {
        let Some(bytes) = generate(seed) else {
            continue;
        };
        let Ok((_, words)) = bench.translate(&parse(&bytes)) else {
            continue;
        };
        let new: Vec<u8> = op_codes(&words)
            .into_iter()
            .filter(|code| seen.insert(*code))
            .collect();
        if !new.is_empty() {
            programs.push(bytes);
        }
    }
    let (mut refused, mut accepted) = (0u64, 0u64);
    let mut workspace = CheckWorkspace::new();
    for bytes in programs {
        let module = parse(&bytes);
        let (info, words) = bench.translate(&module).expect("an image");
        assert_eq!(verdict(&words, &bytes), Ok(()));
        assert!(well_formed(&module, caps(), &words));
        let mut needed = [0u16; 64];
        let count = collect_required_capabilities(&module, &mut needed).unwrap();
        // A cache just large enough keeps the sweep quick.
        let size = (usize::from(info.words) + 3).next_power_of_two();
        let words = words[..size].to_vec();
        assert_eq!(verdict(&words, &bytes), Ok(()));
        let mut mutant = words.clone();
        for index in 0..usize::from(info.words) + 2 {
            for field in 0..4 {
                for value in 0..=255u8 {
                    let mut fields = words[index].to_le_bytes();
                    if fields[field] == value {
                        continue;
                    }
                    fields[field] = value;
                    mutant[index] = u32::from_le_bytes(fields);
                    let verdict = check(&module, caps(), port(), &mutant, &mut workspace);
                    assert_eq!(
                        verdict.is_ok(),
                        well_formed(&module, caps(), &mutant),
                        "word {index} field {field} = {value}: {verdict:?}{}",
                        listing(&words)
                    );
                    if verdict.is_err() {
                        refused += 1;
                        continue;
                    }
                    accepted += 1;
                    // Run a sample of the accepted ones.
                    if value % 16 == 1 {
                        let (outcome, events) = run_unchecked(&mutant, &module, RunEnd::FOREGROUND);
                        assert_ne!(outcome, Err(Refusal::DidNotEnd), "word {index}");
                        for event in events {
                            assert!(
                                allowed_ids(event.0)
                                    .iter()
                                    .any(|id| needed[..count].contains(id)),
                                "word {index} field {field}: {event:?}"
                            );
                        }
                    }
                }
                mutant[index] = words[index];
            }
        }
    }
    println!("refused {refused}, accepted {accepted}");
    assert!(refused > 100_000 && accepted > 1_000);
}

// ---------------------------------------------------------------------------
// A board that can do less than the words ask
// ---------------------------------------------------------------------------

/// GPIO, time, I2C and UART, and nothing else.
fn small_board() -> CapabilitySet {
    CapabilitySet::blink_mvp().with_i2c().with_uart()
}

/// One operation that decodes, with fields chosen so that it often does
/// something: slots 0..6 hold pins, modes and whatever handles were opened.
fn forged_operation(rng: &mut Rng, ids: &[u16], words: &mut Vec<u32>) {
    let slot = |rng: &mut Rng| rng.below(6) as u8;
    let w = op::word;
    let (a, b) = (slot(rng), slot(rng));
    match rng.below(10) {
        0 => words.push(w(op::LOADK, a, rng.below(6) as u8, 0)),
        1 => words.extend([w(op::GPIO_OPEN, a, b, 1), u32::from(slot(rng))]),
        2 => words.push(w(op::GPIO_WRITE, a, b, 1)),
        3 => words.push(w(op::GPIO_READ, a, b, 1)),
        4 => words.extend([w(op::GPIO_CLOSE, a, b, 1), rng.next() as u32 & 3]),
        5 => words.push(w(op::MOV, a, b, 0)),
        _ => {
            let id = ids[rng.below(ids.len() as u64) as usize];
            let row = call_signature(id).expect("listed");
            let mut flags = op::BRIDGE_CHECK_POINT;
            if row.result.is_some() {
                flags |= op::BRIDGE_HAS_RESULT;
            }
            if row.closes_handle {
                flags |= op::BRIDGE_CLOSES;
            }
            words.push(w(op::BRIDGE, a, flags, 1));
            words.push(u32::from(id) | (row.operands.len() as u32) << 16);
            for &accepted in row.operands {
                let tag = [
                    op::TAG_HANDLE,
                    op::TAG_U8,
                    op::TAG_U16,
                    op::TAG_U32,
                    op::TAG_BOOL,
                ]
                .into_iter()
                .find(|&tag| accepted.contains(tag_set(tag)));
                match tag {
                    Some(tag) => words.push(u32::from(tag) | u32::from(slot(rng)) << 8),
                    None => words.push(u32::from(op::TAG_BYTES) | 2 << 24),
                }
            }
            if row.closes_handle {
                words.extend([rng.next() as u32 & 0x3F, 0]);
            }
        }
    }
}

fn tag_set(tag: u8) -> board_vm_ir::signature::TypeSet {
    use board_vm_ir::signature::TypeSet;
    match tag {
        op::TAG_BOOL => TypeSet::BOOL,
        op::TAG_U8 => TypeSet::U8,
        op::TAG_U16 => TypeSet::U16,
        op::TAG_U32 => TypeSet::U32,
        _ => TypeSet::HANDLE,
    }
}

/// Words that decode but were never checked, on a board that lacks most of
/// what they ask for. Nothing outside the board's capabilities reaches the
/// HAL, and every token it is given is a live one of the right kind.
#[test]
fn unchecked_words_reach_only_the_boards_capabilities_with_live_handles() {
    let ids: Vec<u16> = (0..=0x60)
        .filter(|&id| call_signature(id).is_some())
        .collect();
    let bytes = module_of(0, |asm| {
        let top = asm.label();
        asm.bind(top).jump(top);
    });
    let module = parse(&bytes);
    let board_caps = small_board();
    let key = ImageKey {
        capabilities: board_caps,
        ..a_key()
    };
    let mut rng = Rng::new(21);
    let mut reached = BTreeSet::new();
    let mut workspace = Box::new(Workspace::new());
    for round in 0..30_000 {
        // Pins and modes in slots 0..6, then the random operations.
        let mut words: Vec<u32> = (0..6)
            .map(|slot| op::word(op::LOADK, slot, rng.below(3) as u8 + 1, 0))
            .collect();
        for _ in 0..12 {
            forged_operation(&mut rng, &ids, &mut words);
        }
        words.push(op::word(op::HALT, 1, 0, 0));
        words.resize(256, u32::from(op::TRAP));
        let mut cache = vec![0; words.len()];
        let mut board = FastBoard::new(&mut cache);
        board.load_unchecked(&words, key, an_info());
        board.step_bound = Some(1_000);
        let mut vm: Vm = Runtime::new(Rec {
            board: Some(board_caps),
            ..Rec::default()
        });
        let end = RunEnd {
            background: round % 2 == 0,
            keep: false,
        };
        // Most rounds fault: a stale handle, a refused capability. Only what
        // reaches the HAL matters here.
        let _ = board
            .run(
                &mut vm,
                &module,
                &mut workspace,
                Slice::instructions(100),
                end,
            )
            .expect("the image is taken as it is");
        let _ = vm.release_all();
        let hal = vm.hal();
        assert_eq!(hal.bad_tokens, [], "round {round}{}", listing(&words));
        for event in &hal.events {
            assert!(
                allowed_ids(event.0)
                    .iter()
                    .any(|&id| board_caps.supports(id)),
                "round {round}: {event:?}{}",
                listing(&words)
            );
            reached.insert(event.0);
        }
    }
    println!("reached {reached:?}");
    // The words did get through to the HAL, handles included.
    for event in [
        "open",
        "write",
        "read",
        "close",
        "i2c.write_u8",
        "uart.write",
    ] {
        assert!(
            reached.contains(event),
            "{event} never reached: {reached:?}"
        );
    }
}
