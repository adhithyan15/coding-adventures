//! BVM25 verification 3, the image check: **one test for each rule**, each
//! breaking that rule and no other, and then every single-field mutation of
//! real images, judged against a second statement of the rules.
//!
//! The one-rule images are written by hand. The check is a function of the
//! module (which calls it makes, how many instructions it has, its constant
//! pool) and the words, so a module that only *lists* calls is enough, and an
//! image can be exactly as large as the rule under test needs.

use board_vm_asm::Assembler;
use board_vm_ir::signature::{call_signature, CallResult, TypeSet};
use board_vm_ir::{Op, *};
use board_vm_runtime::fast::check::{check, CheckError, CheckWorkspace};
use board_vm_runtime::fast::op;

use super::common::*;

// ---------------------------------------------------------------------------
// Hand-written images
// ---------------------------------------------------------------------------

/// Instructions in every module built by [`listing_module`].
const INSTRUCTIONS: u8 = 4;

/// A module that calls `ids`, padded with `NOP` to [`INSTRUCTIONS`].
fn listing_module(ids: &[u16]) -> Vec<u8> {
    let mut asm = Assembler::new();
    for &id in ids {
        asm.op(call(id));
    }
    for _ in ids.len()..usize::from(INSTRUCTIONS) {
        asm.op(Op::Nop);
    }
    let code = asm.assemble_code().expect("no labels");
    wrap(MAX_STACK as u8, 0, &code, POOL)
}

/// `body`, which counts `counted` instructions, then a `COUNT` for the rest,
/// the final `HALT` and `TRAP` to the end of a 64-word cache.
fn image(body: &[u32], counted: u8) -> Vec<u32> {
    let mut words = body.to_vec();
    if counted < INSTRUCTIONS {
        words.push(op::word(op::COUNT, INSTRUCTIONS - counted, 0, 0));
    }
    words.push(op::word(op::HALT, 0, 0, 0));
    words.resize(64, u32::from(op::TRAP));
    words
}

fn verdict(module: &[u8], words: &[u32]) -> Result<(), CheckError> {
    check(
        &parse(module),
        caps(),
        port(),
        words,
        &mut CheckWorkspace::new(),
    )
}

/// `good` passes, and `bad` is refused for `rule`.
#[track_caller]
fn breaks(ids: &[u16], good: (&[u32], u8), bad: (&[u32], u8), rule: CheckError) {
    let module = listing_module(ids);
    assert_eq!(
        verdict(&module, &image(good.0, good.1)),
        Ok(()),
        "the base image"
    );
    assert_eq!(verdict(&module, &image(bad.0, bad.1)), Err(rule));
}

/// Both bodies count nothing of their own.
#[track_caller]
fn refuses(good: &[u32], bad: &[u32], rule: CheckError) {
    breaks(&[], (good, 0), (bad, 0), rule);
}

const fn w(code: u8, a: u8, b: u8, c: u8) -> u32 {
    op::word(code, a, b, c)
}

fn constant() -> u8 {
    port().constant_base()
}

fn temporary() -> u8 {
    port().temporary()
}

/// The first slot past the stack positions.
const STACK_END: u8 = 8 + MAX_STACK as u8;

/// A move that does nothing, as a harmless operation.
const MOVE: u32 = op::word(op::MOV, 0, 1, 0);

/// `BRIDGE` to `id` with its arguments read from local 0 upward, each with the
/// narrowest tag its operand accepts.
fn bridge(id: u16, dest: u8, flags: u8, count: u8) -> Vec<u32> {
    let row = call_signature(id).expect("a capability");
    let mut words = vec![
        w(op::BRIDGE, dest, flags, count),
        u32::from(id) | (row.operands.len() as u32) << 16,
    ];
    for &accepted in row.operands {
        words.push(u32::from(tag_in(accepted)));
    }
    if row.closes_handle {
        words.extend([0, 0]);
    }
    words
}

const TAGS: [TypeSet; 7] = [
    TypeSet::UNIT,
    TypeSet::BOOL,
    TypeSet::U8,
    TypeSet::U16,
    TypeSet::U32,
    TypeSet::I16,
    TypeSet::HANDLE,
];

fn tag_in(accepted: TypeSet) -> u8 {
    match TAGS.iter().position(|&tag| accepted.contains(tag)) {
        Some(tag) => tag as u8,
        None => op::TAG_BYTES,
    }
}

const CHECKED: u8 = op::BRIDGE_CHECK_POINT;
const RESULT: u8 = op::BRIDGE_CHECK_POINT | op::BRIDGE_HAS_RESULT;

/// A bridged call that passes, then the same with one word changed.
#[track_caller]
fn bridged(ids: &[u16], good: &[u32], at: usize, word: u32, rule: CheckError) {
    let mut bad = good.to_vec();
    bad[at] = word;
    let count = good[0].to_le_bytes()[3];
    breaks(ids, (good, count), (&bad, count), rule);
}

