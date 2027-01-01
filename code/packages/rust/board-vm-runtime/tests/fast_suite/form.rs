//! Directed tests for BVM25's fast form: each "no image" reason, each place
//! the translator does something clever, the handle rules, slicing, stale
//! images, and what a corrupted image can and cannot do (verification 1 to 5).
//!
//! The random programs are in `fast_differential.rs`.

use super::check::well_formed;
use super::common::*;
use board_vm_asm::Assembler;
use board_vm_ir::{Op, *};
use board_vm_runtime::fast::check::{check, CheckWorkspace};
use board_vm_runtime::fast::{
    form_of, next_counter, op, ImageInfo, ImageKey, ImageSlot, NoImage, Port, Workspace,
};
use board_vm_runtime::fast::{FastForm, ProgramId, RanIn};
use board_vm_runtime::{HalError, RunEnd, RunStatus, Runtime, RuntimeError, RuntimeErrorKind};
use board_vm_runtime::{RunCursor, SliceLimits};

// ---------------------------------------------------------------------------
// Small program builders
// ---------------------------------------------------------------------------

fn ops(asm: &mut Assembler, list: &[Op]) {
    for &op in list {
        asm.op(op);
    }
}

fn open(asm: &mut Assembler, pin: u8) {
    ops(asm, &[Op::PushU8(pin), Op::PushU8(1), call(CAP_GPIO_OPEN)]);
}

/// `for counter in (1..=turns).rev() { body }`, so the program has a loop.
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

fn looped(body: impl FnOnce(&mut Assembler)) -> Vec<u8> {
    module_of(0, |asm| repeat(asm, 5, 2, body))
}

/// Make an integer observable: `rtc.set` takes any integer.
fn observe_int(asm: &mut Assembler) {
    asm.op(call(CAP_RTC_SET));
}

fn reason(bytes: &[u8]) -> NoImage {
    Bench::new()
        .translate(&parse(bytes))
        .expect_err("expected no image")
}

fn translated(bytes: &[u8]) -> (ImageInfo, Vec<u32>) {
    Bench::new().translate(&parse(bytes)).expect("an image")
}

// ---------------------------------------------------------------------------
// Every "no image" reason
// ---------------------------------------------------------------------------

#[test]
fn straight_line_code_has_no_image() {
    let bytes = module_of(0, |asm| ops(asm, &[Op::PushU8(1), Op::Drop, Op::Halt]));
    assert_eq!(reason(&bytes), NoImage::NoLoop);
}

/// Verification 2's program: a forward conditional jump goes around the store
/// of local 0, and a later backward jump reaches the code that reads it.
#[test]
fn a_local_read_on_a_path_that_skips_its_store_has_no_image() {
    let bytes = module_of(0, |asm| {
        let later = asm.label();
        let head = asm.label();
        asm.op(Op::PushTrue).jump_if_true(later);
        ops(asm, &[Op::PushU8(1), Op::LocalSet(0)]);
        asm.bind(head);
        ops(
            asm,
            &[
                Op::LocalGet(0),
                Op::PushU8(1),
                Op::AddU32,
                Op::Drop,
                Op::Halt,
            ],
        );
        asm.bind(later).jump(head);
    });
    assert_eq!(reason(&bytes), NoImage::TypeMismatchPossible);
    let observed = run_stack(&parse(&bytes), Plan::budget(100));
    assert!(
        matches!(
            observed.reports[0],
            Err(RuntimeError {
                kind: RuntimeErrorKind::TypeMismatch,
                ..
            })
        ),
        "{observed:?}"
    );
}

#[test]
fn a_type_that_can_be_wrong_has_no_image() {
    let bytes = looped(|asm| ops(asm, &[Op::PushTrue, Op::PushU8(1), Op::AddU32, Op::Drop]));
    assert_eq!(reason(&bytes), NoImage::TypeMismatchPossible);
    // A constant argument outside its range.
    let bytes = looped(|asm| {
        ops(
            asm,
            &[Op::PushU8(2), Op::PushU8(4), call(CAP_GPIO_OPEN), Op::Drop],
        );
    });
    assert_eq!(reason(&bytes), NoImage::CallWouldFault);
}

/// Two paths that leave different stacks do not join.
#[test]
fn a_join_of_different_stacks_has_no_image() {
    let bytes = looped(|asm| {
        let other = asm.label();
        let end = asm.label();
        asm.op(Op::PushTrue).jump_if_false(other);
        asm.op(Op::PushU8(1)).jump(end);
        asm.bind(other).op(Op::PushTrue);
        asm.bind(end).op(Op::Drop);
    });
    assert_eq!(reason(&bytes), NoImage::TypeMismatchPossible);
}

/// Each block is reached only by a backward jump from the one after it, so
/// each pass learns of one more.
#[test]
fn blocks_found_one_per_pass_exceed_the_pass_limit() {
    let bytes = module_of(0, |asm| {
        let blocks: Vec<_> = (0..6).map(|_| asm.label()).collect();
        let start = asm.label();
        asm.jump(start);
        asm.bind(blocks[5]).op(Op::Halt);
        for i in (0..5).rev() {
            asm.bind(blocks[i]).jump(blocks[i + 1]);
        }
        asm.bind(start).jump(blocks[0]);
    });
    assert_eq!(reason(&bytes), NoImage::TypePassLimit);
}

#[test]
fn a_local_that_may_be_a_handle_or_not_is_not_exact() {
    let bytes = looped(|asm| {
        let other = asm.label();
        let end = asm.label();
        asm.op(Op::PushTrue).jump_if_false(other);
        open(asm, 2);
        asm.op(Op::LocalSet(0)).jump(end);
        asm.bind(other);
        ops(asm, &[Op::PushU8(1), Op::LocalSet(0)]);
        asm.bind(end);
        ops(asm, &[Op::LocalGet(0), Op::Drop]);
    });
    assert_eq!(reason(&bytes), NoImage::HandleSetNotExact);
}

fn two_types_in_local_0(asm: &mut Assembler) {
    let other = asm.label();
    let end = asm.label();
    asm.op(Op::PushTrue).jump_if_false(other);
    ops(asm, &[Op::PushU8(1), Op::LocalSet(0)]);
    asm.jump(end);
    asm.bind(other);
    ops(asm, &[Op::PushU32(70_000), Op::LocalSet(0)]);
    asm.bind(end);
}

#[test]
fn a_return_of_two_possible_types_has_no_image() {
    let bytes = module_of(0, |asm| {
        repeat(asm, 5, 2, two_types_in_local_0);
        ops(asm, &[Op::LocalGet(0), Op::ReturnTop]);
    });
    assert_eq!(reason(&bytes), NoImage::ReturnTypeNotSingle);
}

/// Bytes have no frame slot, so they may only travel to a bridged call: not
/// into a local, a copy, or across a jump.
#[test]
fn bytes_kept_as_a_value_have_no_image() {
    let push = Op::PushBytes { offset: 0, len: 2 };
    for list in [
        &[push, Op::LocalSet(0)][..],
        &[push, Op::Dup, Op::Drop, Op::Drop],
        &[push, Op::PushU8(1), Op::Over, Op::Drop, Op::Drop, Op::Drop],
    ] {
        let bytes = looped(|asm| ops(asm, list));
        assert_eq!(reason(&bytes), NoImage::UsesByteValues, "{list:?}");
    }
    let bytes = looped(|asm| {
        let next = asm.label();
        asm.op(push).jump(next);
        asm.bind(next).op(Op::Drop);
    });
    assert_eq!(reason(&bytes), NoImage::UsesByteValues);
    // A call that returns bytes.
    let bytes = looped(|asm| {
        ops(
            asm,
            &[
                Op::PushU8(0),
                call(CAP_I2C_OPEN),
                Op::PushU8(64),
                Op::PushU8(4),
            ],
        );
        ops(asm, &[call(CAP_I2C_READ), Op::Drop]);
    });
    assert_eq!(reason(&bytes), NoImage::UsesByteValues);
    // Dropped or moved without being stored, they cost nothing.
    must_agree(&looped(|asm| {
        ops(asm, &[push, Op::PushU8(1), Op::Swap, Op::Drop]);
        observe_int(asm);
    }));
}

#[test]
fn the_translator_records_have_limits() {
    // More jumps waiting for one label than there are pending records.
    let bytes = module_of(0, |asm| {
        repeat(asm, 5, 2, |asm| {
            let end = asm.label();
            for _ in 0..24 {
                asm.op(Op::PushTrue).jump_if_false(end);
            }
            asm.bind(end);
        });
    });
    assert_eq!(reason(&bytes), NoImage::TranslatorLimit);
    // A deeper stack at a join than a record holds.
    let bytes = looped(|asm| {
        let end = asm.label();
        for i in 0..6 {
            asm.op(Op::PushU8(i));
        }
        asm.op(Op::PushTrue).jump_if_false(end);
        asm.bind(end);
        for _ in 0..6 {
            asm.op(Op::Drop);
        }
    });
    assert_eq!(reason(&bytes), NoImage::TranslatorLimit);
}

