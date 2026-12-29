//! BVM25, "What a dispatched word may charge": every flush segment of every
//! image charges at most what its words allow, so that counted instructions
//! cannot outrun dispatches.
//!
//! ```text
//!   |<------------ segment ------------>|<--- segment --->|
//!    MOV  ADD  ...  the word that charges   ...       JNZ
//!         count in that word  <=  c(MOV) + c(ADD) + ... + c(itself)
//! ```
//!
//! The table of `c(w)` is written again here, from the specification.

use std::collections::BTreeSet;

use board_vm_asm::Assembler;
use board_vm_ir::{Op, CAP_WATCHDOG_KICK};
use board_vm_runtime::fast::op;

use super::common::*;

fn most(code: u8) -> u32 {
    match code {
        op::COUNT | op::GPIO_OPEN | op::BRIDGE => 4,
        c if (op::BINARY_REG..op::NEZ).contains(&c) => 4,
        op::NEZ | op::JZ | op::JNZ | op::GPIO_WRITE | op::GPIO_READ => 3,
        op::MOV | op::LOADK | op::LOADK32 | op::GPIO_CLOSE => 2,
        op::SLEEP | op::SLEEP_LAST | op::NOW | op::RETURN => 2,
        _ => 1,
    }
}

/// The count a word takes, if it takes one.
fn count([code, a, b, c]: [u8; 4]) -> Option<u32> {
    Some(u32::from(match code {
        op::COUNT | op::HALT => a,
        op::JMP | op::JZ | op::JNZ | op::SLEEP | op::SLEEP_LAST | op::NOW | op::RETURN => b,
        op::GPIO_OPEN | op::GPIO_WRITE | op::GPIO_READ | op::GPIO_CLOSE | op::BRIDGE => c,
        _ => return None,
    }))
}

#[track_caller]
fn every_segment_is_within_its_words(words: &[u32]) {
    let ops = operations(words);
    let targets: BTreeSet<usize> = ops
        .iter()
        .filter(|(_, [code, ..])| matches!(*code, op::JMP | op::JZ | op::JNZ))
        .map(|&(at, [.., c])| (at + 1).wrapping_add_signed(isize::from(c as i8)))
        .collect();
    let mut allowed = 0;
    for (at, fields) in ops {
        // A segment also starts wherever a jump lands.
        if targets.contains(&at) {
            allowed = 0;
        }
        match count(fields) {
            Some(n) => {
                assert!(
                    n <= allowed + most(fields[0]),
                    "word {at} charges {n}, its segment allows {}{}",
                    allowed + most(fields[0]),
                    listing(words)
                );
                allowed = 0;
            }
            None => allowed += most(fields[0]),
        }
    }
}

/// `before` copies of `body` in a straight line, then `inside` copies in a
/// counted loop. (A bytecode jump reaches 128 bytes, so only the straight
/// part can be long.)
fn filled(before: usize, inside: usize, body: &[Op]) -> Vec<u8> {
    module_of(0, |asm: &mut Assembler| {
        asm.op(Op::PushU8(7)).op(Op::LocalSet(4));
        for _ in 0..before {
            for &op in body {
                asm.op(op);
            }
        }
        asm.op(Op::PushU16(3)).op(Op::LocalSet(5));
        let top = asm.label();
        asm.bind(top);
        for _ in 0..inside {
            for &op in body {
                asm.op(op);
            }
        }
        for op in [Op::LocalGet(5), Op::PushU8(1), Op::SubU32, Op::LocalSet(5)] {
            asm.op(op);
        }
        asm.op(Op::LocalGet(5)).op(Op::NezU32);
        asm.jump_if_true(top);
    })
}

/// Instructions that emit nothing, or nearly nothing, piled up.
const FILLS: [&[Op]; 6] = [
    &[Op::Nop],
    &[Op::PushU8(1), Op::Drop],
    &[Op::PushU8(1), Op::Dup, Op::Drop, Op::Drop],
    &[Op::PushU8(1), Op::PushTrue, Op::Swap, Op::Drop, Op::Drop],
    &[Op::LocalGet(4), Op::Drop],
    &[Op::LocalGet(4), Op::LocalSet(3)],
];

#[test]
fn code_that_emits_nothing_is_padded_to_the_charge_bound() {
    let mut bench = Bench::new();
    for body in FILLS {
        let loop_limit = 90 / (2 * body.len());
        let straight = (0..24).chain([63, 64, 65, 100, 127, 200, 254, 255, 256, 300, 600]);
        let shapes = straight
            .map(|n| (n, 0))
            .chain((0..=loop_limit).map(|n| (0, n)));
        for (before, inside) in shapes {
            let bytes = filled(before, inside, body);
            let (_, words) = bench
                .translate(&parse(&bytes))
                .unwrap_or_else(|reason| panic!("{body:?} {before} {inside}: {reason:?}"));
            every_segment_is_within_its_words(&words);
            // Padding changes no count: every budget stops where the stack
            // interpreter stops.
            if before <= 24 || before == 256 {
                for budget in (1..60).chain([200, 1_000, 100_000]) {
                    assert_eq!(bench.compare(&bytes, Plan::budget(budget)), Ok(true));
                    assert_eq!(bench.compare(&bytes, Plan::sliced(budget, 30)), Ok(true));
                }
            }
        }
    }
}

#[test]
fn every_generated_image_is_within_the_charge_bound() {
    let mut bench = Bench::new();
    let mut images = 0u32;
    for seed in 0..20_000 {
        let Some(bytes) = generate(seed) else {
            continue;
        };
        if let Ok((_, words)) = bench.translate(&parse(&bytes)) {
            every_segment_is_within_its_words(&words);
            images += 1;
        }
    }
    assert!(images > 5_000, "{images}");
}

/// A jump to a label does not run the words before it, so they lend nothing
/// to what follows. Here those words are the ones that put constants in their
/// slots on the way into a loop, with nothing left pending: a call has just
/// taken the count.
#[test]
fn the_words_that_fall_into_a_target_lend_it_nothing() {
    let mut bench = Bench::new();
    for constants in 1..4 {
        for nops in 0..24 {
            let bytes = module_of(0, |asm| {
                asm.op(Op::PushU16(3)).op(Op::LocalSet(5));
                for value in 0..constants {
                    asm.op(Op::PushU32(70_000 + value));
                }
                asm.op(call(CAP_WATCHDOG_KICK));
                let top = asm.label();
                asm.bind(top);
                for _ in 0..nops {
                    asm.op(Op::Nop);
                }
                for op in [Op::LocalGet(5), Op::PushU8(1), Op::SubU32, Op::LocalSet(5)] {
                    asm.op(op);
                }
                asm.op(Op::LocalGet(5)).op(Op::NezU32);
                asm.jump_if_true(top);
            });
            let (_, words) = bench.translate(&parse(&bytes)).expect("an image");
            every_segment_is_within_its_words(&words);
        }
    }
}

/// The table the translator uses is the one above, and `R` is its largest.
#[test]
fn the_charge_table_is_the_specified_one() {
    for code in 0..op::END {
        assert_eq!(u32::from(op::charge(code)), most(code), "{code}");
        assert!(op::charge(code) <= op::MAX_CHARGE);
        assert_eq!(
            op::charges(code),
            count([code, 0, 0, 0]).is_some(),
            "{code}"
        );
    }
}