// ---- shape, operation codes, endings ----

#[test]
fn a_cache_that_is_not_a_power_of_two_is_refused() {
    let module = listing_module(&[]);
    let words = image(&[], 0);
    assert_eq!(verdict(&module, &words), Ok(()));
    assert_eq!(verdict(&module, &words[..48]), Err(CheckError::Shape));
    let mut long = words.clone();
    long.resize(4096, 0);
    assert_eq!(verdict(&module, &long), Err(CheckError::Shape));
}

#[test]
fn an_unsupported_port_is_refused() {
    let module = listing_module(&[]);
    let mut narrow = port();
    narrow.max_stack = 0;
    assert_eq!(
        check(
            &parse(&module),
            caps(),
            narrow,
            &image(&[], 0),
            &mut CheckWorkspace::default()
        ),
        Err(CheckError::Shape)
    );
}

#[test]
fn a_call_the_board_cannot_make_is_refused() {
    let module = listing_module(&[CAP_WATCHDOG_KICK]);
    let words = image(&[], 0);
    assert_eq!(verdict(&module, &words), Ok(()));
    assert_eq!(
        check(
            &parse(&module),
            CapabilitySet::blink_mvp(),
            port(),
            &words,
            &mut CheckWorkspace::new()
        ),
        Err(CheckError::Call)
    );
}

#[test]
fn an_undefined_operation_is_refused() {
    refuses(&[MOVE], &[w(53, 0, 0, 0)], CheckError::OpCode);
    refuses(&[MOVE], &[w(op::MOV | 64, 0, 1, 0)], CheckError::OpCode);
}

#[test]
fn trap_before_the_terminator_is_refused() {
    refuses(&[MOVE], &[u32::from(op::TRAP)], CheckError::OpCode);
}

#[test]
fn anything_but_trap_after_the_terminator_is_refused() {
    let module = listing_module(&[]);
    let mut words = image(&[], 0);
    words[63] = MOVE;
    assert_eq!(verdict(&module, &words), Err(CheckError::Ending));
}

#[test]
fn fewer_than_two_traps_after_the_terminator_are_refused() {
    // COUNT, then moves, then HALT as the last but one word of the cache.
    let module = listing_module(&[]);
    for (moves, expected) in [(4, Ok(())), (5, Err(CheckError::Ending))] {
        let mut words = vec![MOVE; moves];
        words.push(w(op::COUNT, INSTRUCTIONS, 0, 0));
        words.push(w(op::HALT, 0, 0, 0));
        words.resize(8, 0);
        assert_eq!(verdict(&module, &words), expected, "{moves}");
    }
}

#[test]
fn an_image_with_no_terminator_is_refused() {
    let module = listing_module(&[]);
    assert_eq!(verdict(&module, &[MOVE; 8]), Err(CheckError::Ending));
}

#[test]
fn counts_that_do_not_sum_to_the_module_are_refused() {
    let one = w(op::COUNT, 1, 0, 0);
    breaks(&[], (&[one], 1), (&[one], 0), CheckError::CountSum);
}

#[test]
fn a_word_that_charges_more_than_its_segment_allows_is_refused() {
    // The verdict on `body`, as the whole image of a module of `n` `NOP`s.
    let of = |body: &[u32], n: usize| {
        let module = module_of(0, |asm| {
            for _ in 0..n {
                asm.op(Op::Nop);
            }
        });
        let mut words = body.to_vec();
        words.push(w(op::HALT, 0, 0, 0));
        words.resize(64, u32::from(op::TRAP));
        verdict(&module, &words)
    };
    // `COUNT` allows 4, a move before it 2 more.
    assert_eq!(of(&[MOVE, w(op::COUNT, 6, 0, 0)], 6), Ok(()));
    assert_eq!(
        of(&[MOVE, w(op::COUNT, 7, 0, 0)], 7),
        Err(CheckError::Charge)
    );
    // A jump target starts a segment: the move before it lends nothing.
    let to_the_move = w(op::JMP, 0, 1, 0);
    let past_the_move = w(op::JMP, 0, 1, 1);
    let count = w(op::COUNT, 6, 0, 0);
    assert_eq!(of(&[to_the_move, MOVE, count], 7), Ok(()));
    assert_eq!(
        of(&[past_the_move, MOVE, count], 7),
        Err(CheckError::Charge)
    );
}

// ---- slots ----

#[test]
fn a_slot_at_the_limit_is_refused() {
    let limit = port().slot_limit();
    refuses(&[MOVE], &[w(op::MOV, 0, limit, 0)], CheckError::Slot);
}

#[test]
fn reading_the_temporary_is_refused() {
    refuses(
        &[w(op::MOV, 0, constant(), 0)],
        &[w(op::MOV, 0, temporary(), 0)],
        CheckError::Temporary,
    );
    refuses(
        &[w(op::BINARY_REG, 0, 1, 2)],
        &[w(op::BINARY_REG, 0, 1, temporary())],
        CheckError::Temporary,
    );
}