#[test]
fn a_cache_that_is_too_small_or_misshapen_has_no_image() {
    let bytes = looped(|asm| {
        for _ in 0..12 {
            ops(asm, &[Op::LocalGet(5), Op::PushU8(1), Op::AddU32, Op::Drop]);
        }
    });
    let module = parse(&bytes);
    for size in [8, 12, 4096] {
        let mut words = vec![0; size];
        let mut board = FastBoard::new(&mut words);
        assert_eq!(
            board.translate(request(&module), &mut Workspace::new()),
            Err(NoImage::ImageTooLarge),
            "{size}"
        );
    }
    // A port the frame cannot hold.
    let mut words = vec![0; WORDS];
    let mut board = FastBoard::new(&mut words);
    let mut wide = request(&module);
    wide.port = Port::for_max_stack(200, 64);
    assert_eq!(
        board.translate(wide, &mut Workspace::new()),
        Err(NoImage::TranslatorLimit)
    );
}

/// A bridged close takes five words and three bytes, so a loop the bytecode
/// can jump across is too long for an image jump.
#[test]
fn a_loop_longer_than_an_image_jump_has_no_image() {
    let bytes = module_of(0, |asm| {
        ops(
            asm,
            &[
                Op::PushU8(0),
                Op::PushU8(1),
                Op::PushU8(80),
                call(CAP_NETWORK_TCP_OPEN),
                Op::LocalSet(6),
            ],
        );
        repeat(asm, 5, 2, |asm| {
            for _ in 0..27 {
                ops(asm, &[Op::LocalGet(6), call(CAP_NETWORK_TCP_CLOSE)]);
            }
        });
    });
    assert_eq!(reason(&bytes), NoImage::JumpTooFar);
}

#[test]
fn an_image_the_check_refuses_is_not_installed() {
    let bytes = looped(|_| {});
    let module = parse(&bytes);
    let mut words = vec![0; WORDS];
    let mut slot = ImageSlot::new(&mut words);
    let mut workspace = Workspace::new();
    slot.translate(request(&module), &mut workspace).unwrap();
    assert!(slot.key().is_some());
    let result = slot.translate_with(request(&module), &mut workspace, &mut |words| {
        words[0] = u32::MAX;
    });
    assert_eq!(result, Err(NoImage::ImageCheckFailed));
    assert_eq!(slot.key(), None, "the old image is gone too");
    assert_eq!(slot.info(), None);
}

/// `form_of` answers what a commit would answer.
#[test]
fn form_of_gives_the_answer_a_translation_gives() {
    let mut workspace = Box::new(Workspace::new());
    for seed in 0..500 {
        let Some(bytes) = generate(seed) else {
            continue;
        };
        let module = parse(&bytes);
        let mut words = vec![0; WORDS];
        let mut slot = ImageSlot::new(&mut words);
        let written = slot.translate(request(&module), &mut workspace);
        let mut other = vec![0; WORDS];
        let asked = form_of(&module, caps(), port(), &mut other, &mut workspace);
        assert_eq!(written, asked, "{seed}");
    }
}

/// Code after a `HALT` that nothing jumps to still translates, though values
/// from before it have no type there. (Found by the byte fuzzer.)
#[test]
fn a_bridged_call_in_unreachable_code_still_has_an_image() {
    let bytes = looped(|asm| {
        asm.op(Op::PushU8(0));
        let past = asm.label();
        asm.op(Op::PushTrue).jump_if_false(past);
        asm.op(Op::Halt);
        ops(asm, &[Op::PushU32(9), Op::PushU8(80)]);
        ops(
            asm,
            &[call(CAP_NETWORK_TCP_OPEN), call(CAP_NETWORK_TCP_CLOSE)],
        );
        asm.op(Op::PushU8(0));
        asm.bind(past).op(Op::Drop);
    });
    must_agree(&bytes);
}

// ---------------------------------------------------------------------------
// Fusion, retargeting, COUNT and the end of an image
// ---------------------------------------------------------------------------

fn count_of(words: &[u32], code: u8) -> usize {
    operations(words)
        .iter()
        .filter(|(_, f)| f[0] == code)
        .count()
}

#[test]
fn nez_and_its_jump_fuse_and_count_two() {
    let bytes = looped(|_| {});
    let (_, words) = translated(&bytes);
    assert_eq!(count_of(&words, op::NEZ), 0, "{}", listing(&words));
    assert_eq!(count_of(&words, op::JNZ), 1);
    must_agree(&bytes);
    // A jump target between them forbids the fusion.
    let bytes = looped(|asm| {
        let middle = asm.label();
        ops(asm, &[Op::PushTrue, Op::PushTrue]);
        asm.jump_if_true(middle);
        ops(asm, &[Op::Drop, Op::PushU8(1), Op::NezU32]);
        let end = asm.label();
        asm.bind(middle).jump_if_false(end).bind(end);
    });
    let (_, words) = translated(&bytes);
    assert_eq!(count_of(&words, op::NEZ), 1, "{}", listing(&words));
    must_agree(&bytes);
}

#[test]
fn a_result_goes_straight_to_the_local_that_takes_it() {
    let bytes = looped(|asm| {
        ops(
            asm,
            &[Op::LocalGet(5), Op::PushU8(3), Op::AddU32, Op::LocalSet(0)],
        );
        asm.op(Op::LocalGet(0));
        observe_int(asm);
        // The result reads the local it is about to replace.
        ops(
            asm,
            &[
                Op::LocalGet(0),
                Op::LocalGet(0),
                Op::AddU32,
                Op::LocalSet(0),
            ],
        );
        asm.op(Op::LocalGet(0));
        observe_int(asm);
    });
    let (_, words) = translated(&bytes);
    for (_, [code, a, ..]) in operations(&words) {
        if (op::BINARY_REG..op::NEZ).contains(&code) {
            assert!(a < 8, "a result left in a stack home: {}", listing(&words));
        }
    }
    must_agree(&bytes);
}

/// A call that waits is a check point: its result must be in its home if the
/// slice ends there, so it is never retargeted.
#[test]
fn a_waiting_call_is_not_retargeted() {
    let bytes = looped(|asm| {
        ops(asm, &[Op::PushU8(0), Op::PushU32(9), Op::PushU8(80)]);
        ops(asm, &[call(CAP_NETWORK_TCP_OPEN), Op::LocalSet(6)]);
        ops(
            asm,
            &[Op::LocalGet(6), call(CAP_NETWORK_TCP_READ), Op::LocalSet(0)],
        );
        asm.op(Op::LocalGet(0));
        observe_int(asm);
        ops(asm, &[Op::LocalGet(6), call(CAP_NETWORK_TCP_CLOSE)]);
    });
    let (_, words) = translated(&bytes);
    for (index, [code, a, ..]) in operations(&words) {
        if code == op::BRIDGE && words[index + 1] as u16 == CAP_NETWORK_TCP_READ {
            assert!(a >= 8, "{}", listing(&words));
        }
    }
    must_agree(&bytes);
}

/// Counts are a byte, so pending instructions flush at 255.
#[test]
fn every_instruction_is_counted_around_the_count_limit() {
    for pad in 245..=265 {
        for fused in [false, true] {
            let bytes = module_of(0, |asm| {
                for _ in 0..pad {
                    asm.op(Op::Nop);
                }
                let next = asm.label();
                if fused {
                    ops(asm, &[Op::PushU8(1), Op::NezU32]);
                    asm.jump_if_true(next);
                } else {
                    asm.jump(next);
                }
                asm.bind(next);
                repeat(asm, 5, 2, |_| {});
            });
            let observed = run_stack(&parse(&bytes), Plan::budget(100_000));
            let length = observed.reports[0].unwrap().instructions_executed;
            assert!(length > pad);
            let mut bench = Bench::new();
            for budget in (pad - 3)..=length {
                assert!(bench.compare(&bytes, Plan::budget(budget)).unwrap());
                assert!(bench.compare(&bytes, Plan::sliced(budget, 8)).unwrap());
            }
        }
    }
}

/// A join reached by a jump with instructions still uncounted.
#[test]
fn a_join_keeps_the_count_of_the_path_that_falls_into_it() {
    let bytes = looped(|asm| {
        let end = asm.label();
        asm.op(Op::PushTrue).jump_if_false(end);
        ops(asm, &[Op::Nop, Op::Nop, Op::Nop]);
        asm.bind(end).op(Op::Nop);
    });
    must_agree(&bytes);
}

#[test]
fn the_image_ends_with_a_halt_and_traps() {
    for bytes in [
        looped(|_| {}),
        module_of(0, |asm| repeat(asm, 5, 2, |_| {})),
    ] {
        let (info, words) = translated(&bytes);
        let used = usize::from(info.words);
        let [code, count, ..] = words[used - 1].to_le_bytes();
        assert_eq!((code, count), (op::HALT, 0));
        assert!(words[used..].iter().all(|&w| w == u32::from(op::TRAP)));
        must_agree(&bytes);
    }
}

// ---------------------------------------------------------------------------
// The picture stack: every shuffle over every pair of entry kinds
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Small,
    Literal,
    IntLocal,
    IntHome,
    HandleLocal,
    HandleHome,
}

const KINDS: [Kind; 6] = [
    Kind::Small,
    Kind::Literal,
    Kind::IntLocal,
    Kind::IntHome,
    Kind::HandleLocal,
    Kind::HandleHome,
];

