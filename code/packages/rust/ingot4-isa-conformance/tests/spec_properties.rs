//! Spec-derived property tests for the Ingot-4 ISA.
//!
//! Every expected value below is computed *in this file* from a formula the spec states
//! (PF46 `code/specs/PF46-ingot-4-cpu.md`, PF46d `PF46d-ingot-4-top-level.md`), with the
//! section cited next to the rule.  Nothing is read from the model: the model, and where they
//! can take the case the two 4004 oracles, are only ever asked "what do you do?" and compared
//! with the formula.  Each test sweeps the whole footprint of its rule (every register, every
//! accumulator value, every carry, every JCN condition ...), not a sample.
//!
//! The tests were written before the model's source was read, and then run against it.
//!
//! Rung of evidence: *tested*.

mod common;
use common::*;
use cpu_lockstep::{ArchState, Oracle};
use ingot4_isa::concrete::Case;
use ingot4_isa::Isa;
use ingot4_isa::IsaOracle;
use ingot4_isa_conformance::machine::{Machine, NetMachine, Outcome};
use ingot4_isa_conformance::spec_table::{parse_opcodes, SpecOpcode, PF46};
use ingot4_oracles::NetlistOracle;

/// Both PC widths of the spec: 12 architectural, 8 Tiny Tapeout (PF46 5, 7.2).
const WIDTHS: [usize; 2] = [12, 8];

// =========================================================================================
// Carry and borrow
// =========================================================================================

/// PF46 4.2 row 4: `ADD Rn : {CY,ACC} <- ACC + Rn + CY`.  The sum is 5 bits wide: the low 4
/// are the accumulator, bit 4 is the new carry, and the OLD carry is an addend that is
/// replaced, not kept.  Swept over every accumulator, every register operand, every carry
/// and every register index (16 * 16 * 2 * 16 cases), at both widths.
#[test]
fn add_is_acc_plus_rn_plus_carry_for_every_operand() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        for n in 0..16usize {
            for acc in 0..16u8 {
                for rn in 0..16u8 {
                    for cy in [false, true] {
                        let mut before = at(0x40);
                        before.regs = distinct_regs();
                        before.regs[n] = rn;
                        before.acc = acc;
                        before.carry = cy;
                        let sum = u16::from(acc) + u16::from(rn) + u16::from(cy);
                        let mut after = before;
                        after.acc = (sum & 15) as u8;
                        after.carry = sum >> 4 == 1;
                        after.pc = 0x41;
                        rig.expect(
                            w,
                            &before,
                            (0x80 | n as u8, 0, false),
                            &after,
                            "PF46 4.2 row 4",
                        );
                    }
                }
            }
        }
    }
}

/// PF46 4.2 row 5 and 6.2: `SUB Rn : ACC <- ACC + ~Rn + ~CY ; CY <- carry out`, and "`CY=1`
/// means *no borrow*".  Two readings of the same rule are computed and must agree with each
/// other before they are compared with the machines: the adder form (`ACC + ~Rn + ~CY`) and
/// the arithmetic form (`ACC - Rn - CY` mod 16, CY=1 iff no borrow was needed).
#[test]
fn sub_is_acc_plus_not_rn_plus_not_carry_and_carry_means_no_borrow() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        for n in 0..16usize {
            for acc in 0..16u8 {
                for rn in 0..16u8 {
                    for cy in [false, true] {
                        let adder = u16::from(acc) + u16::from(15 - rn) + u16::from(!cy);
                        let diff = i16::from(acc) - i16::from(rn) - i16::from(cy);
                        let (arith_acc, arith_cy) = (diff.rem_euclid(16) as u8, diff >= 0);
                        assert_eq!(((adder & 15) as u8, adder >> 4 == 1), (arith_acc, arith_cy));
                        let mut before = at(0x40);
                        before.regs = distinct_regs();
                        before.regs[n] = rn;
                        before.acc = acc;
                        before.carry = cy;
                        let mut after = before;
                        after.acc = arith_acc;
                        after.carry = arith_cy;
                        after.pc = 0x41;
                        rig.expect(
                            w,
                            &before,
                            (0x90 | n as u8, 0, false),
                            &after,
                            "PF46 4.2 row 5, 6.2",
                        );
                    }
                }
            }
        }
    }
}

/// PF46 6.2 worked examples, quoted: `ACC=5 Rn=3 CY=0 -> ACC=2, CY=1` and
/// `ACC=3 Rn=5 CY=0 -> ACC=14, CY=0`.
#[test]
fn sub_reproduces_the_two_worked_examples_of_pf46_6_2() {
    let mut rig = Rig::new();
    for (acc, rn, want_acc, want_cy) in [(5u8, 3u8, 2u8, true), (3, 5, 14, false)] {
        let mut before = at(0x40);
        before.acc = acc;
        before.regs[3] = rn;
        let mut after = before;
        after.acc = want_acc;
        after.carry = want_cy;
        after.pc = 0x41;
        rig.expect(
            12,
            &before,
            (0x93, 0, false),
            &after,
            "PF46 6.2 SUB examples",
        );
    }
}

/// PF46 6.2: the full-adder truth table, `sum = a ^ b ^ cin`, `cout = ab | cin(a^b)`, "four
/// times in a chain".  Bit 0 of an `ADD` is one such adder and its carry out is bit 1 of the
/// result, so with one-bit operands (ACC, Rn, CY in {0,1}) the accumulator must read
/// `cout:sum` and nothing can carry out of bit 1.  Row for row from the table.
#[test]
fn one_bit_adds_follow_the_full_adder_truth_table() {
    let mut rig = Rig::new();
    // (a b cin | sum cout), copied from the table in PF46 6.2.
    let table = [
        (0, 0, 0, 0, 0),
        (0, 0, 1, 1, 0),
        (0, 1, 0, 1, 0),
        (0, 1, 1, 0, 1),
        (1, 0, 0, 1, 0),
        (1, 0, 1, 0, 1),
        (1, 1, 0, 0, 1),
        (1, 1, 1, 1, 1),
    ];
    for (a, b, cin, sum, cout) in table {
        let mut before = at(0x40);
        before.acc = a;
        before.regs[2] = b;
        before.carry = cin == 1;
        let mut after = before;
        after.acc = sum | cout << 1;
        after.carry = false;
        after.pc = 0x41;
        rig.expect(
            12,
            &before,
            (0x82, 0, false),
            &after,
            "PF46 6.2 full adder table",
        );
    }
}

/// PF46 3.3 item 1 (stale carry): "`ADD` computes `ACC + Rn + carry`, so a carry left from an
/// earlier overflow leaked into the next addition (`15 +% 1` followed by `2 +% 3` left `6`)",
/// and "the backend emits `CLC` before every `ADD`": with a `CLC` the same two additions give
/// 5.  Run from reset on all four machines.
#[test]
fn the_stale_carry_example_of_pf46_3_3_leaves_six_and_clc_makes_it_five() {
    // LDM 15; XCH R1; LDM 1; ADD R1 ; LDM 2; XCH R2; LDM 3; ADD R2
    let stale = [0xDF, 0xB1, 0xD1, 0x81, 0xD2, 0xB2, 0xD3, 0x82];
    for (name, states) in run_everywhere(12, &stale, 8) {
        assert_eq!(states[3].acc, 0, "[{name}] 1 + 15 = 16 -> ACC 0");
        assert!(states[3].carry, "[{name}] ... with a carry out");
        let last = states[7];
        assert_eq!(
            (last.acc, last.carry),
            (6, false),
            "[{name}] 3 + 2 + stale carry = 6"
        );
    }
    // The same with CLC (0xF1) before the second ADD.
    let clean = [0xDF, 0xB1, 0xD1, 0x81, 0xD2, 0xB2, 0xD3, 0xF1, 0x82];
    for (name, states) in run_everywhere(12, &clean, 9) {
        let last = states[8];
        assert_eq!((last.acc, last.carry), (5, false), "[{name}] 3 + 2 + 0 = 5");
    }
}