#[test]
fn writing_a_constant_slot_after_the_prologue_is_refused() {
    refuses(
        &[MOVE],
        &[w(op::MOV, constant(), 1, 0)],
        CheckError::ConstantWrite,
    );
}

#[test]
fn a_swap_is_three_exact_moves_through_the_temporary() {
    let t = temporary();
    let good = [
        w(op::MOV, t, 8, 0),
        w(op::MOV, 8, 9, 0),
        w(op::MOV, 9, t, 0),
    ];
    let mut torn = good;
    torn[2] = w(op::MOV, 10, t, 0);
    refuses(&good, &torn, CheckError::Temporary);
    let mut extra = good;
    extra[0] = w(op::MOV, t, 8, 1);
    refuses(&good, &extra, CheckError::Field);
    let c = constant();
    let moved_constant = [
        w(op::MOV, t, c, 0),
        w(op::MOV, c, 9, 0),
        w(op::MOV, 9, t, 0),
    ];
    refuses(&good, &moved_constant, CheckError::ConstantWrite);
}

// ---- unused fields ----

#[test]
fn every_unused_field_must_be_zero() {
    let prologue = |b| [w(op::LOADK32, constant(), b, 0), 7];
    refuses(&prologue(0), &prologue(1), CheckError::Field);
    let later = |b| [w(op::LOADK32, 0, b, 0), 7];
    refuses(&later(0), &later(1), CheckError::Field);
    refuses(&[MOVE], &[w(op::MOV, 0, 1, 1)], CheckError::Field);
    refuses(
        &[w(op::NEZ, 0, 1, 0)],
        &[w(op::NEZ, 0, 1, 1)],
        CheckError::Field,
    );
    let literal = |c| [w(op::BINARY_LITERAL, 0, 1, c), 9];
    refuses(&literal(0), &literal(1), CheckError::Field);
    let count = w(op::COUNT, 1, 0, 0);
    breaks(
        &[],
        (&[count], 1),
        (&[w(op::COUNT, 1, 1, 0)], 1),
        CheckError::Field,
    );
    breaks(
        &[],
        (&[w(op::JMP, 0, 1, 0)], 1),
        (&[w(op::JMP, 1, 1, 0)], 1),
        CheckError::Field,
    );
    let halt = |b, c| [w(op::HALT, 1, b, c)];
    breaks(&[], (&halt(0, 0), 1), (&halt(0, 1), 1), CheckError::Field);
    breaks(
        &[],
        (&halt(MAX_STACK as u8, 0), 1),
        (&halt(MAX_STACK as u8 + 1, 0), 1),
        CheckError::Field,
    );
}

#[test]
fn the_final_halt_has_a_depth_the_port_holds_and_nothing_else() {
    let module = listing_module(&[]);
    for (halt, expected) in [
        (w(op::HALT, 0, MAX_STACK as u8, 0), Ok(())),
        (
            w(op::HALT, 0, MAX_STACK as u8 + 1, 0),
            Err(CheckError::Field),
        ),
        (w(op::HALT, 0, 0, 1), Err(CheckError::Field)),
    ] {
        let mut words = image(&[], 0);
        words[1] = halt;
        assert_eq!(verdict(&module, &words), expected);
    }
}

// ---- counts ----

#[test]
fn every_counted_word_counts_at_least_one() {
    let zero = CheckError::ZeroCount;
    let cases: [(&[u16], Vec<u32>, Vec<u32>); 10] = [
        (
            &[],
            vec![w(op::COUNT, 1, 0, 0)],
            vec![w(op::COUNT, 0, 0, 0)],
        ),
        (&[], vec![w(op::JZ, 0, 1, 0)], vec![w(op::JZ, 0, 0, 0)]),
        (&[], vec![w(op::JNZ, 0, 1, 0)], vec![w(op::JNZ, 0, 0, 0)]),
        (
            &[CAP_GPIO_OPEN],
            vec![w(op::GPIO_OPEN, 0, 1, 1), 2],
            vec![w(op::GPIO_OPEN, 0, 1, 0), 2],
        ),
        (
            &[CAP_GPIO_WRITE],
            vec![w(op::GPIO_WRITE, 0, 1, 1)],
            vec![w(op::GPIO_WRITE, 0, 1, 0)],
        ),
        (
            &[CAP_GPIO_READ],
            vec![w(op::GPIO_READ, 0, 1, 1)],
            vec![w(op::GPIO_READ, 0, 1, 0)],
        ),
        (
            &[CAP_GPIO_CLOSE],
            vec![w(op::GPIO_CLOSE, 0, 0, 1), 0],
            vec![w(op::GPIO_CLOSE, 0, 0, 0), 0],
        ),
        (
            &[CAP_TIME_SLEEP_MS],
            vec![w(op::SLEEP, 0, 1, 0)],
            vec![w(op::SLEEP, 0, 0, 0)],
        ),
        (
            &[CAP_TIME_NOW_MS],
            vec![w(op::NOW, 0, 1, 0)],
            vec![w(op::NOW, 0, 0, 0)],
        ),
        (
            &[CAP_WATCHDOG_KICK],
            bridge(CAP_WATCHDOG_KICK, 8, CHECKED, 1),
            bridge(CAP_WATCHDOG_KICK, 8, CHECKED, 0),
        ),
    ];
    for (ids, good, bad) in &cases {
        breaks(ids, (good, 1), (bad, 1), zero);
    }
    // JMP alone: counting nothing, it would be a free loop.
    breaks(
        &[],
        (&[w(op::JMP, 0, 1, 0)], 1),
        (&[w(op::JMP, 0, 0, 0)], 1),
        zero,
    );
    breaks(
        &[],
        (&[w(op::RETURN, 0, 1, 0), 4], 1),
        (&[w(op::RETURN, 0, 0, 0), 4], 1),
        zero,
    );
}