impl Kind {
    fn is_handle(self) -> bool {
        matches!(self, Kind::HandleLocal | Kind::HandleHome)
    }

    fn push(self, asm: &mut Assembler, pin: u8) {
        match self {
            Kind::Small => ops(asm, &[Op::PushU8(7)]),
            Kind::Literal => ops(asm, &[Op::PushU32(100_000)]),
            Kind::IntLocal => ops(asm, &[Op::LocalGet(0)]),
            Kind::IntHome => ops(asm, &[Op::LocalGet(0), Op::PushU8(3), Op::AddU32]),
            Kind::HandleLocal => ops(asm, &[Op::LocalGet(6)]),
            Kind::HandleHome => open(asm, pin),
        }
    }
}

/// Make each value on the stack observable, the top first.
fn drain(asm: &mut Assembler, stack: &[Kind]) {
    for kind in stack.iter().rev() {
        if kind.is_handle() {
            // A level under the handle: true.
            ops(asm, &[Op::PushTrue, call(CAP_GPIO_WRITE)]);
        } else {
            observe_int(asm);
        }
    }
}

#[test]
fn shuffles_agree_over_every_pair_of_entry_kinds() {
    let mut programs = 0;
    for under in KINDS {
        for over in KINDS {
            for shuffle in [Op::Dup, Op::Swap, Op::Over] {
                for follower in 0..3 {
                    // One pin can be opened by one entry at a time.
                    if under == Kind::HandleHome && over == Kind::HandleHome {
                        continue;
                    }
                    let bytes = module_of(0, |asm| {
                        ops(asm, &[Op::PushU8(41), Op::LocalSet(0)]);
                        open(asm, 2);
                        asm.op(Op::LocalSet(6));
                        open(asm, 8);
                        asm.op(Op::LocalSet(7));
                        repeat(asm, 5, 1, |asm| {
                            under.push(asm, 4);
                            over.push(asm, 4);
                            asm.op(shuffle);
                            let mut stack = vec![under, over];
                            match shuffle {
                                Op::Dup => stack.push(over),
                                Op::Swap => stack.swap(0, 1),
                                _ => stack.push(under),
                            }
                            match follower {
                                0 => {
                                    ops(asm, &[Op::LocalGet(6), Op::PushFalse]);
                                    asm.op(call(CAP_GPIO_WRITE));
                                }
                                1 => {
                                    let next = asm.label();
                                    asm.op(Op::PushTrue).jump_if_true(next);
                                    asm.bind(next);
                                }
                                _ => {
                                    // Replace the locals the picture refers to.
                                    ops(asm, &[Op::PushU32(555_555), Op::LocalSet(0)]);
                                    ops(asm, &[Op::LocalGet(6), Op::LocalSet(1)]);
                                    ops(asm, &[Op::LocalGet(7), Op::LocalSet(6)]);
                                    drain(asm, &stack);
                                    ops(asm, &[Op::LocalGet(1), Op::LocalSet(6)]);
                                    stack.clear();
                                }
                            }
                            drain(asm, &stack);
                        });
                    });
                    // The jump follower can exceed what a join record holds,
                    // and a handle copy and its origin cannot both be on the
                    // picture past some limits: those have no image.
                    match Bench::new().translate(&parse(&bytes)) {
                        Ok(_) => {
                            must_agree(&bytes);
                            programs += 1;
                        }
                        Err(reason) => {
                            panic!("{under:?} {over:?} {shuffle:?} {follower}: {reason:?}")
                        }
                    }
                }
            }
        }
    }
    assert_eq!(programs, 35 * 3 * 3);
}

/// A literal copied, then the original's slot overwritten by the next value.
#[test]
fn a_copied_literal_survives_its_slot_being_reused() {
    let bytes = looped(|asm| {
        ops(asm, &[Op::PushU32(100_000), Op::Dup, Op::Swap, Op::Drop]);
        ops(asm, &[Op::LocalGet(5), Op::PushU8(1), Op::AddU32, Op::Swap]);
        observe_int(asm);
        observe_int(asm);
        ops(
            asm,
            &[
                Op::LocalGet(5),
                Op::PushU8(9),
                Op::AddU32,
                Op::PushU32(70_000),
            ],
        );
        ops(asm, &[Op::Over, Op::Swap]);
        observe_int(asm);
        observe_int(asm);
        observe_int(asm);
    });
    must_agree(&bytes);
}

/// Where paths join, a value may be of either integer width. The image tags
/// it with one of them, so no capability may behave differently for the two.
#[test]
fn a_bridged_argument_of_either_width_behaves_the_same() {
    let bytes = module_of(0, |asm| {
        repeat(asm, 5, 2, two_types_in_local_0);
        asm.op(Op::LocalGet(0));
        observe_int(asm);
        asm.op(Op::PushU8(1));
        observe_int(asm);
    });
    must_agree(&bytes);
}

/// A shuffle of two values computed at run time moves both, not only what the
/// translator believes about them.
#[test]
fn computed_values_are_really_exchanged_and_copied() {
    let computed = |asm: &mut Assembler, n: u8| {
        ops(asm, &[Op::LocalGet(5), Op::PushU8(n), Op::AddU32]);
    };
    let bytes = looped(|asm| {
        computed(asm, 10);
        computed(asm, 20);
        asm.op(Op::Swap);
        observe_int(asm);
        observe_int(asm);
        computed(asm, 30);
        asm.op(Op::Dup);
        computed(asm, 40);
        asm.op(Op::Swap);
        observe_int(asm);
        observe_int(asm);
        observe_int(asm);
        computed(asm, 50);
        computed(asm, 60);
        asm.op(Op::Over);
        observe_int(asm);
        observe_int(asm);
        observe_int(asm);
    });
    must_agree(&bytes);
}

/// An integer and a `bool` exchanged and copied, each then used where only
/// its own type is accepted.
#[test]
fn integers_and_bools_change_places() {
    for shuffle in [Op::Swap, Op::Over, Op::Dup] {
        for int in [
            &[Op::PushU8(7)][..],
            &[Op::LocalGet(5)],
            &[Op::PushU32(70_000)],
        ] {
            let bytes = module_of(0, |asm| {
                open(asm, 2);
                asm.op(Op::LocalSet(6));
                repeat(asm, 5, 2, |asm| {
                    ops(asm, int);
                    ops(asm, &[Op::LocalGet(5), Op::PushU8(1), Op::EqU32]);
                    asm.op(shuffle);
                    // Top first: what the shuffle left.
                    let bools: &[bool] = match shuffle {
                        Op::Swap => &[false, true],
                        Op::Over => &[false, true, false],
                        _ => &[true, true, false],
                    };
                    for &is_bool in bools {
                        if is_bool {
                            ops(asm, &[Op::LocalSet(3), Op::LocalGet(6)]);
                            ops(asm, &[Op::LocalGet(3), call(CAP_GPIO_WRITE)]);
                        } else {
                            observe_int(asm);
                        }
                    }
                });
            });
            must_agree(&bytes);
        }
    }
}

// ---------------------------------------------------------------------------
// Handles
// ---------------------------------------------------------------------------

fn kind_of(observed: &Observed) -> Option<RuntimeErrorKind> {
    observed.reports.last()?.err().map(|e| e.kind)
}

#[test]
fn a_full_handle_table_is_busy_in_both() {
    let bytes = looped(|asm| {
        for pin in 2..7 {
            open(asm, pin);
            asm.op(Op::Drop);
        }
    });
    assert_eq!(
        kind_of(&must_agree(&bytes)),
        Some(RuntimeErrorKind::ResourceBusy)
    );
}

#[test]
fn a_stale_or_wrong_kind_handle_is_not_found_in_both() {
    // Used after close, from a local.
    let bytes = looped(|asm| {
        open(asm, 2);
        ops(
            asm,
            &[Op::LocalSet(6), Op::LocalGet(6), call(CAP_GPIO_CLOSE)],
        );
        ops(asm, &[Op::LocalGet(6), Op::PushTrue, call(CAP_GPIO_WRITE)]);
    });
    assert_eq!(
        kind_of(&must_agree(&bytes)),
        Some(RuntimeErrorKind::HandleNotFound)
    );
    // A UART handle written as a GPIO one.
    let bytes = looped(|asm| {
        ops(asm, &[Op::PushU8(1), call(CAP_UART_OPEN), Op::PushTrue]);
        asm.op(call(CAP_GPIO_WRITE));
    });
    assert_eq!(
        kind_of(&must_agree(&bytes)),
        Some(RuntimeErrorKind::HandleNotFound)
    );
}