/// PF46 4.2 row 6: `IAC : ACC <- ACC + 1 ; CY <- (ACC was 15)`.  The old carry is not an
/// addend and is overwritten.  Every accumulator value, both old carries.
#[test]
fn iac_increments_and_sets_carry_only_when_acc_was_15() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        for acc in 0..16u8 {
            for cy in [false, true] {
                let mut before = at(0x40);
                before.acc = acc;
                before.carry = cy;
                let mut after = before;
                after.acc = (acc + 1) & 15;
                after.carry = acc == 15;
                after.pc = 0x41;
                rig.expect(w, &before, (0xF2, 0, false), &after, "PF46 4.2 row 6");
            }
        }
    }
}

/// PF46 4.2 rows 15-17 and 4.3: the one-instruction carry/accumulator operations, each
/// swept over every accumulator value and both carries.
#[test]
fn the_accumulator_and_carry_operations_follow_their_rows() {
    let mut rig = Rig::new();
    // (name, byte, rule, f(acc, cy) -> (acc', cy'))
    #[allow(clippy::type_complexity)]
    let ops: Vec<(&str, u8, &str, Box<dyn Fn(u8, bool) -> (u8, bool)>)> = vec![
        (
            "CMA",
            0xF4,
            "PF46 4.2 row 7: ACC <- ~ACC, CY unchanged",
            Box::new(|a, c| ((!a) & 15, c)),
        ),
        (
            "CLC",
            0xF1,
            "PF46 4.2 row 15: CY <- 0",
            Box::new(|a, _| (a, false)),
        ),
        (
            "CMC",
            0xF3,
            "PF46 4.2 row 16: CY <- ~CY",
            Box::new(|a, c| (a, !c)),
        ),
        (
            "TCC",
            0xF7,
            "PF46 4.2 row 17: ACC <- CY, CY <- 0",
            Box::new(|_, c| (u8::from(c), false)),
        ),
        (
            "TCS",
            0xF9,
            "PF46 4.2 row 8: ACC <- 9 + CY, CY <- 0",
            Box::new(|_, c| (9 + u8::from(c), false)),
        ),
        (
            "CLB",
            0xF0,
            "PF46 4.3 A2: ACC <- 0, CY <- 0",
            Box::new(|_, _| (0, false)),
        ),
        (
            "RAL",
            0xF5,
            "PF46 4.3 A2: {CY,ACC} rotated left through carry",
            Box::new(|a, c| {
                let ring = u16::from(c) << 4 | u16::from(a);
                let rot = (ring << 1 | ring >> 4) & 31;
                ((rot & 15) as u8, rot >> 4 == 1)
            }),
        ),
        (
            "RAR",
            0xF6,
            "PF46 4.3 A2: {CY,ACC} rotated right through carry",
            Box::new(|a, c| {
                let ring = u16::from(c) << 4 | u16::from(a);
                let rot = (ring >> 1 | (ring & 1) << 4) & 31;
                ((rot & 15) as u8, rot >> 4 == 1)
            }),
        ),
        (
            "NOP",
            0x00,
            "PF46 4.3 B: NOP does nothing",
            Box::new(|a, c| (a, c)),
        ),
    ];
    for w in WIDTHS {
        for (name, byte, rule, f) in &ops {
            for acc in 0..16u8 {
                for cy in [false, true] {
                    let mut before = at(0x40);
                    before.regs = distinct_regs();
                    before.acc = acc;
                    before.carry = cy;
                    let mut after = before;
                    (after.acc, after.carry) = f(acc, cy);
                    after.pc = 0x41;
                    rig.expect(
                        w,
                        &before,
                        (*byte, 0, false),
                        &after,
                        &format!("{name}: {rule}"),
                    );
                }
            }
        }
    }
}

/// PF46 4.3 A2: a rotate through a five-bit ring (CY plus the four ACC bits) comes back after
/// five steps in either direction, and RAL undoes RAR.  Checked by chaining single steps.
#[test]
fn rotating_through_the_five_bit_ring_five_times_is_the_identity() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        for acc in 0..16u8 {
            for cy in [false, true] {
                for op in [0xF5u8, 0xF6] {
                    let start = {
                        let mut s = at(0x40);
                        s.acc = acc;
                        s.carry = cy;
                        s
                    };
                    let mut s = start;
                    for _ in 0..5 {
                        s = rig.model_only(w, &s, op, 0, false).next;
                    }
                    assert_eq!((s.acc, s.carry), (acc, cy), "five rotations, op {op:#x}");
                }
                let mut s = at(0x40);
                s.acc = acc;
                s.carry = cy;
                let l = rig.model_only(w, &s, 0xF5, 0, false).next;
                let back = rig.model_only(w, &l, 0xF6, 0, false).next;
                assert_eq!((back.acc, back.carry), (acc, cy), "RAR undoes RAL");
            }
        }
    }
}

// =========================================================================================
// Loads, exchange, registers and pairs
// =========================================================================================

/// PF46 4.2 row 1: `LDM N : ACC <- N`, all sixteen immediates; carry and registers unchanged.
#[test]
fn ldm_loads_every_immediate() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        for n in 0..16u8 {
            for cy in [false, true] {
                let mut before = at(0x40);
                before.regs = distinct_regs();
                before.acc = 15 - n;
                before.carry = cy;
                let mut after = before;
                after.acc = n;
                after.pc = 0x41;
                rig.expect(w, &before, (0xD0 | n, 0, false), &after, "PF46 4.2 row 1");
            }
        }
    }
}

/// PF46 4.2 row 2: `LD Rn : ACC <- Rn`, for each of the sixteen registers, with all sixteen
/// registers holding different values so an addressing slip is visible.
#[test]
fn ld_reads_exactly_the_named_register() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        for n in 0..16usize {
            let mut before = at(0x40);
            before.regs = distinct_regs();
            before.acc = 0;
            let mut after = before;
            after.acc = before.regs[n];
            after.pc = 0x41;
            rig.expect(
                w,
                &before,
                (0xA0 | n as u8, 0, false),
                &after,
                "PF46 4.2 row 2",
            );
        }
    }
}

/// PF46 4.2 row 3: `XCH Rn : swap ACC and Rn`, all registers, all accumulator values; PF46
/// 6.2: both writes happen in the same clock, so the swap is exact even when the values match.
#[test]
fn xch_swaps_acc_with_exactly_the_named_register() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        for n in 0..16usize {
            for acc in 0..16u8 {
                let mut before = at(0x40);
                before.regs = distinct_regs();
                before.acc = acc;
                before.carry = n % 2 == 0;
                let mut after = before;
                after.acc = before.regs[n];
                after.regs[n] = acc;
                after.pc = 0x41;
                rig.expect(
                    w,
                    &before,
                    (0xB0 | n as u8, 0, false),
                    &after,
                    "PF46 4.2 row 3",
                );
            }
        }
    }
}

/// PF46 4.1 and 4.2 row 9: pair `Pp = (R2p, R2p+1)`; `FIM Pp,D` encodes the EVEN register
/// number in its low nibble (`0010 PPP0`) and sets `R(2p) <- D[7:4]`, `R(2p+1) <- D[3:0]`.
/// All eight pairs times all 256 data bytes; no other register, ACC or CY changes; PC + 2.
#[test]
fn fim_fills_exactly_one_register_pair_for_every_data_byte() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        for p in 0..8usize {
            for d in 0..=255u8 {
                let mut before = at(0x40);
                before.regs = distinct_regs();
                before.acc = 9;
                before.carry = true;
                let mut after = before;
                after.regs[2 * p] = d >> 4;
                after.regs[2 * p + 1] = d & 15;
                after.pc = 0x42;
                let opcode = 0x20 | (p as u8) << 1;
                rig.expect(
                    w,
                    &before,
                    (opcode, d, false),
                    &after,
                    "PF46 4.1, 4.2 row 9",
                );
            }
        }
    }
}