// ---- the depth of a pause ----

#[test]
fn a_backward_jump_records_a_stack_depth_the_port_holds() {
    let back = |a| [MOVE, w(op::JMP, a, 1, -2i8 as u8)];
    breaks(
        &[],
        (&back(MAX_STACK as u8), 1),
        (&back(MAX_STACK as u8 + 1), 1),
        CheckError::Field,
    );
}

#[test]
fn a_backward_conditional_jump_names_a_stack_position() {
    for code in [op::JZ, op::JNZ] {
        let back = |a| [MOVE, w(code, a, 1, -2i8 as u8)];
        for (good, bad) in [(8, 7), (STACK_END - 1, STACK_END)] {
            breaks(&[], (&back(good), 1), (&back(bad), 1), CheckError::Slot);
        }
    }
}

#[test]
fn a_sleep_records_a_stack_depth_the_port_holds() {
    for code in [op::SLEEP, op::SLEEP_LAST] {
        let sleep = |c| [w(code, 0, 1, c)];
        breaks(
            &[CAP_TIME_SLEEP_MS],
            (&sleep(MAX_STACK as u8), 1),
            (&sleep(MAX_STACK as u8 + 1), 1),
            CheckError::Field,
        );
    }
}

// ---- jumps ----

/// A counting jump of `offset` words at index `at` of `body`.
fn jump_to(mut body: Vec<u32>, offset: i8) -> Vec<u32> {
    body.push(w(op::JMP, 0, 1, offset as u8));
    body
}

#[track_caller]
fn bad_target(body: Vec<u32>, good: i8, bad: i8) {
    let good = jump_to(body.clone(), good);
    let bad = jump_to(body, bad);
    breaks(&[], (&good, 1), (&bad, 1), CheckError::JumpTarget);
}

#[test]
fn a_jump_into_the_prologue_is_refused() {
    // prologue (2), MOV, JMP at 3: -2 is the MOV, -4 the prologue's LOADK32.
    bad_target(vec![w(op::LOADK32, constant(), 0, 0), 7, MOVE], -2, -4);
}

#[test]
fn a_jump_into_a_literal_word_is_refused() {
    // LOADK32 into local 0 (words 0, 1), JMP at 2: -3 is it, -2 its literal.
    bad_target(vec![w(op::LOADK32, 0, 0, 0), 7], -3, -2);
}

#[test]
fn a_jump_past_the_terminator_is_refused() {
    // JMP at 1, then COUNT and HALT: +1 is the HALT, +2 a TRAP.
    bad_target(vec![MOVE], 1, 2);
}

#[test]
fn a_jump_into_a_swap_is_refused() {
    let t = temporary();
    let swap = vec![
        w(op::MOV, t, 8, 0),
        w(op::MOV, 8, 9, 0),
        w(op::MOV, 9, t, 0),
    ];
    bad_target(swap.clone(), -4, -3);
    bad_target(swap, -4, -2);
}

// ---- the calls ----

#[test]
fn a_dedicated_operation_needs_the_module_to_call_it() {
    let cases: [(u16, Vec<u32>); 6] = [
        (CAP_GPIO_OPEN, vec![w(op::GPIO_OPEN, 0, 1, 1), 2]),
        (CAP_GPIO_WRITE, vec![w(op::GPIO_WRITE, 0, 1, 1)]),
        (CAP_GPIO_READ, vec![w(op::GPIO_READ, 0, 1, 1)]),
        (CAP_GPIO_CLOSE, vec![w(op::GPIO_CLOSE, 0, 0, 1), 0]),
        (CAP_TIME_SLEEP_MS, vec![w(op::SLEEP, 0, 1, 0)]),
        (CAP_TIME_NOW_MS, vec![w(op::NOW, 0, 1, 0)]),
    ];
    for (id, body) in &cases {
        let words = image(body, 1);
        assert_eq!(verdict(&listing_module(&[*id]), &words), Ok(()), "{id}");
        assert_eq!(
            verdict(&listing_module(&[CAP_PWM_WRITE]), &words),
            Err(CheckError::Call),
            "{id}"
        );
    }
}