/// After 255 reopens of one handle-table entry the generation repeats. A copy
/// of the first handle must have been tombstoned when it was closed, or it
/// would now name the newest one. An integer that happens to equal the
/// handle's encoding (index 0, generation 1 is 256) must be left alone.
#[test]
fn closing_tombstones_the_copies_and_nothing_else() {
    for bridged in [false, true] {
        for stale_is_local in [false, true] {
            let bytes = module_of(0, |asm| {
                let open_one = |asm: &mut Assembler| {
                    if bridged {
                        ops(asm, &[Op::PushU8(0), Op::PushU32(9), Op::PushU8(80)]);
                        asm.op(call(CAP_NETWORK_TCP_OPEN));
                    } else {
                        open(asm, 2);
                    }
                };
                let close = call(if bridged {
                    CAP_NETWORK_TCP_CLOSE
                } else {
                    CAP_GPIO_CLOSE
                });
                ops(asm, &[Op::PushU16(256), Op::LocalSet(1)]);
                asm.op(Op::PushU16(256));
                open_one(asm);
                asm.op(Op::Dup);
                if stale_is_local {
                    asm.op(Op::LocalSet(6));
                } else {
                    // Keep the copy under the handle being closed.
                    asm.op(Op::Dup).op(Op::Swap);
                }
                asm.op(close);
                if !stale_is_local {
                    asm.op(Op::LocalSet(6));
                }
                // The integers equal to the handle are still 256.
                asm.op(Op::LocalGet(1));
                observe_int(asm);
                if stale_is_local {
                    observe_int(asm);
                } else {
                    asm.op(Op::Drop);
                    observe_int(asm);
                }
                repeat(asm, 5, 254, |asm| {
                    open_one(asm);
                    asm.op(close);
                });
                open_one(asm);
                asm.op(Op::LocalSet(7));
                if bridged {
                    ops(asm, &[Op::LocalGet(6), Op::PushU8(1)]);
                    asm.op(call(CAP_NETWORK_TCP_WRITE));
                } else {
                    ops(asm, &[Op::LocalGet(6), Op::PushTrue]);
                    asm.op(call(CAP_GPIO_WRITE));
                }
            });
            let observed = run_stack(&parse(&bytes), Plan::budget(100_000));
            assert_eq!(
                kind_of(&observed),
                Some(RuntimeErrorKind::HandleNotFound),
                "{bridged} {stale_is_local}: {:?}",
                observed.reports
            );
            let mut bench = Bench::new();
            assert_eq!(bench.compare(&bytes, Plan::budget(100_000)), Ok(true));
            assert_eq!(bench.compare(&bytes, Plan::sliced(97, 100)), Ok(true));
        }
    }
}

/// The closed handle's stack copy, observed through a kept stack.
#[test]
fn a_kept_stack_shows_the_tombstone() {
    for bridged in [false, true] {
        let bytes = module_of(0, |asm| {
            asm.op(Op::PushU16(256));
            if bridged {
                ops(asm, &[Op::PushU8(0), Op::PushU32(9), Op::PushU8(80)]);
                asm.op(call(CAP_NETWORK_TCP_OPEN));
            } else {
                open(asm, 2);
            }
            asm.op(Op::Dup);
            asm.op(call(if bridged {
                CAP_NETWORK_TCP_CLOSE
            } else {
                CAP_GPIO_CLOSE
            }));
            repeat(asm, 5, 1, |_| {});
        });
        let observed = must_agree(&bytes);
        assert_eq!(observed.reports.len(), 1);
        let mut bench = Bench::new();
        assert_eq!(bench.compare(&bytes, Plan::kept(1000)), Ok(true));
    }
}

#[test]
fn a_flagged_module_starts_with_its_handle_and_keeps_what_it_leaves() {
    for leave in [false, true] {
        let bytes = module_of(FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, |asm| {
            ops(asm, &[Op::Dup, Op::PushTrue, call(CAP_GPIO_WRITE)]);
            repeat(asm, 5, 2, |_| {});
            if !leave {
                asm.op(call(CAP_GPIO_CLOSE));
            }
        });
        let observed = must_agree(&bytes);
        assert_eq!(observed.stack.len(), usize::from(leave), "{observed:?}");
    }
}

// ---------------------------------------------------------------------------
// Keeping, refusals, slicing
// ---------------------------------------------------------------------------

fn vm() -> Vm {
    Runtime::new(FakeHal::default())
}

fn board_with<'a>(words: &'a mut [u32], bytes: &[u8]) -> FastBoard<'a> {
    let module = parse(bytes);
    let mut board = FastBoard::new(words);
    board
        .translate(request(&module), &mut Workspace::new())
        .expect("an image");
    board
}

/// Use the public entry, including its fallback, on one runtime and image.
#[test]
fn consecutive_fast_entries_check_the_live_stack_without_reset() {
    let bytes = module_of(0, |asm| {
        open(asm, 2);
        repeat(asm, 5, 2, |_| {});
        asm.op(Op::Halt);
    });
    let module = parse(&bytes);
    let mut words = vec![0; WORDS];
    let mut board = board_with(&mut words, &bytes);
    let mut workspace = Workspace::new();
    let mut vm = vm();
    let mut run = |vm: &mut Vm, end| {
        board.cursor = RunCursor::new();
        board
            .resume(vm, &module, &mut workspace, 1_000, end)
            .unwrap()
    };

    for _ in 0..2 {
        let report = run(&mut vm, RunEnd::FOREGROUND).unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(vm.ran_in(), Some(RanIn::Fast));
        assert_eq!(report.stack_depth, 0);
        assert!(vm.hal().live.is_empty());
    }
    let kept = RunEnd {
        keep: true,
        ..RunEnd::FOREGROUND
    };
    assert_eq!(run(&mut vm, kept).unwrap().stack_depth, 1);
    assert_eq!(vm.ran_in(), Some(RanIn::Fast));
    assert_eq!(vm.hal().live, [("gpio", 1002)]);
    let effects = vm.hal().events.clone();

    assert_eq!(
        run(&mut vm, RunEnd::FOREGROUND),
        Err(RuntimeError {
            ip: 0,
            kind: RuntimeErrorKind::EntryDepthMismatch,
        })
    );
    assert_eq!(vm.ran_in(), None);
    assert_eq!(vm.stack_depth(), 1);
    assert_eq!(vm.hal().events, effects);
    assert_eq!(vm.hal().live, [("gpio", 1002)]);

    vm.release_all().unwrap();
    assert_eq!(run(&mut vm, RunEnd::FOREGROUND).unwrap().stack_depth, 0);
    assert_eq!(vm.ran_in(), Some(RanIn::Fast));
    assert!(vm.hal().live.is_empty());
}

/// Both exits close the pin and the bus exactly once, with no reset or
/// cache write between runs.
#[test]
fn fast_budget_and_capability_exits_release_pin_and_bus() {
    let bytes = module_of(0, |asm| {
        open(asm, 2);
        asm.op(Op::LocalSet(6));
        ops(asm, &[Op::PushU8(0), call(CAP_I2C_OPEN), Op::LocalSet(7)]);
        repeat(asm, 5, 2, |asm| {
            ops(asm, &[Op::LocalGet(6), Op::PushTrue, call(CAP_GPIO_WRITE)]);
        });
        asm.op(Op::Halt);
    });
    let module = parse(&bytes);
    let mut words = vec![0; WORDS];
    let mut board = board_with(&mut words, &bytes);
    let mut workspace = Workspace::new();
    let mut vm = vm();
    let mut event_start = 0;
    for (budget, fault) in [(8, false), (1_000, true)] {
        if fault {
            let first_write = vm.hal().calls + 2;
            vm.hal_mut().fail_at = Some((first_write, HalError::BoardFault));
        }
        let result = board
            .run(&mut vm, &module, &mut workspace, budget, RunEnd::FOREGROUND)
            .unwrap();
        if fault {
            assert_eq!(result.unwrap_err().kind, RuntimeErrorKind::BoardFault);
        } else {
            assert_eq!(result.unwrap().status, RunStatus::BudgetExceeded);
        }
        assert_eq!(vm.ran_in(), Some(RanIn::Fast));
        assert_eq!(vm.stack_depth(), 0);
        assert!(!vm.holds_resources());
        assert!(vm.hal().live.is_empty());
        assert!(vm.hal().bad_tokens.is_empty());
        let events = &vm.hal().events[event_start..];
        assert_eq!(events[0].0, "open");
        assert_eq!(events[1].0, "i2c.open");
        let releases: Vec<_> = events
            .iter()
            .copied()
            .filter(|(name, _, _)| name.ends_with("close"))
            .collect();
        assert_eq!(releases, [("close", 1002, 0), ("i2c.close", 2000, 0)]);
        event_start = vm.hal().events.len();
    }
}

#[test]
fn a_stack_of_unknown_types_cannot_be_kept() {
    let bytes = module_of(0, |asm| {
        repeat(asm, 5, 2, two_types_in_local_0);
        asm.op(Op::LocalGet(0));
    });
    let (info, _) = translated(&bytes);
    assert!(!info.keepable);
    let module = parse(&bytes);
    let mut bench = Bench::new();
    assert_eq!(bench.compare(&bytes, Plan::budget(1000)), Ok(true));
    assert_eq!(bench.compare(&bytes, Plan::kept(1000)), Ok(false));
    let mut words = vec![0; WORDS];
    let mut board = board_with(&mut words, &bytes);
    let refused = board.run(
        &mut vm(),
        &module,
        &mut Workspace::new(),
        10,
        RunEnd {
            background: false,
            keep: true,
        },
    );
    assert_eq!(refused, Err(Refusal::NotKeepable));
}