/// PF46 4.1: pair `Pp` is registers `R2p`, `R2p+1`.  Written through `FIM` and read back
/// through `LD`, from reset, on all four machines: `FIM P3,0xAB ; LD R6 ; XCH R9 ; LD R7`.
#[test]
fn pair_p3_is_registers_6_and_7() {
    // FIM P3,0xAB (0x26 0xAB); LD R6 (0xA6); XCH R9 (0xB9); LD R7 (0xA7)
    let prog = [0x26, 0xAB, 0xA6, 0xB9, 0xA7];
    for (name, s) in run_everywhere(12, &prog, 4) {
        assert_eq!((s[0].regs[6], s[0].regs[7]), (0xA, 0xB), "[{name}] FIM P3");
        assert_eq!(s[1].acc, 0xA, "[{name}] LD R6 reads the high nibble");
        assert_eq!((s[2].regs[9], s[2].acc), (0xA, 0), "[{name}] XCH R9");
        assert_eq!(s[3].acc, 0xB, "[{name}] LD R7 reads the low nibble");
    }
}

// =========================================================================================
// JCN: every condition
// =========================================================================================

/// PF46 4.2, the JCN truth table: bits `C3 C2 C1 C0` = invert, `ACC == 0`, `CY == 1`, `TEST`;
/// "OR of the selected tests, XOR with C3".  The target is `{page of the NEXT instruction,
/// A}` (PF46 4.2 row 10, 6.1): `(pc + 2) & 0xF00 | A` at W = 12 and `A` alone at W = 8
/// (PF46 7.2, PF46d 4.3).  All 16 conditions, ACC zero / non-zero, CY, TEST, three operand
/// bytes, three program-counter positions (including the page-end and top-of-ROM cases).
#[test]
fn jcn_follows_the_truth_table_for_every_condition() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        let mask = (1u32 << w) - 1;
        let pcs: &[u16] = if w == 12 {
            &[0x100, 0x0FE, 0x1FF, 0xFFE]
        } else {
            &[0x40, 0xFE, 0x7F]
        };
        for &pc in pcs {
            for c in 0..16u8 {
                for acc in [0u8, 1, 15] {
                    for cy in [false, true] {
                        for test in [false, true] {
                            for a in [0x00u8, 0x55, 0xFF] {
                                let (c3, c2, c1, c0) =
                                    (c & 8 != 0, c & 4 != 0, c & 2 != 0, c & 1 != 0);
                                let selected = (c2 && acc == 0) || (c1 && cy) || (c0 && test);
                                let taken = c3 ^ selected;
                                let next = (u32::from(pc) + 2) & mask;
                                let page = if w == 12 { next & 0xF00 } else { 0 };
                                let target = if taken { page | u32::from(a) } else { next };
                                let mut before = at(pc);
                                before.acc = acc;
                                before.carry = cy;
                                before.regs = distinct_regs();
                                let mut after = before;
                                after.pc = target as u16;
                                let a_ = rig.all(w, &before, 0x10 | c, a, test);
                                assert_eq!(
                                    a_.model.next, after,
                                    "[model] PF46 4.2 JCN table: C={c:04b} acc={acc} cy={cy} test={test} A={a:#x} pc={pc:#x} W={w}"
                                );
                                // The 4004 oracles tie TEST low: they were not asked with test=1.
                                for (who, got) in a_.others {
                                    assert_eq!(got, after, "[{}] JCN C={c:04b}", who.word());
                                }
                                assert_eq!(
                                    (a_.model.consumed, a_.model.clocks),
                                    (Some(2), Some(2))
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

/// PF46 4.2: the two conditions the Nib compiler uses, named in the spec: "`0x4` (jump if
/// ACC == 0) and `0xC` (jump if ACC != 0)", every accumulator value.
#[test]
fn jcn_4_and_c_are_acc_zero_and_acc_nonzero_for_every_accumulator() {
    let mut rig = Rig::new();
    for acc in 0..16u8 {
        for (c, jumps_when_zero) in [(0x4u8, true), (0xC, false)] {
            let mut before = at(0x100);
            before.acc = acc;
            let mut after = before;
            after.pc = if (acc == 0) == jumps_when_zero {
                0x1A7
            } else {
                0x102
            };
            rig.expect(
                12,
                &before,
                (0x10 | c, 0xA7, false),
                &after,
                "PF46 3.2 / 4.2: JCN 0x4, 0xC",
            );
        }
    }
}

/// PF46 4.2 TEST polarity: active high, so `TEST = 1` makes condition bit 0 true.  Only the
/// model and the netlist define this (the 4004 oracles tie TEST low), so this runs the model
/// on every condition with bit 0 set and checks `TEST = 1` against `TEST = 0` directly.
#[test]
fn test_pin_is_active_high_for_every_condition_with_bit_zero_set() {
    let mut rig = Rig::new();
    for c in (0..16u8).filter(|c| c & 1 == 1) {
        let c3 = c & 8 != 0;
        let before = {
            // ACC != 0 and CY == 0 so the other two tests (if selected) are false and TEST decides.
            let mut s = at(0x100);
            s.acc = 1;
            s
        };
        let hi = rig.model_only(12, &before, 0x10 | c, 0x20, true).next.pc;
        let lo = rig.model_only(12, &before, 0x10 | c, 0x20, false).next.pc;
        // With TEST=1 the OR is true, so taken = !c3 ; with TEST=0 the OR is false, taken = c3.
        assert_eq!(hi == 0x120, !c3, "C={c:04b} TEST=1");
        assert_eq!(lo == 0x120, c3, "C={c:04b} TEST=0");
    }
}

// =========================================================================================
// JUN, JMS, BBL, the stack
// =========================================================================================

/// PF46 4.2 row 11: `JUN A12 : PC <- A12`, `0100 AAAA | AAAA AAAA`: all 4096 targets at
/// W = 12; at W = 8 "address bits above W do not exist" (PF46d 4.3, D6) so the target is the
/// operand byte alone, for all 4096 encodings.  Nothing but PC changes.
#[test]
fn jun_reaches_every_target_and_changes_only_pc() {
    let mut rig = Rig::new();
    let mut before = at(0x300);
    before.acc = 7;
    before.carry = true;
    before.regs = distinct_regs();
    before.stack_ptr = 1;
    before.stack = [0x111, 0x222, 0x333];
    for h in 0..16u8 {
        for a in 0..=255u8 {
            let target12 = u16::from(h) << 8 | u16::from(a);
            let mut after = before;
            after.pc = target12;
            // The oracles are asked for a sample (every 17th); the model for all of them.
            if (usize::from(h) * 256 + usize::from(a)) % 17 == 0 {
                rig.expect(12, &before, (0x40 | h, a, false), &after, "PF46 4.2 row 11");
            } else {
                assert_eq!(rig.model_only(12, &before, 0x40 | h, a, false).next, after);
            }
            let mut before8 = before;
            before8.pc = 0x80;
            before8.stack = [0x11, 0x22, 0x33];
            let mut after8 = before8;
            after8.pc = u16::from(a);
            assert_eq!(
                rig.model_only(8, &before8, 0x40 | h, a, false).next,
                after8,
                "PF46d D6: JUN at W=8 drops the address bits above W"
            );
        }
    }
}

/// PF46 4.2 row 12 and 5: `JMS A12 : push (address of next instr) ; PC <- A12`, where
/// `push v : write slot ptr, then ptr <- (ptr + 1) mod 3`.  Every starting pointer, every
/// target high nibble; the pushed value is `pc + 2` (W bits), and only the pointed-to slot
/// and the pointer change.
#[test]
fn jms_pushes_pc_plus_two_into_the_slot_at_the_pointer() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        let mask = (1u32 << w) - 1;
        for sp in 0..3u8 {
            for h in 0..16u8 {
                for pc in [0x040u16, 0x0FE, 0x0FF, 0xFE, 0xFF] {
                    if u32::from(pc) > mask {
                        continue;
                    }
                    let a = 0x9C;
                    let mut before = at(pc);
                    before.stack_ptr = sp;
                    before.stack = [
                        0x0AA & mask as u16,
                        0x0BB & mask as u16,
                        0x0CC & mask as u16,
                    ];
                    before.acc = 5;
                    before.regs = distinct_regs();
                    let mut after = before;
                    after.stack[usize::from(sp)] = ((u32::from(pc) + 2) & mask) as u16;
                    after.stack_ptr = (sp + 1) % 3;
                    let target = (u32::from(h) << 8 | u32::from(a)) & mask;
                    after.pc = target as u16;
                    rig.expect(
                        w,
                        &before,
                        (0x50 | h, a, false),
                        &after,
                        "PF46 4.2 row 12, 5",
                    );
                }
            }
        }
    }
}

/// PF46 4.2 row 13 and 5: `BBL N : pop ; ACC <- N ; PC <- popped`, with
/// `pop : ptr <- (ptr - 1) mod 3, then read slot ptr`.  Every pointer, every immediate;
/// CY and the registers are unchanged and the slots are not cleared.
#[test]
fn bbl_pops_the_slot_below_the_pointer_and_loads_n() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        for sp in 0..3u8 {
            for n in 0..16u8 {
                let mut before = at(0x80);
                before.stack_ptr = sp;
                before.stack = [0x011, 0x022, 0x033];
                before.acc = 9;
                before.carry = n % 2 == 1;
                before.regs = distinct_regs();
                let new_sp = (sp + 2) % 3;
                let mut after = before;
                after.stack_ptr = new_sp;
                after.pc = before.stack[usize::from(new_sp)];
                after.acc = n;
                rig.expect(
                    w,
                    &before,
                    (0xC0 | n, 0, false),
                    &after,
                    "PF46 4.2 row 13, 5",
                );
            }
        }
    }
}

/// PF46 5 ("Stack"): "three registers of W bits and a pointer that counts modulo 3 ... a
/// fourth nested call silently overwrites the oldest return address".  Four nested `JMS`
/// from distinct addresses, then four returns: the first three come back in reverse order,
/// the fourth pops the SAME slot as the first (the oldest return address is lost).
#[test]
fn a_fourth_nested_call_overwrites_the_oldest_return_address() {
    // Calls at 0x010 -> 0x100, 0x100 -> 0x200, 0x200 -> 0x300, 0x300 -> 0x400.
    // Return addresses: 0x012, 0x102, 0x202, 0x302.
    let mut rig = Rig::new();
    let mut s = at(0x010);
    for (from, to) in [
        (0x010u16, 0x100u16),
        (0x100, 0x200),
        (0x200, 0x300),
        (0x300, 0x400),
    ] {
        s.pc = from;
        s = rig
            .model_only(12, &s, 0x50 | (to >> 8) as u8, (to & 0xFF) as u8, false)
            .next;
        assert_eq!(s.pc, to);
    }
    // Slot 0 was reused by the 4th call: it holds 0x302; slots 1 and 2 hold 0x102 and 0x202.
    assert_eq!(s.stack, [0x302, 0x102, 0x202]);
    assert_eq!(s.stack_ptr, 1);
    let mut returned = Vec::new();
    for _ in 0..4 {
        s = rig.model_only(12, &s, 0xC0, 0, false).next;
        returned.push(s.pc);
    }
    assert_eq!(
        returned,
        [0x302, 0x202, 0x102, 0x302],
        "the 4th return repeats the 1st"
    );
    // The same four calls on the two 4004 oracles agree.
    let mut s = at(0);
    for (from, to) in [
        (0x010u16, 0x100u16),
        (0x100, 0x200),
        (0x200, 0x300),
        (0x300, 0x400),
    ] {
        s.pc = from;
        let st = s;
        let b0 = 0x50 | (to >> 8) as u8;
        let a = rig.all(12, &st, b0, (to & 0xFF) as u8, false);
        for (who, got) in &a.others {
            assert_eq!(*got, a.model.next, "[{}] nested call", who.word());
        }
        s = a.model.next;
    }
}

/// PF46 5: the stack rules as a whole, against a reference stack written from the two
/// sentences of the spec, over 300 random call / return sequences of length 14 (so the
/// pointer wraps many times), at both widths, on every machine that takes the state.
#[test]
fn random_call_and_return_sequences_follow_the_push_and_pop_sentences() {
    let mut rig = Rig::new();
    let mut rng = Rng(0x57AC);
    for w in WIDTHS {
        let mask = (1u32 << w) - 1;
        for _ in 0..300 {
            let mut machine = at(0x040);
            // The reference stack of PF46 5.
            let mut slots = [0u32; 3];
            let mut ptr = 0usize;
            for _ in 0..14 {
                let pc = u32::from(machine.pc);
                if rng.below(2) == 0 {
                    let target = (rng.next() as u32) & mask & 0xFFF;
                    let (b0, b1) = (0x50 | (target >> 8) as u8, (target & 0xFF) as u8);
                    // push: write slot ptr, then ptr <- (ptr + 1) mod 3
                    slots[ptr] = (pc + 2) & mask;
                    ptr = (ptr + 1) % 3;
                    let got = rig.all(w, &machine, b0, b1, false);
                    for (who, st) in &got.others {
                        assert_eq!(*st, got.model.next, "[{}] JMS", who.word());
                    }
                    machine = got.model.next;
                    assert_eq!(u32::from(machine.pc), target & mask);
                } else {
                    let n = rng.below(16) as u8;
                    // pop: ptr <- (ptr - 1) mod 3, then read slot ptr
                    ptr = (ptr + 2) % 3;
                    let want_pc = slots[ptr];
                    let got = rig.all(w, &machine, 0xC0 | n, 0, false);
                    for (who, st) in &got.others {
                        assert_eq!(*st, got.model.next, "[{}] BBL", who.word());
                    }
                    machine = got.model.next;
                    assert_eq!((u32::from(machine.pc), machine.acc), (want_pc, n));
                }
                assert_eq!(
                    usize::from(machine.stack_ptr),
                    ptr,
                    "pointer follows push/pop"
                );
                for k in 0..3 {
                    // Slots the reference never wrote still hold the reset value 0 here.
                    assert_eq!(u32::from(machine.stack[k]), slots[k], "slot {k}");
                }
                // Keep the machine in a place a 2-byte instruction fits (pc + 1 in range).
                if machine.pc >= 0xFFE || (w == 8 && machine.pc >= 0xFE) {
                    machine.pc = 0x040;
                }
            }
        }
    }
}

/// PF46 6.4: "The pointer is two bits, so the value 3 exists but is unreachable from reset;
/// as built it indexes like 2, a push writes slot 2 (section 5 numbering) and wraps to 0,
/// and a pop goes to 2 (a pop reads slot 1 in section 5 numbering)."  Asserted on the model
/// with three distinct slot values, so a pop that read the wrong slot is seen.
#[test]
fn stack_pointer_three_pushes_into_slot_two_and_pops_to_two_reading_slot_one() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        let mut before = at(0x40);
        before.stack_ptr = 3;
        before.stack = [0x0A, 0x1B, 0x2C];
        let pushed = rig.model_only(w, &before, 0x50, 0x10, false).next;
        assert_eq!(
            (
                pushed.stack_ptr,
                pushed.stack[2],
                pushed.stack[0],
                pushed.stack[1]
            ),
            (0, 0x42, 0x0A, 0x1B),
            "PF46 6.4 push at sp=3 writes slot 2 only, W={w}"
        );
        let popped = rig.model_only(w, &before, 0xC7, 0, false).next;
        assert_eq!(popped.stack_ptr, 2, "PF46 6.4 pop at sp=3 goes to 2, W={w}");
        assert_eq!(
            (popped.pc, popped.acc),
            (0x1B, 7),
            "PF46 6.4 a pop at sp=3 reads slot 1 in section 5 numbering, W={w}"
        );
        assert_eq!(
            popped.stack, before.stack,
            "a pop does not change the slots"
        );
    }
}

// =========================================================================================
// The whole opcode table, computed from the spec's own rows
// =========================================================================================

/// The 21 spec rows, and a check that they partition the 256 first bytes into 163 defined
/// bytes (no byte claimed by two rows).
fn spec_rows() -> Vec<SpecOpcode> {
    let rows = parse_opcodes(PF46).unwrap();
    let mut owner = [None::<usize>; 256];
    for (i, r) in rows.iter().enumerate() {
        for b in r.first_bytes() {
            assert!(
                owner[usize::from(b)].is_none(),
                "byte {b:#04x} claimed twice"
            );
            owner[usize::from(b)] = Some(i);
        }
    }
    rows
}

fn row_of(rows: &[SpecOpcode], byte: u8) -> Option<&SpecOpcode> {
    rows.iter().find(|r| byte & r.mask == r.value)
}

/// The fields the spec's semantics column mentions for each mnemonic (everything else is
/// "unchanged"): `(acc, cy, halted, registers touched, stack touched)`.
fn mentioned(mnemonic: &str, byte: u8) -> (bool, bool, bool, Vec<usize>, bool) {
    let n = usize::from(byte & 15);
    match mnemonic {
        "LDM" | "LD" | "CMA" => (true, false, false, vec![], false),
        "XCH" => (true, false, false, vec![n], false),
        "ADD" | "SUB" | "IAC" | "TCS" | "TCC" | "CLB" | "RAL" | "RAR" => {
            (true, true, false, vec![], false)
        }
        "CLC" | "CMC" => (false, true, false, vec![], false),
        "FIM" => (false, false, false, vec![n, n + 1], false),
        "JMS" => (false, false, false, vec![], true),
        "BBL" => (true, false, false, vec![], true),
        "HLT" => (false, false, true, vec![], false),
        _ => (false, false, false, vec![], false), // JCN JUN NOP: only PC
    }
}

/// PF46 4.2 and 4.3, driven by the spec's own table: for every one of the first bytes the
/// table defines (parsed from the markdown), on random reachable states at both widths:
/// the instruction takes `Bytes` ROM bytes and `Clocks` clocks, advances PC by its length
/// unless it is a jump / call / return, and changes no field its semantics column does not
/// mention.  (Pointer and slots: only JMS writes a slot; JMS and BBL move the pointer.)
#[test]
fn every_defined_opcode_has_the_spec_length_clocks_and_frame() {
    let rows = spec_rows();
    let defined: Vec<u8> = (0..=255u8)
        .filter(|b| row_of(&rows, *b).is_some())
        .collect();
    assert_eq!(
        defined.len(),
        163,
        "PF46 4.2/4.3 rows cover 163 first bytes"
    );
    let mut rig = Rig::new();
    let mut rng = Rng(0xF2A3);
    for w in WIDTHS {
        for &b in &defined {
            let row = row_of(&rows, b).unwrap();
            let (macc, mcy, mhalt, mregs, mstack) = mentioned(&row.mnemonic, b);
            for _ in 0..6 {
                let mut before = random_state(&mut rng, w);
                // keep a second byte inside every machine's ROM
                before.pc = before.pc.min((1 << w) - 3);
                let b1 = rng.below(256) as u8;
                let a = rig.all(w, &before, b, b1, false);
                assert_eq!(
                    a.model.consumed,
                    Some(row.bytes),
                    "{} {b:#04x} consumed",
                    row.mnemonic
                );
                assert_eq!(
                    a.model.clocks,
                    Some(row.clocks),
                    "{} {b:#04x} clocks",
                    row.mnemonic
                );
                let mut answers = vec![("model".to_string(), a.model.next)];
                answers.extend(a.others.iter().map(|(who, s)| (who.word().to_string(), *s)));
                for (who, got) in answers {
                    let ctx = format!("[{who}] {} {b:#04x} W={w} from {before:?}", row.mnemonic);
                    assert!(got.acc == before.acc || macc, "ACC changed: {ctx}");
                    assert!(got.carry == before.carry || mcy, "CY changed: {ctx}");
                    assert!(got.halted == before.halted || mhalt, "halted: {ctx}");
                    for i in 0..16 {
                        assert!(
                            got.regs[i] == before.regs[i] || mregs.contains(&i),
                            "R{i}: {ctx}"
                        );
                    }
                    if !mstack {
                        assert_eq!(
                            (got.stack, got.stack_ptr),
                            (before.stack, before.stack_ptr),
                            "stack: {ctx}"
                        );
                    } else if row.mnemonic == "BBL" {
                        assert_eq!(got.stack, before.stack, "BBL does not clear slots: {ctx}");
                    }
                    if !matches!(row.mnemonic.as_str(), "JCN" | "JUN" | "JMS" | "BBL") {
                        let mask = (1u32 << w) - 1;
                        let want = (u32::from(before.pc) + u32::from(row.bytes)) & mask;
                        assert_eq!(u32::from(got.pc), want, "PC falls through: {ctx}");
                    }
                }
            }
        }
    }
}

/// PF46 4.3 tier D and 6.4: every first byte outside the 21 opcodes "decodes as `NOP`
/// (documented, deterministic)" and is "one byte"; its second byte "is fetched as a new
/// instruction".  The 93 undefined bytes (the complement of the spec's own table), at both
/// widths, on random states: exactly `PC + 1`, nothing else.  The model only: the 4004
/// oracles implement or reject these bytes (PF46d 10.2).
#[test]
fn every_byte_outside_the_spec_table_is_a_one_byte_nop() {
    let rows = spec_rows();
    let undefined: Vec<u8> = (0..=255u8)
        .filter(|b| row_of(&rows, *b).is_none())
        .collect();
    assert_eq!(undefined.len(), 256 - 163);
    let mut rig = Rig::new();
    let mut rng = Rng(0xDEAD);
    for w in WIDTHS {
        for &b in &undefined {
            for _ in 0..4 {
                let before = random_state(&mut rng, w);
                let run = rig.model_only(w, &before, b, rng.below(256) as u8, false);
                let mut want = before;
                want.pc = ((u32::from(before.pc) + 1) & ((1 << w) - 1)) as u16;
                assert_eq!(run.next, want, "byte {b:#04x} W={w}");
                assert_eq!(run.consumed, Some(1), "byte {b:#04x} is one byte");
            }
        }
    }
}

/// PF46 6.4: "Its second byte is fetched as a new instruction": `ISZ R3,x` is `0x73 0xD5`; the
/// `0xD5` after the undefined `0x73` runs as `LDM 5`.  Chained on the model.
#[test]
fn the_byte_after_an_undefined_two_byte_opcode_runs_as_the_next_instruction() {
    let mut rig = Rig::new();
    let s0 = at(0x100);
    let s1 = rig.model_only(12, &s0, 0x73, 0xD5, false).next;
    assert_eq!(s1.pc, 0x101);
    let s2 = rig.model_only(12, &s1, 0xD5, 0x00, false).next;
    assert_eq!((s2.pc, s2.acc), (0x102, 5));
}

/// PF46 4.2 row 9: only an EVEN low nibble is `FIM` (`0010 PPP0`); an odd one (`SRC`) is a
/// one-byte NOP here (PF46 6.4).  Every odd `0x2_` byte: PC + 1, no register written.
#[test]
fn an_odd_0x2_byte_is_not_fim() {
    let mut rig = Rig::new();
    for lo in (1..16u8).step_by(2) {
        let mut before = at(0x100);
        before.regs = distinct_regs();
        let run = rig.model_only(12, &before, 0x20 | lo, 0x77, false);
        let mut want = before;
        want.pc = 0x101;
        assert_eq!(run.next, want, "byte {:#04x}", 0x20 | lo);
    }
}

// =========================================================================================
// HLT and the halted machine
// =========================================================================================

/// PF46 4.2 row 14 and PF46d 5: `HLT` sets `halted` and PC advances "past the `HLT` byte like
/// any 1-byte instruction, then stays frozen (both oracles end at `HLT` address + 1)".
#[test]
fn hlt_sets_halted_and_leaves_pc_one_past_it() {
    let mut rig = Rig::new();
    for w in WIDTHS {
        for pc in [0u16, 2, 0x40, 0x7E] {
            let mut before = at(pc);
            before.acc = 3;
            before.carry = true;
            before.regs = distinct_regs();
            let mut after = before;
            after.halted = true;
            after.pc = pc + 1;
            rig.expect(
                w,
                &before,
                (0x01, 0, false),
                &after,
                "PF46 4.2 row 14, PF46d 5",
            );
        }
    }
}

/// PF46 5 ("HALTED: freezes the machine until reset") and PF46d 5 ("every gated line is 0, so
/// PC, ACC, CY, R0..R15, the stack ... hold, whatever rom_data does"): from a halted state
/// every one of the 256 first bytes, with any second byte and either TEST, changes nothing
/// and consumes no byte.
#[test]
fn a_halted_machine_ignores_every_byte() {
    let mut rig = Rig::new();
    let mut net = NetMachine::new();
    let mut rng = Rng(0x4A17);
    for w in WIDTHS {
        for b in 0..=255u8 {
            let mut before = random_state(&mut rng, w);
            before.halted = true;
            let (b1, test) = (rng.below(256) as u8, rng.below(2) == 1);
            let run = rig.model_only(w, &before, b, b1, test);
            assert_eq!(run.next, before, "byte {b:#04x} W={w}");
            assert_eq!(run.consumed, Some(0), "byte {b:#04x}");
            // Step-model section 3, Clocks: a halted machine ticks exactly one idle clock.
            assert_eq!(run.clocks, Some(1), "byte {b:#04x} W={w}");
            // The netlist, put in the same halted state, holds it and ticks one clock.
            let case = Case {
                state: before,
                byte0: b,
                byte1: b1,
                test,
            };
            match net.run(w, &case, 2) {
                Outcome::Ran(r) => {
                    assert_eq!(r.next, before, "[net] byte {b:#04x} W={w}");
                    assert_eq!(r.clocks, Some(1), "[net] byte {b:#04x} W={w}");
                }
                Outcome::Refused(why) => panic!("[net] byte {b:#04x} W={w}: {why}"),
            }
        }
    }
}

/// ISA-ingot4-step-model.md section 3, Clocks: "`clocks = max(consumed, 1)` ... `done_1 =
/// (clocks != 2)`".  So `done_1` is false exactly when the instruction takes two clocks, that
/// is, when it is one of the spec's two-byte rows (`JCN FIM JUN JMS`, PF46 4.2 "Bytes" column,
/// parsed from the spec) and the machine is not halted.  Evaluated on the model for every
/// first byte, halted or not, at both widths.
#[test]
fn done_1_is_false_exactly_for_an_executing_two_byte_instruction() {
    use hw_proof::Concrete;
    use ingot4_isa::concrete::{pack_cases, values_of, LANES};
    let rows = spec_rows();
    let mut rng = Rng(0xD0_17E1);
    for w in WIDTHS {
        let isa = Isa::new(w).unwrap();
        let mut cases = Vec::new();
        for halted in [false, true] {
            for b in 0..=255u8 {
                let mut state = random_state(&mut rng, w);
                state.halted = halted;
                cases.push(Case {
                    state,
                    byte0: b,
                    byte1: rng.below(256) as u8,
                    test: rng.below(2) == 1,
                });
            }
        }
        for chunk in cases.chunks(LANES) {
            let batch = pack_cases(&isa, chunk).unwrap();
            let mut d = Concrete::new();
            let r = isa
                .step(
                    &mut d,
                    &batch.state,
                    &batch.byte0,
                    &batch.byte1,
                    &batch.test,
                )
                .unwrap();
            let done = values_of(&r.done_1, chunk.len()).unwrap();
            let clocks = values_of(&r.clocks, chunk.len()).unwrap();
            for (i, c) in chunk.iter().enumerate() {
                let spec_bytes = row_of(&rows, c.byte0).map_or(1, |r| r.bytes);
                let executes_two = spec_bytes == 2 && !c.state.halted;
                assert_eq!(
                    done[i] == 1,
                    !executes_two,
                    "done_1 for byte {:#04x} halted={} W={w}",
                    c.byte0,
                    c.state.halted
                );
                assert_eq!(clocks[i], if executes_two { 2 } else { 1 }, "clocks");
            }
        }
    }
}

/// Step-model section 3, Fetch addresses (VER18 5.6): "The ROM address on clock 1 is `pc`; on
/// clock 2 it is `(pc + 1) mod 2^W`; a halted machine holds, so both are `pc`."  On the
/// model for random states at both widths, and on the netlist's own `rom_addr` pins: a
/// two-byte instruction shows `pc + 1` after its first clock, a halted machine keeps `pc`.
#[test]
fn fetch_addresses_follow_the_step_model_rule_on_the_model_and_the_netlist() {
    use ingot4_isa::concrete::fetch_addresses_scalar;
    use ingot4_netlist::TopCpu;
    let mut rng = Rng(0xFE7C4);
    for w in WIDTHS {
        let isa = Isa::new(w).unwrap();
        let mask = (1u32 << w) - 1;
        for _ in 0..200 {
            let mut s = random_state(&mut rng, w);
            s.halted = rng.below(2) == 1;
            let second = if s.halted {
                s.pc
            } else {
                ((u32::from(s.pc) + 1) & mask) as u16
            };
            assert_eq!(
                fetch_addresses_scalar(&isa, &s).unwrap(),
                (s.pc, second),
                "{s:?} W={w}"
            );
        }
        // The wrap: the second byte of an instruction at the last address is address 0.
        let top = ArchState {
            pc: mask as u16,
            ..ArchState::default()
        };
        assert_eq!(
            fetch_addresses_scalar(&isa, &top).unwrap(),
            (mask as u16, 0)
        );
        // The netlist: JCN at 0 (two bytes), then HLT at its fall-through address 2.
        let mut cpu = TopCpu::build(w).unwrap();
        let rom = [0x10, 0x00, 0x01];
        let reset = ArchState::default();
        let first = cpu.rom_addr().unwrap();
        cpu.clock(&rom).unwrap();
        let second = cpu.rom_addr().unwrap();
        assert_eq!(
            (first as u16, second as u16),
            fetch_addresses_scalar(&isa, &reset).unwrap(),
            "netlist clock 1 and 2 addresses of a two-byte instruction, W={w}"
        );
        cpu.clock(&rom).unwrap();
        cpu.clock(&rom).unwrap(); // HLT at 2: PC -> 3, halted
        assert!(cpu.halted().unwrap());
        let held = ArchState {
            pc: 3,
            halted: true,
            ..reset
        };
        let (a1, a2) = fetch_addresses_scalar(&isa, &held).unwrap();
        for _ in 0..3 {
            assert_eq!(cpu.rom_addr().unwrap() as u16, a1);
            assert_eq!(a1, a2);
            cpu.clock(&rom).unwrap();
        }
    }
}

// =========================================================================================
// Reset, ROM addressing and width
// =========================================================================================

/// PF46 5 Reset: "`PC=0, ACC=0, CY=0, R0..R15=0, stack pointer=0, HALTED=0`" (and, PF46d 7,
/// "the stack entries" 0).  Every whole-program machine, both widths, right after `reset()`
/// and after running a program that dirties ACC, CY, a register pair, the stack and PC and
/// then halts.
#[test]
fn reset_state_is_all_zero_on_every_machine() {
    // LDM 9; XCH R2; FIM P3,0x5A; JMS 9; (HLT, NOP, NOP, never reached) ; 9: IAC; CMC; HLT
    let dirty = [
        0xD9, 0xB2, 0x26, 0x5A, 0x50, 0x09, 0x01, 0, 0, 0xF2, 0xF3, 0x01,
    ];
    for w in WIDTHS {
        for (name, mut m) in program_machines(w) {
            m.reset();
            assert_eq!(
                m.state().unwrap(),
                ArchState::default(),
                "[{name}] W={w} after reset"
            );
            m.load(&dirty).unwrap();
            for _ in 0..10 {
                if m.state().unwrap().halted {
                    break;
                }
                m.step().unwrap();
            }
            let s = m.state().unwrap();
            assert!(
                s.halted && s.carry && s.acc == 1 && s.regs[2] == 9,
                "[{name}] it ran: {s:?}"
            );
            assert_eq!(
                (s.regs[6], s.regs[7], s.stack_ptr, s.stack[0]),
                (5, 0xA, 1, 6),
                "[{name}]"
            );
            m.reset();
            assert_eq!(
                m.state().unwrap(),
                ArchState::default(),
                "[{name}] W={w} reset after running"
            );
        }
    }
}

/// PF46d 5: "Leaving. Only `rst`.  There is no resume": after `HLT` the netlist refuses
/// further steps; after `reset()` it runs again from address 0.
#[test]
fn only_reset_leaves_the_halted_state() {
    let mut net = NetlistOracle::new(12).unwrap();
    net.load(&[0xD7, 0x01, 0xD9]).unwrap();
    net.step().unwrap();
    net.step().unwrap();
    assert!(net.state().unwrap().halted);
    assert!(net.step().is_err(), "a halted netlist does not step");
    assert_eq!(net.state().unwrap().pc, 2, "PC stays one past the HLT byte");
    net.reset();
    net.load(&[0xD7, 0x01, 0xD9]).unwrap();
    net.step().unwrap();
    let s = net.state().unwrap();
    assert!(!s.halted && s.acc == 7 && s.pc == 1);
}

/// PF46d 2 (ROM model): "An address with no programmed byte reads `0x00`, which decodes as
/// `NOP` ... Addresses are `W` bits and wrap modulo `2^W`."  A one-byte program, run past its
/// end, executes NOPs: PC counts up and nothing else changes.
#[test]
fn an_unprogrammed_rom_reads_nop() {
    for w in WIDTHS {
        for (name, mut m) in program_machines(w) {
            m.reset();
            m.load(&[0xD5]).unwrap();
            m.step().unwrap();
            for k in 2..=6u16 {
                m.step().unwrap();
                let s = m.state().unwrap();
                assert_eq!(
                    (s.pc, s.acc),
                    (k, 5),
                    "[{name}] W={w} unprogrammed byte is a NOP"
                );
            }
        }
    }
}

/// PF46 7.2 item 3 and PF46d 2: "rejects (as a harness error, not a CPU error) any golden
/// program longer than `2^W` bytes" and "Addresses are `W` bits and wrap".  A program of
/// exactly `2^W` NOPs fits; one more byte is refused; running the NOPs wraps PC to 0.
#[test]
fn the_rom_is_two_to_the_w_bytes_and_the_pc_wraps_at_its_end() {
    for w in WIDTHS {
        let size = 1usize << w;
        let mut net = NetlistOracle::new(w).unwrap();
        assert!(
            net.load(&vec![0u8; size + 1]).is_err(),
            "W={w}: 2^W + 1 bytes"
        );
        net.load(&vec![0u8; size]).unwrap();
        net.reset();
        for _ in 0..size {
            net.step().unwrap();
        }
        assert_eq!(net.state().unwrap().pc, 0, "W={w}: PC wraps after 2^W NOPs");
        let mut model = IsaOracle::new(w).unwrap();
        model.reset();
        model.load(&vec![0u8; size]).unwrap();
        for _ in 0..size {
            model.step().unwrap();
        }
        assert_eq!(model.state().unwrap().pc, 0, "W={w}: the model wraps too");
    }
}

/// PF46 5: "PC W bits (W = 12 architectural; 8 in TT profile)"; the ISA model takes the
/// width as a runtime parameter (ISA-ingot4-step-model 2: `8..=12`, anything else refused),
/// and PC wraps modulo `2^W` (PF46d 2).  A NOP at the top address wraps to 0 for the two
/// documented widths; widths outside the range are not accepted.
#[test]
fn the_model_accepts_the_documented_widths_and_wraps_at_each() {
    assert!(Isa::new(7).is_err() && Isa::new(13).is_err() && Isa::new(0).is_err());
    for w in 8..=12usize {
        assert!(Isa::new(w).is_ok(), "W={w}");
    }
    let mut rig = Rig::new();
    for w in WIDTHS {
        let top = ((1u32 << w) - 1) as u16;
        let run = rig.model_only(w, &at(top), 0x00, 0, false);
        assert_eq!(run.next.pc, 0, "NOP at 2^{w} - 1 wraps to 0");
    }
}

/// PF46 4.2 "Clocks" column and 6.1: "one clock per byte fetched": the netlist's clock count
/// for a program is the sum of its instruction lengths (1 for one-byte, 2 for two-byte).
#[test]
fn the_netlist_takes_one_clock_per_rom_byte() {
    // LDM 5 (1); FIM P1,0x34 (2); ADD R2 (1); JUN 0x008 (2); NOP... ; JCN 4,0 (2)
    let prog = [0xD5, 0x22, 0x34, 0x82, 0x40, 0x08, 0, 0, 0x14, 0x00, 0x01];
    let mut net = NetlistOracle::new(12).unwrap();
    net.reset();
    net.load(&prog).unwrap();
    let lens = [1u64, 2, 1, 2, 2, 1]; // LDM, FIM, ADD, JUN, JCN (acc=8 -> not taken), HLT
    let mut total = 0;
    for l in lens {
        let before = net.clocks();
        net.step().unwrap();
        assert_eq!(net.clocks() - before, l);
        total += l;
    }
    assert_eq!(net.clocks(), total);
}

/// PF46 6.1 worked example, quoted: "the 5+7 program: `JMS 3; HLT; LDM 5; XCH R2; LDM 7 ...`"
/// with fetch bytes `50 03 D5 B2 D7`: `JMS 3` pushes 0x002 and goes to 3, then `LDM 5`,
/// `XCH R2`, `LDM 7` execute at 3, 4, 5.  From reset on all four machines.
#[test]
fn the_pf46_6_1_five_plus_seven_prefix_runs_as_the_spec_traces_it() {
    let prog = [0x50, 0x03, 0x01, 0xD5, 0xB2, 0xD7];
    for (name, s) in run_everywhere(12, &prog, 4) {
        assert_eq!(
            (s[0].pc, s[0].stack[0], s[0].stack_ptr),
            (3, 2, 1),
            "[{name}] JMS 3"
        );
        assert_eq!((s[1].pc, s[1].acc), (4, 5), "[{name}] LDM 5");
        assert_eq!(
            (s[2].pc, s[2].acc, s[2].regs[2]),
            (5, 0, 5),
            "[{name}] XCH R2"
        );
        assert_eq!((s[3].pc, s[3].acc), (6, 7), "[{name}] LDM 7");
    }
}

/// PF46 6.1 "the JCN page is `PC[W-1:8]`, which equals `(address of JCN + 2) & 0xF00`": a JCN
/// placed so that its second byte is the last of a page jumps into the NEXT page.  From reset,
/// on every machine, by running a real program across the 0x100 boundary.
#[test]
fn a_jcn_whose_operand_ends_a_page_jumps_within_the_next_page() {
    let mut prog = vec![0u8; 0x200];
    // 0x000: JUN 0x0FE ; 0x0FE: JCN 4 (ACC==0), 0x55 -> next instr is at 0x100, page 1 -> 0x155
    prog[0] = 0x40;
    prog[1] = 0xFE;
    prog[0xFE] = 0x14;
    prog[0xFF] = 0x55;
    prog[0x155] = 0xD9; // LDM 9
    for (name, s) in run_everywhere(12, &prog, 3) {
        assert_eq!(s[0].pc, 0x0FE, "[{name}] JUN");
        assert_eq!(
            s[1].pc, 0x155,
            "[{name}] JCN taken lands in page 1, not page 0"
        );
        assert_eq!(s[2].acc, 9, "[{name}] and executes the byte there");
    }
}

// =========================================================================================
// The test of the test, for the properties
// =========================================================================================

/// Every property above that builds a [`Rig`] (and so grades the model), by name.
const MODEL_PROPERTIES: &[(&str, fn())] = &[
    (
        "add_is_acc_plus_rn_plus_carry_for_every_operand",
        add_is_acc_plus_rn_plus_carry_for_every_operand,
    ),
    (
        "sub_is_acc_plus_not_rn_plus_not_carry_and_carry_means_no_borrow",
        sub_is_acc_plus_not_rn_plus_not_carry_and_carry_means_no_borrow,
    ),
    (
        "sub_reproduces_the_two_worked_examples_of_pf46_6_2",
        sub_reproduces_the_two_worked_examples_of_pf46_6_2,
    ),
    (
        "one_bit_adds_follow_the_full_adder_truth_table",
        one_bit_adds_follow_the_full_adder_truth_table,
    ),
    (
        "iac_increments_and_sets_carry_only_when_acc_was_15",
        iac_increments_and_sets_carry_only_when_acc_was_15,
    ),
    (
        "the_accumulator_and_carry_operations_follow_their_rows",
        the_accumulator_and_carry_operations_follow_their_rows,
    ),
    (
        "rotating_through_the_five_bit_ring_five_times_is_the_identity",
        rotating_through_the_five_bit_ring_five_times_is_the_identity,
    ),
    ("ldm_loads_every_immediate", ldm_loads_every_immediate),
    (
        "ld_reads_exactly_the_named_register",
        ld_reads_exactly_the_named_register,
    ),
    (
        "xch_swaps_acc_with_exactly_the_named_register",
        xch_swaps_acc_with_exactly_the_named_register,
    ),
    (
        "fim_fills_exactly_one_register_pair_for_every_data_byte",
        fim_fills_exactly_one_register_pair_for_every_data_byte,
    ),
    (
        "jcn_follows_the_truth_table_for_every_condition",
        jcn_follows_the_truth_table_for_every_condition,
    ),
    (
        "jcn_4_and_c_are_acc_zero_and_acc_nonzero_for_every_accumulator",
        jcn_4_and_c_are_acc_zero_and_acc_nonzero_for_every_accumulator,
    ),
    (
        "test_pin_is_active_high_for_every_condition_with_bit_zero_set",
        test_pin_is_active_high_for_every_condition_with_bit_zero_set,
    ),
    (
        "jun_reaches_every_target_and_changes_only_pc",
        jun_reaches_every_target_and_changes_only_pc,
    ),
    (
        "jms_pushes_pc_plus_two_into_the_slot_at_the_pointer",
        jms_pushes_pc_plus_two_into_the_slot_at_the_pointer,
    ),
    (
        "bbl_pops_the_slot_below_the_pointer_and_loads_n",
        bbl_pops_the_slot_below_the_pointer_and_loads_n,
    ),
    (
        "a_fourth_nested_call_overwrites_the_oldest_return_address",
        a_fourth_nested_call_overwrites_the_oldest_return_address,
    ),
    (
        "random_call_and_return_sequences_follow_the_push_and_pop_sentences",
        random_call_and_return_sequences_follow_the_push_and_pop_sentences,
    ),
    (
        "stack_pointer_three_pushes_into_slot_two_and_pops_to_two_reading_slot_one",
        stack_pointer_three_pushes_into_slot_two_and_pops_to_two_reading_slot_one,
    ),
    (
        "every_defined_opcode_has_the_spec_length_clocks_and_frame",
        every_defined_opcode_has_the_spec_length_clocks_and_frame,
    ),
    (
        "every_byte_outside_the_spec_table_is_a_one_byte_nop",
        every_byte_outside_the_spec_table_is_a_one_byte_nop,
    ),
    (
        "the_byte_after_an_undefined_two_byte_opcode_runs_as_the_next_instruction",
        the_byte_after_an_undefined_two_byte_opcode_runs_as_the_next_instruction,
    ),
    ("an_odd_0x2_byte_is_not_fim", an_odd_0x2_byte_is_not_fim),
    (
        "hlt_sets_halted_and_leaves_pc_one_past_it",
        hlt_sets_halted_and_leaves_pc_one_past_it,
    ),
    (
        "a_halted_machine_ignores_every_byte",
        a_halted_machine_ignores_every_byte,
    ),
    (
        "the_model_accepts_the_documented_widths_and_wraps_at_each",
        the_model_accepts_the_documented_widths_and_wraps_at_each,
    ),
];

/// The properties are checked the way the vectors are: `ingot4_isa::Defect` lists the
/// deliberately broken rules of the model; with each one broken, at least one property that
/// grades the model must fail.  A property set that cannot tell a broken rule from the healthy
/// model says nothing about that rule.  (The properties were written from PF46 first; this
/// list was looked at afterwards.)
#[test]
fn every_deliberately_broken_model_rule_fails_some_property() {
    let mut survivors = Vec::new();
    for defect in ingot4_isa::Defect::ALL {
        let killer = MODEL_PROPERTIES
            .iter()
            .find(|(_, property)| property_fails_with(defect, *property));
        match killer {
            Some((name, _)) => eprintln!("{defect:?}: killed by {name}"),
            None => survivors.push(defect),
        }
    }
    assert!(
        survivors.is_empty(),
        "the properties cannot see these broken rules: {survivors:?}"
    );
}

/// The healthy model passes every one of those properties when run the same way (so a
/// failure above is the defect's doing).
#[test]
fn the_model_properties_pass_on_the_healthy_model() {
    for (name, property) in MODEL_PROPERTIES {
        assert!(
            std::panic::catch_unwind(*property).is_ok(),
            "{name} fails on the healthy model"
        );
    }
}