#[test]
fn a_bridged_call_needs_the_module_to_call_it() {
    let words = image(&bridge(CAP_WATCHDOG_KICK, 8, CHECKED, 1), 1);
    let calls = listing_module(&[CAP_WATCHDOG_KICK]);
    assert_eq!(verdict(&calls, &words), Ok(()));
    assert_eq!(verdict(&listing_module(&[]), &words), Err(CheckError::Call));
}

/// The same arity, the same operand and the same result kind, so that only
/// the dedicated-id rule tells them apart.
#[test]
fn the_bridge_refuses_a_dedicated_id_of_the_same_shape() {
    let ids = [CAP_NETWORK_TCP_CONNECTED, CAP_GPIO_READ];
    let good = bridge(CAP_NETWORK_TCP_CONNECTED, 8, RESULT, 1);
    let renamed = u32::from(CAP_GPIO_READ) | 1 << 16;
    bridged(&ids, &good, 1, renamed, CheckError::Call);
}

#[test]
fn the_bridge_refuses_a_wrong_number_of_arguments() {
    let ids = [CAP_WATCHDOG_KICK];
    let good = bridge(CAP_WATCHDOG_KICK, 8, CHECKED, 1);
    let one_more = u32::from(CAP_WATCHDOG_KICK) | 1 << 16;
    bridged(&ids, &good, 1, one_more, CheckError::Call);
}

#[test]
fn the_bridge_refuses_a_call_whose_result_is_bytes() {
    // Built to satisfy every other rule of a call with a result.
    let good = bridge(CAP_UART_READ, 8, RESULT, 1);
    let ids = [CAP_UART_READ, CAP_I2C_READ];
    breaks(
        &ids,
        (&good, 1),
        (&bridge(CAP_I2C_READ, 8, RESULT, 1), 1),
        CheckError::Call,
    );
}

#[test]
fn the_bridge_flags_say_what_the_call_does() {
    let ids = [CAP_UART_READ, CAP_WATCHDOG_KICK, CAP_NETWORK_TCP_CLOSE];
    let module = listing_module(&ids);
    let read = |flags| image(&bridge(CAP_UART_READ, 8, flags, 1), 1);
    let kick = |flags| image(&bridge(CAP_WATCHDOG_KICK, 8, flags, 1), 1);
    assert_eq!(verdict(&module, &read(RESULT)), Ok(()));
    // A result the flags deny, a result that is not there, an unknown bit.
    assert_eq!(verdict(&module, &read(CHECKED)), Err(CheckError::Field));
    assert_eq!(verdict(&module, &kick(RESULT)), Err(CheckError::Field));
    assert_eq!(verdict(&module, &kick(CHECKED | 8)), Err(CheckError::Field));
    let close = CHECKED | op::BRIDGE_CLOSES;
    assert_eq!(
        verdict(&module, &kick(close)),
        Err(CheckError::Field),
        "a close that is not one"
    );
}

#[test]
fn a_bridged_result_is_not_written_to_a_constant_slot() {
    let good = bridge(CAP_UART_READ, 8, RESULT, 1);
    let bad = bridge(CAP_UART_READ, constant(), RESULT, 1);
    breaks(
        &[CAP_UART_READ],
        (&good, 1),
        (&bad, 1),
        CheckError::ConstantWrite,
    );
}

/// With no result the destination only records the depth: any stack position,
/// or the slot just past a full stack, and nothing else.
#[test]
fn a_bridged_call_with_no_result_records_a_stack_depth() {
    let ids = [CAP_WATCHDOG_KICK];
    let at = |dest| bridge(CAP_WATCHDOG_KICK, dest, CHECKED, 1);
    for (bad, good) in [(7, 8), (STACK_END + 1, STACK_END)] {
        breaks(&ids, (&at(good), 1), (&at(bad), 1), CheckError::Slot);
    }
}

#[test]
fn a_bridged_argument_has_a_tag_the_call_accepts() {
    // uart.write takes a u8 above a handle: a bool is neither.
    let ids = [CAP_UART_WRITE];
    let good = bridge(CAP_UART_WRITE, 8, CHECKED, 1);
    bridged(&ids, &good, 2, u32::from(op::TAG_BOOL), CheckError::Field);
    bridged(&ids, &good, 3, u32::from(op::TAG_U8), CheckError::Field);
    // A code that is no tag at all.
    bridged(&ids, &good, 2, 200, CheckError::Field);
}