#[test]
fn runs_that_are_not_the_fast_forms_are_refused() {
    let bytes = looped(|_| {});
    let module = parse(&bytes);
    let mut workspace = Workspace::new();
    let mut run = |board: &mut FastBoard<'_>, vm: &mut Vm, module: &Module<'_>, limit| {
        board.run(vm, module, &mut workspace, limit, RunEnd::FOREGROUND)
    };
    let mut words = vec![0; WORDS];
    let mut empty = FastBoard::new(&mut words);
    assert_eq!(
        run(&mut empty, &mut vm(), &module, 10),
        Err(Refusal::NoImage)
    );

    let mut words = vec![0; WORDS];
    let mut board = board_with(&mut words, &bytes);
    let widest = u32::MAX - 255 * WORDS as u32;
    assert!(run(&mut board, &mut vm(), &module, widest).is_ok());
    assert_eq!(
        run(&mut board, &mut vm(), &module, widest + 1),
        Err(Refusal::SliceLimitTooLarge)
    );
    // Something already on the operand stack.
    let mut occupied = vm();
    let code = [0x12, 1];
    occupied
        .run_code_slice(
            &code,
            &mut board_vm_runtime::RunCursor::new(),
            10,
            RunEnd {
                background: false,
                keep: true,
            },
        )
        .unwrap();
    assert_eq!(
        run(&mut board, &mut occupied, &module, 10),
        Err(Refusal::EntryStack)
    );
    // A flagged module with no handle to enter with.
    let flagged = module_of(FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, |asm| {
        repeat(asm, 5, 2, |_| {});
    });
    let mut words = vec![0; WORDS];
    let mut board = board_with(&mut words, &flagged);
    assert_eq!(
        run(&mut board, &mut vm(), &parse(&flagged), 10),
        Err(Refusal::EntryStack)
    );
    // An image made for another board.
    let mut words = vec![0; WORDS];
    let mut board = FastBoard::new(&mut words);
    let mut fewer = request(&module);
    fewer.capabilities = FeatureSet::blink_mvp();
    board.translate(fewer, &mut Workspace::new()).unwrap();
    assert_eq!(
        run(&mut board, &mut vm(), &module, 10),
        Err(Refusal::StaleImage)
    );
}

fn paused_board<'a>(words: &'a mut [u32], bytes: &[u8], vm: &mut Vm) -> FastBoard<'a> {
    let module = parse(bytes);
    let mut board = board_with(words, bytes);
    let report = board
        .run(vm, &module, &mut Workspace::new(), 8, RunEnd::BACKGROUND)
        .unwrap()
        .unwrap();
    assert_eq!(report.status, RunStatus::BudgetExceeded);
    assert_eq!(report.open_handles, 1);
    board
}

fn resume(board: &mut FastBoard<'_>, vm: &mut Vm, bytes: &[u8]) -> Result<(), Refusal> {
    board
        .resume(
            vm,
            &parse(bytes),
            &mut Workspace::new(),
            8,
            RunEnd::BACKGROUND,
        )
        .map(|_| ())
}

/// What a host or board can do between two slices.
#[test]
fn anything_that_changes_the_cache_or_the_board_ends_the_paused_run() {
    let bytes = module_of(0, |asm| {
        open(asm, 2);
        asm.op(Op::LocalSet(6));
        repeat(asm, 5, 200, |_| {});
    });
    let module = parse(&bytes);
    type Change = fn(&mut FastBoard<'_>, &mut Vm, &Module<'_>);
    let changes: [(&str, Change); 10] = [
        ("retranslation", |board, _, module| {
            board
                .translate(request(module), &mut Workspace::new())
                .unwrap();
        }),
        ("a failed translation", |board, _, module| {
            let mut other = request(module);
            other.capabilities = FeatureSet::EMPTY;
            assert!(board.translate(other, &mut Workspace::new()).is_err());
        }),
        ("commit to the slot", |board, _, _| board.form.committed(0)),
        ("other capabilities", |board, _, _| {
            board.form.capabilities_are(FeatureSet::blink_mvp());
        }),
        ("a release", |_, vm, _| vm.release_all().unwrap()),
        ("an abandon", |_, vm, _| {
            let _ = vm.fault_stop_and_abandon();
        }),
        // One that releases nothing and leaves the stack empty: only its
        // starting ends the paused run.
        ("a run in the stack interpreter", |_, vm, _| {
            let code = Assembler::new()
                .op(Op::Halt)
                .assemble_code()
                .expect("one instruction");
            let end = RunEnd {
                background: false,
                keep: true,
            };
            vm.run_code_slice(&code, &mut RunCursor::new(), 10, end)
                .unwrap();
        }),
        ("a timed run", |_, vm, module| {
            let limits = SliceLimits {
                instructions: 8,
                wall_ms: u32::MAX,
                poll_interval_ms: 10,
                stuck_clock_instructions: u32::MAX,
            };
            let _ = vm.run_module_timed_slice(module, &mut RunCursor::new(), &limits, false);
        }),
        ("another fast run", |board, vm, module| {
            let paused = board.cursor;
            let _ = board.run(vm, module, &mut Workspace::new(), 8, RunEnd::BACKGROUND);
            board.cursor = paused;
        }),
        ("a commit to another slot, then this one", |board, _, _| {
            board.form.committed(1);
            board.form.committed(0);
        }),
    ];
    for (name, change) in changes {
        let mut words = vec![0; WORDS];
        let mut vm = vm();
        let mut board = paused_board(&mut words, &bytes, &mut vm);
        change(&mut board, &mut vm, &module);
        assert_eq!(
            resume(&mut board, &mut vm, &bytes),
            Err(Refusal::CursorInvalidated),
            "{name}"
        );
        assert_eq!(board.cursor, RunCursor::new(), "{name}");
        // An abandon forgets the pin without closing it: the HAL's fault
        // stop has undriven it.
        assert_eq!(
            vm.hal().events.iter().any(|e| e.0 == "close"),
            name != "an abandon",
            "{name}"
        );
    }
    // A commit to another slot leaves the image and the run alone.
    let mut words = vec![0; WORDS];
    let mut vm = vm();
    let mut board = paused_board(&mut words, &bytes, &mut vm);
    board.form.committed(3);
    assert_eq!(resume(&mut board, &mut vm, &bytes), Ok(()));
}

/// The key compares every field: the image the board holds must be the one
/// the run was paused in.
#[test]
fn a_paused_run_resumes_on_no_other_key() {
    let bytes = module_of(0, |asm| {
        open(asm, 2);
        asm.op(Op::LocalSet(6));
        repeat(asm, 5, 200, |_| {});
    });
    type Forge = fn(&mut ImageKey);
    let forgeries: [Forge; 5] = [
        |key| key.slot += 1,
        |key| key.generation += 1,
        |key| key.capabilities = FeatureSet::blink_mvp(),
        |key| key.port.max_stack += 1,
        |key| key.epoch = next_counter(key.epoch),
    ];
    for forge in forgeries {
        let mut words = vec![0; WORDS];
        let mut vm = vm();
        let mut board = paused_board(&mut words, &bytes, &mut vm);
        let mut key = board.form.image().key().unwrap();
        let info = board.form.image().info().unwrap();
        let image = board.form.image().words().to_vec();
        forge(&mut key);
        board.load_unchecked(&image, key, info);
        assert_eq!(
            resume(&mut board, &mut vm, &bytes),
            Err(Refusal::CursorInvalidated)
        );
    }
}

/// A cursor names one pause: a copy of an earlier one resumes nothing, and a
/// frame that holds another run's values is not read.
#[test]
fn an_old_cursor_or_another_boards_frame_is_refused() {
    let bytes = module_of(0, |asm| {
        open(asm, 2);
        asm.op(Op::LocalSet(6));
        repeat(asm, 5, 200, |_| {});
    });
    let mut words = vec![0; WORDS];
    let mut machine = vm();
    let mut board = paused_board(&mut words, &bytes, &mut machine);
    let old = board.cursor;
    assert_eq!(resume(&mut board, &mut machine, &bytes), Ok(()));
    board.cursor = old;
    assert_eq!(
        resume(&mut board, &mut machine, &bytes),
        Err(Refusal::CursorInvalidated)
    );

    // Two boards' memories with equal keys, and one runtime.
    let (mut first_words, mut second_words) = (vec![0; WORDS], vec![0; WORDS]);
    let mut machine = vm();
    let first = paused_board(&mut first_words, &bytes, &mut machine);
    let mut second = board_with(&mut second_words, &bytes);
    second.cursor = first.cursor;
    assert_eq!(
        resume(&mut second, &mut machine, &bytes),
        Err(Refusal::CursorInvalidated)
    );
}