#[test]
fn a_bridged_arguments_upper_half_is_zero_and_its_slot_is_readable() {
    let ids = [CAP_UART_WRITE];
    let good = bridge(CAP_UART_WRITE, 8, CHECKED, 1);
    bridged(&ids, &good, 2, good[2] | 1 << 16, CheckError::Field);
    let limit = u32::from(port().slot_limit());
    bridged(&ids, &good, 2, good[2] | limit << 8, CheckError::Slot);
}

fn bytes_word(offset: u32, len: u32) -> u32 {
    u32::from(op::TAG_BYTES) | offset << 8 | len << 24
}

#[test]
fn a_bytes_argument_lies_in_the_constant_pool() {
    let ids = [CAP_I2C_WRITE];
    let mut good = bridge(CAP_I2C_WRITE, 8, CHECKED, 1);
    good[2] = bytes_word(0, POOL.len() as u32);
    bridged(
        &ids,
        &good,
        2,
        bytes_word(1, POOL.len() as u32),
        CheckError::Field,
    );
    bridged(&ids, &good, 2, bytes_word(0, 5), CheckError::Field);
}

#[test]
fn a_bytes_argument_fits_a_byte_buffer() {
    // A pool long enough that only the buffer's size refuses.
    let mut asm = Assembler::new();
    asm.op(call(CAP_I2C_WRITE));
    for _ in 1..INSTRUCTIONS {
        asm.op(Op::Nop);
    }
    let code = asm.assemble_code().expect("no labels");
    let module = wrap(MAX_STACK as u8, 0, &code, &[7; 64]);
    let mut words = bridge(CAP_I2C_WRITE, 8, CHECKED, 1);
    for (len, expected) in [(32, Ok(())), (33, Err(CheckError::Field))] {
        words[2] = bytes_word(0, len);
        assert_eq!(verdict(&module, &image(&words, 1)), expected, "{len}");
    }
}

#[test]
fn only_a_bytes_operand_takes_bytes() {
    let ids = [CAP_UART_WRITE];
    let good = bridge(CAP_UART_WRITE, 8, CHECKED, 1);
    bridged(&ids, &good, 2, bytes_word(0, 1), CheckError::Field);
}

#[test]
fn close_masks_name_only_locals_and_stack_positions() {
    let ids = [CAP_NETWORK_TCP_CLOSE];
    let good = bridge(CAP_NETWORK_TCP_CLOSE, 8, CHECKED | op::BRIDGE_CLOSES, 1);
    bridged(&ids, &good, 3, 0x100, CheckError::Field);
    // At 32 positions every bit of the stack mask is a position.
    if MAX_STACK < 32 {
        bridged(&ids, &good, 4, 1 << (MAX_STACK % 32), CheckError::Slot);
        breaks(
            &[CAP_GPIO_CLOSE],
            (&[w(op::GPIO_CLOSE, 0, 0, 1), 0], 1),
            (&[w(op::GPIO_CLOSE, 0, 0, 1), 1 << (MAX_STACK % 32)], 1),
            CheckError::Slot,
        );
    }
}

#[test]
fn an_opened_pins_mode_is_one_readable_slot() {
    let good = [w(op::GPIO_OPEN, 0, 1, 1), 2];
    let ids = [CAP_GPIO_OPEN];
    breaks(&ids, (&good, 1), (&[good[0], 0x102], 1), CheckError::Field);
    breaks(
        &ids,
        (&good, 1),
        (&[good[0], u32::from(temporary())], 1),
        CheckError::Temporary,
    );
}

#[test]
fn a_returned_value_has_a_tag_and_a_stack_position() {
    let ret = |c, tag| [w(op::RETURN, 0, 1, c), tag];
    let tags = u32::from(op::TAG_BYTES);
    breaks(&[], (&ret(0, 4), 1), (&ret(0, tags), 1), CheckError::Field);
    breaks(
        &[],
        (&ret(MAX_STACK as u8 - 1, 4), 1),
        (&ret(MAX_STACK as u8, 4), 1),
        CheckError::Field,
    );
}

// ---- check points ----

/// A call that may wait, emitted without its check point, must be the last
/// thing that runs.
#[test]
fn nothing_runs_after_a_call_that_has_no_check_point() {
    let rule = CheckError::CheckPoint;
    let jump = w(op::JMP, 0, 1, 0);
    let sleep = |code| w(code, 0, 1, 0);
    let ids = [CAP_TIME_SLEEP_MS];
    breaks(
        &ids,
        (&[sleep(op::SLEEP), jump], 2),
        (&[sleep(op::SLEEP_LAST), jump], 2),
        rule,
    );
    let ids = [CAP_WATCHDOG_KICK];
    let followed = |flags| {
        let mut body = bridge(CAP_WATCHDOG_KICK, 8, flags, 1);
        body.push(jump);
        body
    };
    breaks(&ids, (&followed(CHECKED), 2), (&followed(0), 2), rule);
    // Moves, counts and constant loads execute no bytecode.
    let mut tail = bridge(CAP_WATCHDOG_KICK, 8, 0, 1);
    tail.extend([MOVE, w(op::COUNT, 1, 0, 0), w(op::LOADK, 0, 1, 0)]);
    tail.extend([w(op::LOADK32, 0, 0, 0), 5]);
    let module = listing_module(&ids);
    assert_eq!(verdict(&module, &image(&tail, 2)), Ok(()));
}