/// One cache, two slots: the image is the slot translated last, and it is
/// used for no other program. Both directions of the answer are recorded.
#[test]
fn an_image_of_another_slot_or_generation_is_not_run() {
    let blink = |pin: u8| {
        module_of(0, |asm| {
            open(asm, pin);
            asm.op(Op::LocalSet(6));
            repeat(asm, 5, 3, |asm| {
                ops(asm, &[Op::LocalGet(6), Op::PushTrue, call(CAP_GPIO_WRITE)]);
            });
        })
    };
    let (first, second) = (blink(2), blink(4));
    let mut words = vec![0; WORDS];
    let mut board = FastBoard::new(&mut words);
    let mut workspace = Workspace::new();
    let module = parse(&second);
    let mut newest = request(&module);
    newest.slot = 1;
    board.translate(newest, &mut workspace).expect("an image");
    let slot_one = ProgramId {
        slot: 1,
        generation: 1,
    };
    let others = [
        ProgramId {
            slot: 0,
            generation: 1,
        },
        ProgramId {
            slot: 1,
            generation: 2,
        },
    ];
    for other in others {
        let mut vm = vm();
        let module = parse(&first);
        assert_eq!(
            vm.fast_refusal(&board.form, other, &module, 100, RunEnd::FOREGROUND),
            Some(board_vm_runtime::fast::Refusal::StaleImage)
        );
        assert_eq!(vm.ran_in(), None);
        let report = vm
            .run_module_fast_slice(
                &mut board.form,
                other,
                &module,
                &mut workspace,
                &mut RunCursor::new(),
                100,
                RunEnd::FOREGROUND,
            )
            .unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            vm.ran_in(),
            Some(RanIn::Stack(Some(
                board_vm_runtime::fast::Refusal::StaleImage
            )))
        );
        // The first program ran, not the image's.
        assert_eq!(vm.hal().events[0].1, 2);
    }
    let mut machine = vm();
    board.program = slot_one;
    board
        .run(
            &mut machine,
            &module,
            &mut workspace,
            100,
            RunEnd::FOREGROUND,
        )
        .unwrap()
        .unwrap();
    assert_eq!(machine.ran_in(), Some(RanIn::Fast));
    assert_eq!(machine.hal().events[0].1, 4);

    // A paused run of slot 1 does not go on as another program.
    let mut machine = vm();
    board
        .run(&mut machine, &module, &mut workspace, 8, RunEnd::BACKGROUND)
        .unwrap()
        .unwrap();
    board.program = others[0];
    assert_eq!(
        board.resume(&mut machine, &module, &mut workspace, 8, RunEnd::BACKGROUND),
        Err(Refusal::CursorInvalidated)
    );
    assert_eq!(machine.ran_in(), None);
}

/// The record a bench reads follows the last entry, whatever it was, so a
/// figure cannot be taken for the fast loop's when the stack interpreter ran.
#[test]
fn the_runtime_records_which_loop_ran() {
    let bytes = looped(|_| {});
    let module = parse(&bytes);
    let mut words = vec![0; WORDS];
    let mut board = board_with(&mut words, &bytes);
    let mut workspace = Workspace::new();
    let mut machine = vm();
    assert_eq!(machine.ran_in(), None);
    board
        .run(
            &mut machine,
            &module,
            &mut workspace,
            1000,
            RunEnd::FOREGROUND,
        )
        .unwrap()
        .unwrap();
    assert_eq!(machine.ran_in(), Some(RanIn::Fast));
    machine
        .run_module_slice(&module, &mut RunCursor::new(), 1000, RunEnd::FOREGROUND)
        .unwrap();
    assert_eq!(machine.ran_in(), Some(RanIn::Stack(None)));

    // Fallbacks, each with its reason, timed and not. The later slices of
    // such a run are the stack interpreter's too.
    let mut empty_words = vec![0; WORDS];
    let mut empty = FastBoard::new(&mut empty_words);
    let mut cursor = RunCursor::new();
    for (slice, reason) in [
        (0, Some(board_vm_runtime::fast::Refusal::NoImage)),
        (1, None),
    ] {
        machine
            .run_module_fast_slice(
                &mut empty.form,
                empty.program,
                &module,
                &mut workspace,
                &mut cursor,
                4,
                RunEnd::BACKGROUND,
            )
            .unwrap();
        assert_eq!(machine.ran_in(), Some(RanIn::Stack(reason)), "{slice}");
    }
    let limits = SliceLimits {
        instructions: 4,
        wall_ms: u32::MAX,
        poll_interval_ms: 10,
        stuck_clock_instructions: u32::MAX,
    };
    let mut cursor = RunCursor::new();
    machine
        .run_module_fast_timed_slice(
            &mut empty.form,
            empty.program,
            &module,
            &mut workspace,
            &mut cursor,
            &limits,
            false,
        )
        .unwrap();
    assert_eq!(
        machine.ran_in(),
        Some(RanIn::Stack(Some(board_vm_runtime::fast::Refusal::NoImage)))
    );

    // An entry refused before either loop leaves no record.
    let mut deeper = vm();
    board
        .run(
            &mut deeper,
            &module,
            &mut workspace,
            1000,
            RunEnd::FOREGROUND,
        )
        .unwrap()
        .unwrap();
    let invalid = Module {
        code: &[0xFF],
        ..parse(&bytes)
    };
    assert!(deeper
        .run_module_slice(&invalid, &mut RunCursor::new(), 10, RunEnd::FOREGROUND)
        .is_err());
    assert_eq!(deeper.ran_in(), None);
}

/// The stack interpreter cannot run a fast cursor: it refuses, and releases.
#[test]
fn a_fast_cursor_is_refused_by_the_stack_interpreter() {
    let bytes = module_of(0, |asm| {
        open(asm, 2);
        asm.op(Op::LocalSet(6));
        repeat(asm, 5, 200, |_| {});
    });
    let module = parse(&bytes);
    let mut words = vec![0; WORDS];
    let mut vm = vm();
    let mut board = paused_board(&mut words, &bytes, &mut vm);
    let error = vm
        .run_module_slice(&module, &mut board.cursor, 8, RunEnd::BACKGROUND)
        .unwrap_err();
    assert_eq!(
        (error.kind, error.ip),
        (RuntimeErrorKind::BoardFault, module.code.len())
    );
    assert_eq!(board.cursor, RunCursor::new());
    assert!(vm.hal().events.iter().any(|e| e.0 == "close"));
}

/// A later slice may ask for more than the counter has headroom for: a paused
/// run is a background run, so the slice is cut short, not refused.
#[test]
fn a_resume_with_a_huge_limit_runs_on() {
    let bytes = module_of(0, |asm| repeat(asm, 5, 200, |_| {}));
    let mut words = vec![0; WORDS];
    let mut vm = vm();
    let mut board = board_with(&mut words, &bytes);
    let module = parse(&bytes);
    let mut workspace = Workspace::new();
    let paused = board
        .run(&mut vm, &module, &mut workspace, 8, RunEnd::BACKGROUND)
        .unwrap()
        .unwrap();
    assert_eq!(paused.status, RunStatus::BudgetExceeded);
    let report = board
        .resume(
            &mut vm,
            &module,
            &mut workspace,
            u32::MAX,
            RunEnd::BACKGROUND,
        )
        .unwrap()
        .unwrap();
    assert_eq!(report.status, RunStatus::Halted);
}

/// A flagged run paused before its first instruction has not taken its entry
/// handle yet, and takes it when it goes on.
#[test]
fn a_run_paused_before_it_started_starts_when_resumed() {
    let flagged = module_of(FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, |asm| {
        repeat(asm, 5, 2, |_| {});
    });
    for limit in [0, 1] {
        let bytes = module_of(0, |asm| repeat(asm, 5, 2, |_| {}));
        let mut bench = Bench::new();
        assert_eq!(bench.compare(&bytes, Plan::sliced(limit, 40)), Ok(true));
        assert_eq!(bench.compare(&flagged, Plan::sliced(limit, 40)), Ok(true));
    }
}

#[test]
fn counters_skip_zero_when_they_wrap() {
    assert_eq!(next_counter(0), 1);
    assert_eq!(next_counter(7), 8);
    assert_eq!(next_counter(u32::MAX), 1);
}

// ---------------------------------------------------------------------------
// Joins with a stack that is not home
// ---------------------------------------------------------------------------

/// The loop head is reached by falling through with a constant that is
/// nowhere yet: the translator must put it in its slot before the label.
#[test]
fn a_constant_on_the_stack_at_a_loop_head_is_made_home() {
    let bytes = module_of(0, |asm| {
        let top = asm.label();
        asm.op(Op::PushU32(5));
        asm.bind(top);
        ops(asm, &[Op::PushU8(1), Op::SubU32, Op::Dup, Op::NezU32]);
        asm.jump_if_true(top);
    });
    must_agree(&bytes);
    let kept = run_stack(&parse(&bytes), Plan::kept(1000));
    assert_eq!(kept.stack, [board_vm_runtime::Value::U32(0)]);
}

/// The same with a small constant, a local read and a copy under the counter.
#[test]
fn every_kind_of_entry_survives_a_fall_into_a_loop() {
    let bytes = module_of(0, |asm| {
        let top = asm.label();
        ops(asm, &[Op::PushU8(9), Op::LocalSet(0)]);
        ops(asm, &[Op::PushU8(7), Op::PushU32(70_000), Op::LocalGet(0)]);
        ops(asm, &[Op::PushU8(3), Op::LocalSet(1)]);
        asm.bind(top);
        ops(asm, &[Op::LocalGet(1), Op::PushU8(1), Op::SubU32]);
        ops(asm, &[Op::Dup, Op::LocalSet(1), Op::NezU32]);
        asm.jump_if_true(top);
        ops(asm, &[Op::AddU32, Op::AddU32, Op::ReturnTop]);
    });
    let observed = must_agree(&bytes);
    assert_eq!(
        observed.reports[0].unwrap().return_value,
        board_vm_runtime::Value::U32(70_016)
    );
}

/// After a `HALT` the picture still says what was on the stack there. Code
/// reached only by a jump must not believe it.
#[test]
fn the_picture_of_dead_code_does_not_reach_the_next_target() {
    let bytes = module_of(0, |asm| {
        let top = asm.label();
        let later = asm.label();
        ops(asm, &[Op::PushU8(3), Op::LocalSet(0)]);
        asm.bind(top);
        ops(asm, &[Op::LocalGet(0), Op::PushU8(1), Op::SubU32]);
        ops(asm, &[Op::Dup, Op::LocalSet(0), Op::NezU32]);
        asm.jump_if_true(top);
        ops(asm, &[Op::PushU8(4), Op::PushTrue]);
        asm.jump_if_true(later);
        ops(asm, &[Op::Drop, Op::PushU8(9), Op::Halt]);
        asm.bind(later);
        ops(asm, &[Op::PushU8(1), Op::AddU32, Op::ReturnTop]);
    });
    let observed = must_agree(&bytes);
    assert_eq!(
        observed.reports[0].unwrap().return_value,
        board_vm_runtime::Value::U32(5)
    );
}

// ---------------------------------------------------------------------------
// A full stack, the epoch, the depth of a halt, and the saved cursor
// ---------------------------------------------------------------------------

/// A bridged call with no result records the depth in its destination field.
/// With the stack full that is one past the last position, which the image
/// check once refused.
#[test]
fn a_call_with_no_result_at_a_full_stack_translates() {
    let bytes = module_of(0, |asm| {
        repeat(asm, 5, 2, |_| {});
        for i in 0..MAX_STACK {
            asm.op(Op::PushU8(i as u8));
        }
        ops(asm, &[call(CAP_WATCHDOG_KICK), Op::Halt]);
    });
    assert_eq!(must_agree(&bytes).events.len(), 1);
    let kept = run_stack(&parse(&bytes), Plan::kept(1000));
    assert_eq!(kept.stack.len(), MAX_STACK);
}

/// Every write of the cache is a new epoch, so a run paused in the last image
/// does not go on in the next one, even of the same program.
#[test]
fn retranslating_the_same_program_ends_the_paused_run() {
    let bytes = module_of(0, |asm| {
        open(asm, 2);
        asm.op(Op::LocalSet(6));
        repeat(asm, 5, 200, |_| {});
    });
    let mut words = vec![0; WORDS];
    let mut vm = vm();
    let mut board = paused_board(&mut words, &bytes, &mut vm);
    let first = board.form.image().key().unwrap();
    board
        .translate(request(&parse(&bytes)), &mut Workspace::new())
        .unwrap();
    let second = board.form.image().key().unwrap();
    assert_eq!(second.epoch, next_counter(first.epoch));
    assert_eq!(
        resume(&mut board, &mut vm, &bytes),
        Err(Refusal::CursorInvalidated)
    );
}

/// A kept halt writes the stack the source says. A halting word whose depth is
/// not the source's keeps nothing: forged, since the translator writes the
/// right one.
#[test]
fn a_halt_whose_depth_is_not_the_sources_keeps_nothing() {
    let kept = RunEnd {
        background: false,
        keep: true,
    };
    // An explicit `HALT` in the middle, and the trailing one.
    for explicit in [true, false] {
        let bytes = module_of(0, |asm| {
            repeat(asm, 5, 2, |_| {});
            ops(asm, &[Op::PushU8(1), Op::PushU8(2)]);
            if explicit {
                asm.op(Op::Halt);
                ops(asm, &[Op::Drop, Op::Drop]);
            }
        });
        let module = parse(&bytes);
        let (info, mut words) = translated(&bytes);
        let (at, [code, a, depth, c]) = operations(&words)
            .into_iter()
            .find(|(_, f)| f[0] == op::HALT)
            .unwrap();
        assert_eq!((depth, a == 0), (2, !explicit));
        for (depth, expected) in [(2u8, true), (1, false), (3, false)] {
            words[at] = op::word(code, a, depth, c);
            let mut cache = vec![0; words.len()];
            let mut board = FastBoard::new(&mut cache);
            board.load_unchecked(&words, a_key(), info);
            let mut vm = vm();
            let outcome = board
                .run(&mut vm, &module, &mut Workspace::new(), 1000, kept)
                .unwrap();
            assert_eq!(outcome.is_ok(), expected, "depth {depth}: {outcome:?}");
            assert_eq!(vm.stack_depth(), if expected { 2 } else { 0 });
        }
    }
}

/// The key holds the port, and a run takes it from there: an image made for
/// another port is refused.
#[test]
fn an_image_for_another_port_is_stale() {
    let bytes = looped(|_| {});
    let module = parse(&bytes);
    let (info, words) = translated(&bytes);
    let mut other = a_key();
    other.port.pin_count += 1;
    let mut cache = vec![0; words.len()];
    let mut board = FastBoard::new(&mut cache);
    board.load_unchecked(&words, other, info);
    let outcome = board.run(
        &mut vm(),
        &module,
        &mut Workspace::new(),
        100,
        RunEnd::FOREGROUND,
    );
    assert_eq!(outcome, Err(Refusal::StaleImage));
}

/// `translate` validates again, so a module the board never accepted gets no
/// image: the one way to "outside the fast set".
#[test]
fn a_module_that_does_not_validate_is_outside_the_fast_set() {
    // `DROP` on an empty stack, in a loop.
    let mut asm = Assembler::new();
    let top = asm.label();
    asm.bind(top).op(Op::Drop).jump(top);
    let code = asm.assemble_code().unwrap();
    let bytes = wrap(MAX_STACK as u8, 0, &code, POOL);
    assert!(validate(&parse(&bytes), caps(), MAX_STACK as u8).is_err());
    assert_eq!(reason(&bytes), NoImage::OutsideFastSet);
}

// ---------------------------------------------------------------------------
// Determinism (verification 5, host)
// ---------------------------------------------------------------------------

#[test]
fn the_same_module_gives_the_same_image_or_reason() {
    let mut dirty = Box::new(Workspace::new());
    let mut stale = vec![u32::MAX; WORDS];
    for seed in 0..800 {
        let Some(bytes) = generate(seed) else {
            continue;
        };
        let module = parse(&bytes);
        let fresh = Bench::new().translate(&module);
        // A used workspace and a cache full of the last image.
        let mut board = FastBoard::new(&mut stale);
        let again = board
            .translate(request(&module), &mut dirty)
            .map(|info| (info, board.form.image().words().to_vec()));
        assert_eq!(fresh, again, "{seed}");
    }
}

// ---------------------------------------------------------------------------
// Containment (verification 3)
// ---------------------------------------------------------------------------

#[test]
fn a_slice_ends_within_its_limit_and_the_headroom() {
    let endless = module_of(0, |asm| {
        let top = asm.label();
        asm.bind(top);
        for _ in 0..60 {
            asm.op(Op::Nop);
        }
        asm.jump(top);
    });
    for limit in [1, 60, 61, 1000, 100_000] {
        let mut words = vec![0; WORDS];
        let mut board = board_with(&mut words, &endless);
        // One lap past the limit at most: fifteen `COUNT 4` and the jump.
        board.form.step_bound = Some(u64::from(limit) + 20);
        let report = board
            .run(
                &mut vm(),
                &parse(&endless),
                &mut Workspace::new(),
                limit,
                RunEnd::BACKGROUND,
            )
            .expect("it ends")
            .unwrap();
        assert_eq!(report.status, RunStatus::BudgetExceeded);
        let done = report.instructions_executed;
        assert!(
            done >= limit && done <= limit + 255 * WORDS as u32,
            "{done}"
        );
    }
}

/// Random words, weighted so that most are operations: nothing panics and
/// nothing is read or written out of bounds (Rust's own checks would panic).
#[test]
fn any_words_at_all_are_memory_safe() {
    let bytes = looped(|_| {});
    let module = parse(&bytes);
    let mut rng = Rng::new(7);
    let mut outcomes = [0u32; 3];
    let mut workspace = CheckWorkspace::new();
    for round in 0..3000 {
        let size = 8 << (round % 5);
        let words: Vec<u32> = (0..size)
            .map(|_| {
                let word = rng.next() as u32;
                if rng.chance(85) {
                    let code = (rng.below(53)) as u32;
                    // Small fields more often than not.
                    let small = if rng.chance(50) {
                        0x0F1F_1F00
                    } else {
                        u32::MAX
                    };
                    (word & small & !0xFF) | code
                } else {
                    word
                }
            })
            .collect();
        // None of them is well formed, by either statement of the rules.
        assert!(!well_formed(&module, caps(), &words));
        assert!(check(&module, caps(), port(), &words, &mut workspace).is_err());
        let end = if round % 2 == 0 {
            RunEnd::BACKGROUND
        } else {
            RunEnd {
                background: false,
                keep: true,
            }
        };
        match run_unchecked(&words, &module, end).0 {
            Err(Refusal::DidNotEnd) => outcomes[0] += 1,
            Ok(Err(_)) => outcomes[1] += 1,
            Ok(Ok(_)) => outcomes[2] += 1,
            Err(refusal) => panic!("{refusal:?}"),
        }
    }
    println!("did not end / fault / report: {outcomes:?}");
    assert!(outcomes.iter().all(|&n| n > 0), "{outcomes:?}");
}