// ---------------------------------------------------------------------------
// The rules, stated a second time
// ---------------------------------------------------------------------------

/// Whether `words` is well formed for `module`: BVM25's "The image check",
/// written again, from the specification, with no code of the checker's.
pub fn well_formed(module: &Module<'_>, capabilities: CapabilitySet, words: &[u32]) -> bool {
    rules(module, capabilities, words).is_some()
}

fn rules(module: &Module<'_>, capabilities: CapabilitySet, words: &[u32]) -> Option<()> {
    let size = words.len();
    let port = port();
    let need = |ok: bool| ok.then_some(());
    need(size.is_power_of_two() && size <= 2048)?;
    let mut ids = [0u16; 64];
    let found = collect_required_capabilities(module, &mut ids).ok()?;
    let ids = &ids[..found];
    need(ids.iter().all(|&id| capabilities.supports(id)))?;
    let mut instructions = 0u32;
    let mut ip = 0;
    while let Ok((_, next)) = decode_next(module.code, ip) {
        instructions += 1;
        ip = next;
    }

    // The frame: 8 locals, the stack, the constant slots, the temporary.
    let stack_end = 8 + port.max_stack;
    let temp = stack_end + port.constant_slots;
    let read = |slot: u8| need(slot < temp);
    let write = |slot: u8| need(slot < stack_end);
    let zero = |value: u32| need(value == 0);
    let mask = |value: u32| need(u64::from(value) >> port.max_stack == 0);
    let calls = |id: u16| need(ids.contains(&id));
    let fields = |at: usize| words.get(at).map(|w| w.to_le_bytes());
    let word = |at: usize| words.get(at).copied();

    let mut at = 0;
    while let Some([op::LOADK32, a, b, c]) = fields(at) {
        if !(stack_end..temp).contains(&a) {
            break;
        }
        need(b == 0 && c == 0)?;
        word(at + 1)?;
        at += 2;
    }

    let mut starts = Vec::new();
    let mut jumps = Vec::new();
    // Each operation's address, code and count, for the charge bound.
    let mut charged = Vec::new();
    let prologue_words = at / 2;
    let mut counted = 0u32;
    let mut last_call_seen = false;
    let halt = loop {
        let [code, a, b, c] = fields(at)?;
        starts.push(at);
        if code == op::HALT && a == 0 {
            need(b <= port.max_stack && c == 0)?;
            break at;
        }
        if code == op::MOV && a == temp {
            // The swap: t = x, x = y, y = t.
            let [second, x, y, c2] = fields(at + 1)?;
            need(second == op::MOV && x == b && c == 0 && c2 == 0)?;
            need(word(at + 2)? == op::word(op::MOV, y, temp, 0))?;
            write(x)?;
            write(y)?;
            for i in 0..3 {
                charged.push((at + i, op::MOV, None));
            }
            at += 3;
            continue;
        }
        if last_call_seen {
            need([op::MOV, op::COUNT, op::LOADK, op::LOADK32].contains(&code))?;
        }
        let mut length = 1;
        let mut count = None;
        match code {
            op::COUNT => {
                need(b == 0 && c == 0)?;
                count = Some(a);
            }
            op::MOV | op::NEZ => {
                need(c == 0)?;
                write(a)?;
                read(b)?;
            }
            op::LOADK => write(a)?,
            op::LOADK32 => {
                need(b == 0 && c == 0)?;
                write(a)?;
                word(at + 1)?;
                length = 2;
            }
            _ if (op::BINARY_REG..op::BINARY_SMALL).contains(&code) => {
                write(a)?;
                read(b)?;
                read(c)?;
            }
            _ if (op::BINARY_SMALL..op::BINARY_LITERAL).contains(&code) => {
                write(a)?;
                read(b)?;
            }
            _ if (op::BINARY_LITERAL..op::NEZ).contains(&code) => {
                need(c == 0)?;
                write(a)?;
                read(b)?;
                word(at + 1)?;
                length = 2;
            }
            op::JMP | op::JZ | op::JNZ => {
                // A backward jump records the depth a pause there reports.
                let backward = (c as i8) < 0;
                if code == op::JMP {
                    need(a <= if backward { port.max_stack } else { 0 })?;
                } else {
                    read(a)?;
                    need(!backward || (8..stack_end).contains(&a))?;
                }
                count = Some(b);
                jumps.push((at, c as i8));
            }
            op::GPIO_OPEN => {
                calls(CAP_GPIO_OPEN)?;
                write(a)?;
                read(b)?;
                count = Some(c);
                let mode = word(at + 1)?;
                zero(mode >> 8)?;
                read(mode as u8)?;
                length = 2;
            }
            op::GPIO_WRITE => {
                calls(CAP_GPIO_WRITE)?;
                read(a)?;
                read(b)?;
                count = Some(c);
            }
            op::GPIO_READ => {
                calls(CAP_GPIO_READ)?;
                write(a)?;
                read(b)?;
                count = Some(c);
            }
            op::GPIO_CLOSE => {
                calls(CAP_GPIO_CLOSE)?;
                read(a)?;
                count = Some(c);
                mask(word(at + 1)?)?;
                length = 2;
            }
            op::SLEEP | op::SLEEP_LAST => {
                calls(CAP_TIME_SLEEP_MS)?;
                need(c <= port.max_stack)?;
                read(a)?;
                count = Some(b);
                last_call_seen |= code == op::SLEEP_LAST;
            }
            op::NOW => {
                calls(CAP_TIME_NOW_MS)?;
                need(c == 0)?;
                write(a)?;
                count = Some(b);
            }
            op::BRIDGE => {
                count = Some(c);
                let header = word(at + 1)?;
                let (id, arguments) = (header as u16, (header >> 16) as usize);
                calls(id)?;
                need(
                    ![
                        CAP_GPIO_OPEN,
                        CAP_GPIO_WRITE,
                        CAP_GPIO_READ,
                        CAP_GPIO_CLOSE,
                        CAP_TIME_SLEEP_MS,
                        CAP_TIME_NOW_MS,
                    ]
                    .contains(&id),
                )?;
                let row = call_signature(id)?;
                need(arguments == row.operands.len())?;
                need(row.result != Some(CallResult::Value(TypeSet::BYTES)))?;
                let (checked, result, closes) = (b & 1 != 0, b & 2 != 0, b & 4 != 0);
                need(b < 8 && result == row.result.is_some() && closes == row.closes_handle)?;
                if result {
                    write(a)?;
                } else {
                    need((8..=stack_end).contains(&a))?;
                }
                for (i, &accepted) in row.operands.iter().enumerate() {
                    let argument = word(at + 2 + i)?;
                    let tag = argument as u8;
                    if tag == op::TAG_BYTES {
                        let offset = (argument >> 8 & 0xFFFF) as usize;
                        let len = (argument >> 24) as usize;
                        need(accepted == TypeSet::BYTES && len <= 32)?;
                        need(offset + len <= module.const_pool.len())?;
                    } else {
                        need(accepted.contains(*TAGS.get(usize::from(tag))?))?;
                        zero(argument >> 16)?;
                        read((argument >> 8) as u8)?;
                    }
                }
                length = 2 + arguments;
                if closes {
                    zero(word(at + length)? >> 8)?;
                    mask(word(at + length + 1)?)?;
                    length += 2;
                }
                last_call_seen |= !checked;
            }
            op::HALT => {
                count = Some(a);
                need(c == 0 && b <= port.max_stack)?;
            }
            op::RETURN => {
                read(a)?;
                count = Some(b);
                need(c < port.max_stack && word(at + 1)? < u32::from(op::TAG_BYTES))?;
                length = 2;
            }
            _ => return None,
        }
        charged.push((at, code, count));
        if let Some(count) = count {
            need(count > 0)?;
            counted += u32::from(count);
        }
        at += length;
        need(at < size)?;
    };
    need(counted == instructions)?;
    need(halt + 2 < size && words[halt + 1..].iter().all(|&w| w == 0))?;
    let mut targets = Vec::new();
    for (from, offset) in jumps {
        let target = (from + 1).checked_add_signed(isize::from(offset))?;
        need(starts.contains(&target))?;
        targets.push(target);
    }
    // No word charges more than its flush segment's words allow.
    let most = |code: u8| -> u32 {
        match code {
            op::COUNT | op::GPIO_OPEN | op::BRIDGE => 4,
            c if (op::BINARY_REG..op::NEZ).contains(&c) => 4,
            op::NEZ | op::JZ | op::JNZ | op::GPIO_WRITE | op::GPIO_READ => 3,
            op::MOV | op::LOADK | op::LOADK32 | op::GPIO_CLOSE => 2,
            op::SLEEP | op::SLEEP_LAST | op::NOW | op::RETURN => 2,
            _ => 1,
        }
    };
    let mut allowed = prologue_words as u32 * 2;
    for (at, code, count) in charged {
        if targets.contains(&at) {
            allowed = 0;
        }
        match count {
            Some(count) => {
                need(u32::from(count) <= allowed + most(code))?;
                allowed = 0;
            }
            None => allowed += most(code),
        }
    }
    Some(())
}