/// The wrap guard: a cache full of the largest count, and a cache with no
/// terminator at all, both end at the last word, which is `TRAP`.
#[test]
fn a_cache_with_no_end_stops_at_the_guard() {
    let bytes = looped(|_| {});
    let module = parse(&bytes);
    for fill in [
        op::word(op::COUNT, 255, 0, 0),
        op::word(op::BINARY_REG, 0, 1, 2),
        op::word(op::JMP, 0, 0, 0),
        // Backward and counting nothing: the loop's own trap.
        op::word(op::JMP, 0, 0, 0xFF),
    ] {
        let mut words = vec![fill; WORDS];
        words[WORDS - 1] = u32::from(op::TRAP);
        let (outcome, events) = run_unchecked(&words, &module, RunEnd::FOREGROUND);
        assert!(events.is_empty());
        let error = outcome.expect("it ends").expect_err("at the guard");
        assert_eq!(error.kind, RuntimeErrorKind::BoardFault);
        assert_ne!(error.ip, 0);
    }
}

/// The replay finds nothing for a word the translator never emitted. The run
/// ends with a board fault, everything released, no partial stack, and an
/// offset that is not a real instruction's.
#[test]
fn a_replay_that_fails_ends_the_run_with_a_board_fault() {
    let bytes = looped(|_| {});
    let module = parse(&bytes);
    // Jump far past the image, then fault, halt or pause there.
    let jump = |offset: u8| op::word(op::JMP, 0, 1, offset);
    let kept = RunEnd {
        background: false,
        keep: true,
    };
    for (at_the_target, end) in [
        (u32::from(op::TRAP), RunEnd::FOREGROUND),
        (op::word(op::HALT, 1, 0, 0), kept),
    ] {
        let mut words = vec![u32::from(op::TRAP); 256];
        words[0] = jump(100);
        words[101] = at_the_target;
        let (outcome, _) = run_unchecked(&words, &module, end);
        let error = outcome.unwrap().unwrap_err();
        assert_eq!(error.kind, RuntimeErrorKind::BoardFault, "{end:?}");
        assert_eq!(error.ip, module.code.len());
    }
    // A pause replays nothing, so there is nothing to fail: the depth is the
    // word's own.
    let mut words = vec![u32::from(op::TRAP); 256];
    words[0] = jump(100);
    words[101] = op::word(op::JMP, 3, 1, 0xFF);
    let (outcome, _) = run_unchecked(&words, &module, RunEnd::BACKGROUND);
    let report = outcome.unwrap().unwrap();
    assert_eq!(report.status, RunStatus::BudgetExceeded);
    assert_eq!(report.stack_depth, 3);
}

/// Each kind of check point, paused with values left on the stack: the depth
/// the word records is the one the stack interpreter counts.
#[test]
fn a_pause_reports_the_depth_at_every_kind_of_check_point() {
    let shapes: [(u8, &[Op]); 4] = [
        (0, &[]),
        (1, &[Op::PushU8(1), call(CAP_TIME_SLEEP_MS)]),
        (2, &[call(CAP_WATCHDOG_KICK)]),
        (3, &[call(CAP_RTC_NOW)]),
    ];
    let mut bench = Bench::new();
    for (shape, body) in shapes {
        for below in 0..3 {
            // `below` values stay on the stack under a counted loop, whose
            // backward jump is conditional, unconditional for shape 0.
            let bytes = module_of(0, |asm| {
                for value in 0..below {
                    asm.op(Op::PushU8(value));
                }
                asm.op(Op::PushU16(3));
                asm.op(Op::LocalSet(5));
                let top = asm.label();
                asm.bind(top);
                for &op in body {
                    asm.op(op);
                }
                if shape == 3 {
                    asm.op(Op::Drop);
                }
                for op in [Op::LocalGet(5), Op::PushU8(1), Op::SubU32, Op::LocalSet(5)] {
                    asm.op(op);
                }
                asm.op(Op::LocalGet(5));
                asm.op(Op::NezU32);
                if shape == 0 {
                    let end = asm.label();
                    asm.jump_if_false(end);
                    asm.jump(top);
                    asm.bind(end);
                } else {
                    asm.jump_if_true(top);
                }
            });
            for budget in 1..60 {
                let ran = bench.compare(&bytes, Plan::sliced(budget, 40));
                assert_eq!(ran, Ok(true), "shape {shape} below {below} slice {budget}");
            }
        }
    }
}

/// A run starts from a zeroed frame, so even an image the check never saw
/// cannot read what the last run computed.
#[test]
fn a_run_cannot_read_the_last_runs_frame() {
    let first = looped(|asm| ops(asm, &[Op::PushU32(0xC0FFEE), Op::LocalSet(0)]));
    let module = parse(&first);
    let mut words = vec![0; WORDS];
    let mut board = board_with(&mut words, &first);
    let mut workspace = Workspace::new();
    let limit = 1000;
    board
        .run(
            &mut vm(),
            &module,
            &mut workspace,
            limit,
            RunEnd::FOREGROUND,
        )
        .unwrap()
        .unwrap();
    // RETURN slot 0 as a u32.
    let read = [op::word(op::RETURN, 0, 1, 0), 4, 0, 0, 0, 0, 0, 0];
    board.load_unchecked(&read, a_key(), an_info());
    let report = board
        .run(&mut vm(), &module, &mut workspace, 1000, RunEnd::FOREGROUND)
        .unwrap()
        .unwrap();
    assert_eq!(report.return_value, board_vm_runtime::Value::U32(0));
}

// ---------------------------------------------------------------------------
// A raw-byte fuzzer
// ---------------------------------------------------------------------------

/// Modules nobody wrote on purpose: valid programs with bytes changed, and
/// plain noise. Whatever `validate` accepts and gets an image must agree.
#[test]
fn mutated_and_random_bytecode_agrees() {
    let mut rng = Rng::new(99);
    let mut bench = Bench::new();
    let (mut valid, mut fast) = (0u32, 0u32);
    let seeds: Vec<Vec<u8>> = (0..400).filter_map(generate).collect();
    for round in 0..120_000u32 {
        let bytes = if round % 4 == 0 {
            let len = 2 + rng.below(20) as usize;
            let mut code: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
            // End with a backward jump so it has a loop.
            code.extend_from_slice(&[0x10, 0x32, (-(len as i8) - 3) as u8]);
            wrap(MAX_STACK as u8, 0, &code, POOL)
        } else {
            let mut bytes = seeds[rng.below(seeds.len() as u64) as usize].clone();
            for _ in 0..1 + rng.below(3) {
                let at = 6 + rng.below(bytes.len() as u64 - 8) as usize;
                bytes[at] = match rng.below(3) {
                    0 => rng.next() as u8,
                    1 => bytes[at].wrapping_add(1),
                    _ => bytes[6 + rng.below(bytes.len() as u64 - 8) as usize],
                };
            }
            bytes
        };
        let Some(bytes) = super::common::checked(bytes) else {
            continue;
        };
        valid += 1;
        // A mutated loop may never end: a budget keeps both finite.
        let budget = 1 + rng.below(3000) as u32;
        let mut plan = Plan::budget(budget);
        if rng.chance(30) {
            plan = Plan::sliced(budget % 50 + 1, 20);
        }
        if rng.chance(20) {
            plan.fail_at = Some((rng.below(6) as u32, ERRORS[rng.below(4) as usize]));
        }
        match bench.compare(&bytes, plan) {
            Ok(ran) => fast += u32::from(ran),
            Err(reason) => assert_ne!(reason, NoImage::ImageCheckFailed, "{bytes:02X?}"),
        }
    }
    println!("valid {valid}, ran fast {fast}");
    assert!(valid > 2_000 && fast > 500, "valid {valid}, fast {fast}");
}

// ---------------------------------------------------------------------------
// RAM
// ---------------------------------------------------------------------------

/// BVM25, "RAM, all of it static": everything translation, the image check
/// and a replay work in is one static. Its size is budgeted there; this fails
/// when it grows past it. (A 32-bit board's is no larger.)
#[test]
fn the_workspace_stays_within_its_ram_budget() {
    let bytes = std::mem::size_of::<Workspace>();
    println!("Workspace: {bytes} bytes");
    assert!(bytes <= 1_300, "{bytes}");
}

/// A board lays both structures out in statics at compile time, so neither
/// passes through the stack on its way there. This stops compiling if either
/// constructor stops being `const`.
#[test]
fn the_fast_statics_are_built_at_compile_time() {
    static WORKSPACE: std::sync::Mutex<Workspace> = std::sync::Mutex::new(Workspace::new());
    const EMPTY: ImageInfo = ImageInfo::EMPTY;
    const _FORM: fn(&mut [u32]) = |words| {
        let _ = FastForm::new(words);
    };
    const fn form(words: &mut [u32]) -> FastForm<'_> {
        FastForm::new(words)
    }
    let mut words = [0u32; 8];
    assert_eq!(form(&mut words).image().info(), None);
    assert_eq!(EMPTY, ImageInfo::default());
    assert!(WORKSPACE.lock().is_ok());
}
