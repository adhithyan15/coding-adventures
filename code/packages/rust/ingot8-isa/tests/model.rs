//! # The model on its own: the isa-table cross-check and the rules, from the contract
//!
//! Everything here runs without an oracle (the oracles are in `tests/oracles.rs` and
//! `tests/directed.rs`):
//!
//! * the model's decoder against the isa-table data, byte by byte (**exhaustive over the 256
//!   first bytes**: class, mnemonic, length, access to `M`, bus cycles, defined or not);
//! * the canonical effect record of every first byte, derived from the table row and the
//!   pre-state (`common::expected_fx`), from many random pre-states;
//! * the ALU (immediate form, and all eight register/`M` source forms), `INR`/`DCR` of every
//!   destination, the rotates and the conditions against independently written references
//!   (16-bit signed arithmetic, a bit loop for parity, bit-by-bit rotates), **exhaustive over the
//!   operand axes named in each test**; conditions are enumerated over all 16 flag combinations
//!   and stack depths 0 to 7 (not only depth 1);
//! * hand-computed examples, one per class, so a failure names the rule it breaks;
//! * the state and machine API, including every typed error.

mod common;
use common::{expected_fx, frame_check};

use ingot8_isa::opcodes::{self, defined_count, info};
use ingot8_isa::state::{StateError, A, H, L, M};
use ingot8_isa::step::cycles_of;
use ingot8_isa::{
    decode, step, step_lanes, AluOp, Case, Class, Ext, Flags, Fx, Machine, MachineError, Op, RotOp,
    State,
};

fn ext(b0: u8, b1: u8, b2: u8) -> Ext {
    Ext {
        b0,
        b1,
        b2,
        mval: 0,
        pin: 0,
    }
}

/// A running state with `pc`, the accumulator and the flags set.
fn st(pc: u16, a: u8, flags: Flags) -> State {
    let mut s = State::reset();
    s.stack[0] = pc;
    s.set_reg(A, a);
    s.flags = flags;
    s
}

fn flags(cy: bool, z: bool, s: bool, p: bool) -> Flags {
    Flags { cy, z, s, p }
}

// ------------------------------------------------------------- the table cross-check --

#[test]
fn decoder_equals_the_isa_table_on_all_256_bytes() {
    for b in 0..=255u8 {
        let row = info(b);
        let op = decode(b);
        assert_eq!(row.byte, b);
        assert_eq!(op.is_defined(), row.defined, "{b:#04x} defined");
        assert_eq!(op.class(), row.class, "{b:#04x} class");
        assert_eq!(op.mnemonic(), row.mnemonic, "{b:#04x} mnemonic");
        assert_eq!(op.length(), row.length, "{b:#04x} length");
        assert_eq!(cycles_of(&op), row.cycles, "{b:#04x} bus cycles");
        assert_eq!(op.reads_m(), row.mem.reads(), "{b:#04x} reads M");
        assert_eq!(op.writes_m(), row.mem.writes(), "{b:#04x} writes M");
    }
}

#[test]
fn the_class_counts_are_the_contract_counts() {
    let count = |c: Class| (0..=255u8).filter(|&b| decode(b).class() == c).count();
    let want = [
        (Class::Mov, 37),
        (Class::Mvi, 8),
        (Class::Inr, 8),
        (Class::Dcr, 8),
        (Class::Alu, 64),
        (Class::AluI, 8),
        (Class::Rot, 4),
        (Class::In, 8),
        (Class::Out, 4),
        (Class::Jmp, 1),
        (Class::Jcc, 8),
        (Class::Cal, 1),
        (Class::Ccc, 8),
        (Class::Ret, 1),
        (Class::Rcc, 15),
        (Class::Rst, 8),
        (Class::Hlt, 2),
        (Class::Undef, 63),
    ];
    assert_eq!(want.iter().map(|w| w.1).sum::<usize>(), 256);
    for (class, n) in want {
        assert_eq!(count(class), n, "{}", class.name());
        // The class names round-trip through the table's spelling.
        assert_eq!(Class::from_name(class.name()), Some(class));
    }
    assert_eq!(Class::from_name("NOPE"), None);
    assert_eq!(defined_count(), 193);
    assert_eq!((0..=255u8).filter(|&b| decode(b).is_defined()).count(), 193);
    assert_eq!(opcodes::table().len(), 256);
}

#[test]
fn the_table_cycles_are_the_documented_cpi_function() {
    // INR r 1, MOV r,M 2, INR M 3, MVI M 3, JMP 3, IN/OUT 2, halted 0 (a stutter, one clock).
    assert_eq!(info(0x00).cycles, 1);
    assert_eq!(info(0x86).cycles, 2);
    assert_eq!(info(0x30).cycles, 3);
    assert_eq!(info(0x36).cycles, 3);
    assert_eq!(info(0x7C).cycles, 3);
    assert_eq!(info(0x41).cycles, 2);
    assert_eq!(info(0x22).cycles, 2);
    let mut halted = State::reset();
    halted.halted = true;
    let r = step(&halted, &ext(0x7C, 0, 0));
    assert_eq!((r.fx.cycles, r.fx.clocks()), (0, 1u16));
    // Max 3 bus cycles = 9 clocks, min 1 = 3 clocks.
    let max = (0..=255u8).map(|b| info(b).cycles).max().unwrap();
    assert_eq!(max, 3);
    let fx = Fx {
        cycles: 3,
        ..Fx::default()
    };
    assert_eq!(fx.clocks(), 9);
}

// ---------------------------------------------------------- the ALU, exhaustively --

/// An independently written reference: 16-bit signed arithmetic and a bit loop for parity.
fn reference(op: AluOp, a: u8, b: u8, cy: bool) -> (u8, bool, bool) {
    let (ai, bi, ci) = (i32::from(a), i32::from(b), i32::from(cy));
    let (wide, carry) = match op {
        AluOp::Add => (ai + bi, ai + bi > 255),
        AluOp::Adc => (ai + bi + ci, ai + bi + ci > 255),
        AluOp::Sub | AluOp::Cmp => (ai - bi, ai - bi < 0),
        AluOp::Sbb => (ai - bi - ci, ai - bi - ci < 0),
        AluOp::Ana => (ai & bi, false),
        AluOp::Xra => (ai ^ bi, false),
        AluOp::Ora => (ai | bi, false),
    };
    (wide.rem_euclid(256) as u8, carry, op != AluOp::Cmp)
}

fn parity_even(r: u8) -> bool {
    (0..8).filter(|i| r >> i & 1 == 1).count() % 2 == 0
}

#[test]
fn alu_exhaustive_over_all_operands_and_carries() {
    let ops = [
        AluOp::Add,
        AluOp::Adc,
        AluOp::Sub,
        AluOp::Sbb,
        AluOp::Ana,
        AluOp::Xra,
        AluOp::Ora,
        AluOp::Cmp,
    ];
    let mut checked = 0u32;
    for (k, &op) in ops.iter().enumerate() {
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                for (cy, pz) in (0..16u8).map(|k| (k & 1 != 0, k >> 1)) {
                    // every prior z s p pattern (the 3 an ALU cannot produce included)
                    let prior = flags(cy, pz & 1 != 0, pz & 2 != 0, pz & 4 != 0);
                    let (r, carry, writes) = reference(op, a, b, cy);
                    // The immediate form: opcode 11 OOO 100, operand b1.
                    let s0 = st(0x100, a, prior);
                    let got = step(&s0, &ext(0xC4 | (k as u8) << 3, b, 0)).next;
                    assert_eq!(
                        got.a(),
                        if writes { r } else { a },
                        "{op:?} {a:#x} {b:#x} {cy}"
                    );
                    assert_eq!(
                        got.flags,
                        flags(carry, r == 0, r & 0x80 != 0, parity_even(r)),
                        "{op:?} {a:#x} {b:#x} {cy}"
                    );
                    assert_eq!(got.pc(), 0x102);
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 8 * 65536 * 16);
}

#[test]
fn alu_every_register_and_memory_form_exhaustive_against_the_reference() {
    // All 8 operations x all 8 source codes (6 = M) x every A x every second operand x CY.
    for op in 0..8u8 {
        let aop = [
            AluOp::Add,
            AluOp::Adc,
            AluOp::Sub,
            AluOp::Sbb,
            AluOp::Ana,
            AluOp::Xra,
            AluOp::Ora,
            AluOp::Cmp,
        ][op as usize];
        for src in 0..8u8 {
            for a in 0..=255u8 {
                for b in 0..=255u8 {
                    for (cy, pz) in (0..16u8).map(|k| (k & 1 != 0, k >> 1)) {
                        let prior = flags(cy, pz & 1 != 0, pz & 2 != 0, pz & 4 != 0);
                        let mut s = st(0x10, a, prior);
                        let mut e = ext(0x80 | op << 3 | src, 0, 0);
                        let bb = if src == A { a } else { b };
                        if src == M {
                            e.mval = b;
                        } else if src != A {
                            s.set_reg(src, b);
                        }
                        let (r, carry, writes) = reference(aop, a, bb, cy);
                        let got = step(&s, &e).next;
                        assert_eq!(
                            got.a(),
                            if writes { r } else { a },
                            "op {op} src {src} {a:#x} {b:#x} {cy}"
                        );
                        assert_eq!(
                            got.flags,
                            flags(carry, r == 0, r & 0x80 != 0, parity_even(r)),
                            "op {op} src {src} {a:#x} {b:#x} {cy}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn alu_register_and_memory_forms_read_the_right_source() {
    // ADD x for every source code: the register's value, or `mval` for M (code 6).
    for src in 0..8u8 {
        let mut s = st(0, 0x10, Flags::default());
        for code in [0u8, 1, 2, 3, 4, 5] {
            s.set_reg(code, 0x20 + code);
        }
        s.set_reg(H, 0x12);
        s.set_reg(L, 0x34);
        let mut e = ext(0x80 | src, 0, 0);
        e.mval = 0x77;
        let got = step(&s, &e);
        let b = match src {
            M => 0x77,
            A => 0x10,
            H => 0x12,
            L => 0x34,
            c => 0x20 + c,
        };
        assert_eq!(got.next.a(), 0x10 + b, "source {src}");
        assert_eq!(got.fx.cycles, if src == M { 2 } else { 1 });
        assert_eq!(got.fx.mem_addr, if src == M { 0x1234 } else { 0 });
        assert!(!got.fx.mem_we);
    }
}

#[test]
fn the_worked_example_of_the_module_docs() {
    // SBB C with A = 0x10, C = 0x10, CY = 1  ->  0xFF, borrow, s = 1, p = 1.
    let mut s = st(5, 0x10, flags(true, false, false, false));
    s.set_reg(1, 0x10);
    let got = step(&s, &ext(0x99, 0, 0)).next;
    assert_eq!(got.a(), 0xFF);
    assert_eq!(got.flags, flags(true, false, true, true));
    assert_eq!(got.pc(), 6);
}

#[test]
fn cmp_leaves_a_alone_and_sets_flags_of_a_minus_b() {
    let s = st(0, 5, Flags::default());
    let got = step(&s, &ext(0xFC, 5, 0)).next; // CPI 5
    assert_eq!(got.a(), 5);
    assert_eq!(got.flags, flags(false, true, false, true));
    let got = step(&s, &ext(0xFC, 6, 0)).next; // 5 < 6: borrow, r = 0xFF
    assert_eq!(got.flags, flags(true, false, true, true));
}

// ------------------------------------------------------------- INR / DCR / rotates --

#[test]
fn inr_dcr_every_destination_and_value_leave_carry_alone() {
    for dest in 0..8u8 {
        for v in 0..=255u8 {
            for cy in [false, true] {
                for (byte, delta) in [(dest << 3, 1u8), (dest << 3 | 1, 0xFF)] {
                    let mut s = st(0x20, 0x55, flags(cy, true, true, true));
                    s.set_reg(H, 0x12);
                    s.set_reg(L, 0x34);
                    if dest != M {
                        s.set_reg(dest, v);
                    }
                    let mut e = ext(byte, 0, 0);
                    e.mval = v;
                    let r = step(&s, &e);
                    let want = v.wrapping_add(delta);
                    if dest == M {
                        assert!(r.fx.mem_we);
                        assert_eq!((r.fx.mem_addr, r.fx.mem_wdata), (0x1234, want));
                    } else {
                        assert_eq!(r.next.reg(dest), Some(want), "{byte:#04x} v={v:#x}");
                        assert!(!r.fx.mem_we);
                    }
                    assert_eq!(
                        r.next.flags,
                        flags(cy, want == 0, want & 0x80 != 0, parity_even(want))
                    );
                    assert_eq!(r.next.pc(), 0x21);
                }
            }
        }
    }
}

#[test]
fn inr_and_dcr_on_memory_are_read_modify_write() {
    let mut s = st(0x10, 0, Flags::default());
    s.set_reg(H, 0xC5); // bits 7:6 ignored
    s.set_reg(L, 0x34);
    let mut e = ext(0x30, 0, 0); // INR M
    e.mval = 0xFF;
    let r = step(&s, &e);
    assert!(r.fx.mem_we);
    assert_eq!(
        (r.fx.mem_addr, r.fx.mem_wdata, r.fx.cycles),
        (0x0534, 0x00, 3)
    );
    assert!(r.next.flags.z);
    let mut e = ext(0x31, 0, 0); // DCR M
    e.mval = 0x00;
    let r = step(&s, &e);
    assert_eq!((r.fx.mem_wdata, r.next.flags.s), (0xFF, true));
}

/// The bits of a byte, least significant first.
fn bits(v: u8) -> [bool; 8] {
    std::array::from_fn(|i| v >> i & 1 == 1)
}

fn from_bits(b: [bool; 8]) -> u8 {
    b.iter()
        .enumerate()
        .fold(0, |acc, (i, &x)| acc | u8::from(x) << i)
}

/// A rotate written bit by bit, from the picture of the 9-bit ring `CY A7 A6 .. A0`:
/// `RLC` and `RRC` rotate the 8-bit ring and copy the bit that wrapped into `CY`;
/// `RAL` and `RAR` rotate the 9-bit ring that includes `CY`.
fn rotate_reference(kind: u8, a: u8, cy: bool) -> (u8, bool) {
    let old = bits(a);
    let mut new = [false; 8];
    match kind {
        0 => {
            // RLC: new[i+1] = old[i], new[0] = old[7], CY = old[7]
            for i in 0..8 {
                new[(i + 1) % 8] = old[i];
            }
            (from_bits(new), old[7])
        }
        1 => {
            // RRC: new[i] = old[i+1], new[7] = old[0], CY = old[0]
            for i in 0..8 {
                new[i] = old[(i + 1) % 8];
            }
            (from_bits(new), old[0])
        }
        2 => {
            // RAL: new[i+1] = old[i], new[0] = CY, CY = old[7]
            new[1..8].copy_from_slice(&old[..7]);
            new[0] = cy;
            (from_bits(new), old[7])
        }
        _ => {
            // RAR: new[i] = old[i+1], new[7] = CY, CY = old[0]
            new[..7].copy_from_slice(&old[1..8]);
            new[7] = cy;
            (from_bits(new), old[0])
        }
    }
}

#[test]
fn rotates_exhaustive_against_a_bit_by_bit_reference() {
    for a in 0..=255u8 {
        for cy in [false, true] {
            let before = flags(cy, true, true, false);
            for kind in 0..4u8 {
                let byte = kind << 3 | 0x02; // 0x02 0x0A 0x12 0x1A
                let (want_a, want_cy) = rotate_reference(kind, a, cy);
                let got = step(&st(0, a, before), &ext(byte, 0, 0)).next;
                assert_eq!(got.a(), want_a, "{byte:#04x} a={a:#x} cy={cy}");
                // CY only: z s p are untouched.
                assert_eq!(got.flags, flags(want_cy, true, true, false));
            }
        }
    }
    assert_eq!(RotOp::Rlc.name(), "RLC");
}

// ------------------------------------------------------------------------ MOV / MVI --

#[test]
fn mov_covers_registers_and_memory_and_touches_no_flags() {
    let f = flags(true, true, false, true);
    let mut s = st(0, 0x5A, f);
    for code in 0..6u8 {
        s.set_reg(code, 0x10 + code);
    }
    s.set_reg(H, 0x23);
    s.set_reg(L, 0x45);
    // MOV B,E : 01 000 011 = 0x43
    let r = step(&s, &ext(0x43, 0, 0));
    assert_eq!(r.next.reg(0), Some(0x13));
    assert_eq!(r.next.flags, f);
    assert_eq!((r.fx.cycles, r.fx.mem_we), (1, false));
    // MOV M,H : writes the VALUE of H (0x23) at {H[5:0], L} = 0x2345
    let r = step(&s, &ext(0x74, 0, 0));
    assert_eq!(
        (r.fx.mem_we, r.fx.mem_addr, r.fx.mem_wdata, r.fx.cycles),
        (true, 0x2345, 0x23, 2)
    );
    // MOV A,M is CAL (0x7E): the hole. 0x7B is MOV A,E.
    let r = step(&s, &ext(0x7B, 0, 0));
    assert_eq!(r.next.a(), 0x13);
    // MOV L,M : 01 101 110 = 0x6E ; reads mval
    let mut e = ext(0x6E, 0, 0);
    e.mval = 0xEE;
    let r = step(&s, &e);
    assert_eq!(r.next.reg(L), Some(0xEE));
    assert_eq!((r.fx.mem_we, r.fx.mem_addr), (false, 0x2345));
}

#[test]
fn mvi_loads_the_immediate_or_writes_it_to_memory() {
    let s = st(0x3000, 0, flags(true, true, true, true));
    let r = step(&s, &ext(0x1E, 0x42, 0)); // MVI E
    assert_eq!(r.next.reg(3), Some(0x42));
    assert_eq!((r.next.pc(), r.fx.cycles), (0x3002, 2));
    assert_eq!(r.next.flags, s.flags);
    let mut s = s;
    s.set_reg(H, 0x01);
    s.set_reg(L, 0x02);
    let r = step(&s, &ext(0x36, 0x99, 0)); // MVI M
    assert_eq!(
        (r.fx.mem_we, r.fx.mem_addr, r.fx.mem_wdata, r.fx.cycles),
        (true, 0x0102, 0x99, 3)
    );
}

// -------------------------------------------------------------------- IN / OUT / HLT --

#[test]
fn in_and_out() {
    let s = st(0, 0x6C, Flags::default());
    let mut e = ext(0x79, 0, 0); // IN 7
    e.pin = 0xAB;
    let r = step(&s, &e);
    assert_eq!(
        (r.next.a(), r.fx.io_port, r.fx.io_we, r.fx.cycles),
        (0xAB, 7, false, 2)
    );
    let r = step(&s, &ext(0x2A, 0, 0)); // OUT 21
    assert_eq!((r.fx.io_we, r.fx.io_port, r.fx.io_wdata), (true, 21, 0x6C));
    let mut want = s;
    want.stack[0] = 1; // OUT changes nothing but the program counter
    assert_eq!(r.next, want);
}

#[test]
fn hlt_advances_pc_and_halts_both_bytes() {
    for b in [0x76u8, 0xFF] {
        let r = step(&st(0x10, 0, Flags::default()), &ext(b, 0, 0));
        assert!(r.next.halted && !r.next.fault);
        assert_eq!((r.next.pc(), r.fx.cycles, r.fx.fault), (0x11, 1, false));
    }
}

// ----------------------------------------------------------------- control transfer --

#[test]
fn jump_target_ignores_the_top_two_bits_of_the_high_byte() {
    // Operand bytes 0x34 0xD2 give target 0x1234.
    let r = step(&st(0x100, 0, Flags::default()), &ext(0x7C, 0x34, 0xD2));
    assert_eq!(r.next.pc(), 0x1234);
    assert_eq!((r.next.depth, r.fx.cycles), (0, 3));
}

#[test]
fn conditions_over_every_flag_combination_and_depth() {
    for depth in 0..=7u8 {
        for bits in 0..16u8 {
            let f = flags(bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
            let flag_of = |ccc: u8| [f.cy, f.z, f.s, f.p][ccc as usize];
            for ccc in 0..4u8 {
                for sense in [false, true] {
                    let taken = flag_of(ccc) == sense;
                    let t = u8::from(sense);
                    // J-if: 01 CCC T00; C-if: 01 CCC T10; R-if: 00 CCC 0T1 -> 011 / 111
                    let jcc = 0x40 | ccc << 3 | t << 2;
                    let ccc_byte = 0x42 | ccc << 3 | t << 2;
                    let rcc = 0x03 | ccc << 3 | t << 2;
                    let mut s = st(0x100, 0, f);
                    s.stack = [
                        0x100, 0x0777, 0x0666, 0x0555, 0x0444, 0x0333, 0x0222, 0x0111,
                    ];
                    s.depth = depth;
                    let j = step(&s, &ext(jcc, 0x34, 0x12));
                    let mut want = s;
                    want.stack[0] = if taken { 0x1234 } else { 0x103 };
                    assert_eq!(j.next, want, "J {ccc} {sense} {f:?} depth {depth}");
                    let c = step(&s, &ext(ccc_byte, 0x34, 0x12));
                    let mut want = s;
                    if taken {
                        want.stack = [
                            0x1234, 0x103, 0x0777, 0x0666, 0x0555, 0x0444, 0x0333, 0x0222,
                        ];
                        want.depth = (depth + 1).min(7);
                    } else {
                        want.stack[0] = 0x103;
                    }
                    assert_eq!(c.next, want, "C {ccc} {sense} {f:?} depth {depth}");
                    let r = step(&s, &ext(rcc, 0, 0));
                    let mut want = s;
                    if taken {
                        want.stack = [0x0777, 0x0666, 0x0555, 0x0444, 0x0333, 0x0222, 0x0111, 0];
                        want.depth = depth.saturating_sub(1);
                    } else {
                        want.stack[0] = 0x101;
                    }
                    assert_eq!(r.next, want, "R {ccc} {sense} {f:?} depth {depth}");
                    assert_eq!((r.fx.cycles, j.fx.cycles, c.fx.cycles), (1, 3, 3));
                }
            }
        }
    }
}

#[test]
fn rst_pushes_the_return_address_and_jumps_to_n_times_8() {
    for n in 0..8u8 {
        let s = st(0x200, 0, Flags::default());
        let r = step(&s, &ext(0x05 | n << 3, 0, 0));
        assert_eq!(r.next.pc(), u16::from(n) * 8);
        assert_eq!((r.next.stack[1], r.next.depth, r.fx.cycles), (0x201, 1, 1));
    }
}

#[test]
fn ret_cal_and_the_shift_register_on_arbitrary_states() {
    // F12 on a state with garbage words and every depth, including unreachable ones.
    for depth in 0..=7u8 {
        let mut s = st(0x100, 0, Flags::default());
        s.stack = [0x100, 1, 2, 3, 4, 5, 6, 7];
        s.depth = depth;
        let call = step(&s, &ext(0x7E, 0x00, 0x20)).next; // CAL 0x2000
        assert_eq!(
            call.stack,
            [0x2000, 0x103, 1, 2, 3, 4, 5, 6],
            "word 7 is lost"
        );
        assert_eq!(call.depth, (depth + 1).min(7));
        let ret = step(&s, &ext(0x3F, 0, 0)).next;
        assert_eq!(ret.stack, [1, 2, 3, 4, 5, 6, 7, 0], "word 7 is zero-filled");
        assert_eq!(ret.depth, depth.saturating_sub(1));
    }
}

#[test]
fn the_program_counter_wraps_at_14_bits() {
    let r = step(&st(0x3FFF, 0, Flags::default()), &ext(0x00, 0, 0)); // INR B at the last byte
    assert_eq!(r.next.pc(), 0);
    let r = step(&st(0x3FFE, 0, Flags::default()), &ext(0x06, 1, 0)); // MVI B at 0x3FFE
    assert_eq!(r.next.pc(), 0);
    let r = step(&st(0x3FFF, 0, Flags::default()), &ext(0x7E, 0x00, 0x00)); // CAL at 0x3FFF
    assert_eq!((r.next.pc(), r.next.stack[1]), (0, 2));
}

// ------------------------------------------------------------------- undefined bytes --

#[test]
fn the_63_undefined_bytes_fault_atomically_from_a_rich_state() {
    let mut s = st(0x1234, 0x5A, flags(true, false, true, false));
    s.stack = [0x1234, 1, 2, 3, 4, 5, 6, 7];
    s.depth = 5;
    s.set_reg(H, 0x77);
    let mut n = 0;
    for b in 0..=255u8 {
        if decode(b).is_defined() {
            continue;
        }
        n += 1;
        let r = step(
            &s,
            &Ext {
                b0: b,
                b1: 0xFF,
                b2: 0xFF,
                mval: 0xFF,
                pin: 0xFF,
            },
        );
        let mut want = s;
        want.halted = true;
        want.fault = true;
        assert_eq!(r.next, want, "{b:#04x}");
        assert_eq!(
            r.fx,
            Fx {
                cycles: 1,
                fault: true,
                ..Fx::default()
            },
            "{b:#04x}: no bus effect but the fetch"
        );
        assert_eq!(r.next.check(), Ok(()), "the fault invariant holds");
    }
    assert_eq!(n, 63);
}

#[test]
fn a_halted_state_ignores_every_byte() {
    for depth in 0..=7u8 {
        for fault in [false, true] {
            let mut s = st(0x40, 7, flags(true, true, true, true));
            s.stack[1] = 0x123;
            s.depth = depth;
            s.halted = true;
            s.fault = fault;
            for b in 0..=255u8 {
                let r = step(
                    &s,
                    &Ext {
                        b0: b,
                        b1: 1,
                        b2: 2,
                        mval: 3,
                        pin: 4,
                    },
                );
                assert_eq!(r.next, s, "{b:#04x} depth {depth} fault {fault}");
                assert_eq!(r.fx, Fx::default(), "{b:#04x} depth {depth} fault {fault}");
            }
        }
    }
}

// --------------------------------------------------------------------- state API --

#[test]
fn state_registers_and_addresses() {
    let mut s = State::reset();
    assert_eq!(s, State::default());
    for code in [0u8, 1, 2, 3, 4, 5, 7] {
        assert!(s.set_reg(code, code + 1));
        assert_eq!(s.reg(code), Some(code + 1));
    }
    assert_eq!(s.a(), 8);
    assert_eq!(s.regs(), &[1, 2, 3, 4, 5, 6, 8]);
    assert!(!s.set_reg(M, 9), "M has no storage");
    assert_eq!(s.reg(M), None);
    assert_eq!(s.reg(8), None);
    assert!(!s.set_reg(200, 1));
    s.set_reg(H, 0xFF);
    s.set_reg(L, 0xAB);
    assert_eq!(s.m_address(), 0x3FAB, "H bits 7:6 are ignored");
    assert_eq!(s.pc(), 0);
}

#[test]
fn state_checks_and_hostile_constructors() {
    let ok = State::from_parts([0; 7], Flags::default(), [0; 8], 7, true, true);
    assert!(ok.is_ok());
    assert_eq!(
        State::from_parts(
            [0; 7],
            Flags::default(),
            [0, 0x4000, 0, 0, 0, 0, 0, 0],
            0,
            false,
            false
        ),
        Err(StateError::WideStackWord {
            index: 1,
            value: 0x4000
        })
    );
    assert_eq!(
        State::from_parts([0; 7], Flags::default(), [0; 8], 8, false, false),
        Err(StateError::DepthTooLarge(8))
    );
    assert_eq!(
        State::from_parts([0; 7], Flags::default(), [0; 8], 0, false, true),
        Err(StateError::FaultWithoutHalt)
    );
    for e in [
        StateError::WideStackWord {
            index: 1,
            value: 0x4000,
        },
        StateError::DepthTooLarge(9),
        StateError::FaultWithoutHalt,
    ] {
        assert!(!e.to_string().is_empty());
    }
}

#[test]
fn step_never_panics_on_illegal_states() {
    // Depth 200, wide words, fault without halt: the result is computed, nothing panics. Every
    // running (defined) instruction ends with the program counter masked to 14 bits, a popped wide
    // return address included; an undefined byte returns the state unchanged, wide word and all.
    for depth in [0u8, 3, 7, 200] {
        for wide in 0..=8usize {
            // wide = 8: every word wide; otherwise only word `wide`
            let mut s = st(0x1234, 1, Flags::default());
            s.depth = depth;
            s.fault = true;
            for (i, w) in s.stack.iter_mut().enumerate() {
                *w = if wide == 8 || i == wide {
                    0xFFFF
                } else {
                    0x0100 + i as u16
                };
            }
            for b in 0..=255u8 {
                let r = step(&s, &ext(b, 0xFF, 0xFF));
                if decode(b).is_defined() {
                    assert!(
                        r.next.pc() <= 0x3FFF,
                        "{b:#04x} depth {depth} wide {wide}: pc {:#06x}",
                        r.next.pc()
                    );
                } else {
                    assert_eq!(
                        r.next.stack, s.stack,
                        "{b:#04x}: undefined leaves the stack"
                    );
                }
            }
        }
    }
    // The case the masking exists for: a taken return pops a wide word 1 into the program counter.
    let mut s = st(0x10, 0, Flags::default());
    s.stack[1] = 0xFFFF;
    assert_eq!(step(&s, &ext(0x3F, 0, 0)).next.pc(), 0x3FFF);
    // A halted state is returned as it is, wide word included.
    s.halted = true;
    s.stack[0] = 0xFFFF;
    assert_eq!(step(&s, &ext(0x3F, 0, 0)).next, s);
}

#[test]
fn flags_of_result_and_by_code() {
    let f = Flags::of_result(0x81, true);
    assert_eq!(f, flags(true, false, true, true));
    assert_eq!(Flags::of_result(0, false), flags(false, true, false, true));
    assert_eq!(
        Flags::of_result(0x01, false),
        flags(false, false, false, false)
    );
    let f = flags(true, false, true, false);
    assert_eq!(
        [f.by_code(0), f.by_code(1), f.by_code(2), f.by_code(3)],
        [true, false, true, false]
    );
    assert_eq!(
        f.by_code(4),
        f.by_code(0),
        "only the low two bits are used (F9)"
    );
}

// ------------------------------------------------------------------ machine and lanes --

#[test]
fn machine_runs_a_small_program_and_reports_its_effects() {
    // MVI A,0x21 ; OUT 17 ; MVI H,0x10 ; MVI L,0x00 ; MOV M,A ; IN 3 ; HLT
    let prog = [0x3E, 0x21, 0x22, 0x26, 0x10, 0x2E, 0x00, 0x77, 0x59, 0x76];
    let mut m = Machine::default();
    m.input[3] = 0x5C;
    m.load(&prog, 0).unwrap();
    let n = m.run(100);
    assert_eq!(n, 7);
    assert!(m.state.halted);
    assert_eq!(m.output[17], 0x21);
    assert_eq!(m.peek(0x1000), 0x21);
    assert_eq!(m.state.a(), 0x5C);
    assert_eq!(m.run(100), 0, "halted: nothing runs");
    // Reset keeps memory and the input latches and clears the outputs (F11).
    m.reset();
    assert_eq!(m.state, State::reset());
    assert_eq!(m.output, [0; 24]);
    assert_eq!((m.peek(0x1000), m.input[3]), (0x21, 0x5C));
    assert_eq!(m.memory().len(), 1 << 14);
    m.run(1000);
    // Output port 25 and 29 do not exist as latches; the machine never indexes past 23.
    let mut m2 = Machine::new();
    m2.load(&[0x32, 0x3A, 0x76], 0).unwrap();
    m2.run(10);
    assert_eq!(m2.output, [0; 24]);
}

#[test]
fn machine_load_is_atomic_and_wraps_addresses() {
    let mut m = Machine::new();
    assert_eq!(
        m.load(&[1, 2, 3], 0x3FFE),
        Err(MachineError::OutOfRange {
            start: 0x3FFE,
            len: 3
        })
    );
    assert_eq!(m.peek(0x3FFE), 0, "a refused load changes nothing");
    assert_eq!(
        m.load(&[1], usize::MAX),
        Err(MachineError::OutOfRange {
            start: usize::MAX,
            len: 1
        })
    );
    assert!(m.load(&[], 0x4000).is_ok());
    m.poke(0x4001, 9); // wraps to 1
    assert_eq!(m.peek(1), 9);
    assert!(!MachineError::OutOfRange { start: 1, len: 2 }
        .to_string()
        .is_empty());
    assert!(!MachineError::TooManyLanes(65).to_string().is_empty());
}

#[test]
fn machine_ext_reads_the_right_bytes() {
    let mut m = Machine::new();
    m.input[2] = 0x99;
    m.load(&[0x51, 0xAA, 0xBB], 0x3FFF).unwrap_err(); // does not fit
    m.poke(0x3FFF, 0x51); // IN 2
    m.poke(0, 0xAA);
    m.poke(1, 0xBB);
    m.state.stack[0] = 0x3FFF;
    m.state.set_reg(H, 0x12);
    m.state.set_reg(L, 0x34);
    m.poke(0x1234, 0xCC);
    let e = m.ext();
    assert_eq!(
        e,
        Ext {
            b0: 0x51,
            b1: 0xAA,
            b2: 0xBB,
            mval: 0xCC,
            pin: 0x99
        }
    );
}

#[test]
fn lanes_step_independent_cases() {
    let s = st(0x10, 1, Flags::default());
    let cases: Vec<Case> = (0..LANES_FOR_TEST)
        .map(|i| Case {
            state: s,
            ext: ext(0xC4, i as u8, 0),
        }) // ADI i
        .collect();
    let out = step_lanes(&cases).unwrap();
    assert_eq!(out.len(), 64);
    for (i, r) in out.iter().enumerate() {
        assert_eq!(r.next.a(), 1u8.wrapping_add(i as u8));
    }
    assert_eq!(step_lanes(&[]).unwrap().len(), 0);
    // Distinct states and bytes per lane, halted and faulting lanes among them: each lane is
    // exactly `step` of its own case, and no lane influences another.
    let mut mixed = Vec::new();
    for i in 0..LANES_FOR_TEST {
        let mut t = st(
            0x40 + i as u16,
            (i * 7) as u8,
            flags(i % 2 == 0, i % 3 == 0, i % 5 == 0, i % 7 == 0),
        );
        t.set_reg(H, (i * 3) as u8);
        t.set_reg(L, (i * 11) as u8);
        t.depth = (i % 8) as u8;
        t.stack[1] = 0x200 + i as u16;
        if i % 7 == 3 {
            t.halted = true;
        }
        if i % 11 == 5 {
            t.halted = true;
            t.fault = true;
        }
        mixed.push(Case {
            state: t,
            ext: Ext {
                b0: ((i * 37 + 11) % 256) as u8,
                b1: (i * 5) as u8,
                b2: (i * 13) as u8,
                mval: (i * 17) as u8,
                pin: (i * 19) as u8,
            },
        });
    }
    let out = step_lanes(&mixed).unwrap();
    assert_eq!(out.len(), mixed.len());
    assert!(mixed.iter().any(|c| c.state.halted && !c.state.fault));
    assert!(mixed.iter().any(|c| c.state.fault));
    assert!(mixed.iter().any(|c| !c.state.halted));
    for (i, (c, r)) in mixed.iter().zip(&out).enumerate() {
        assert_eq!(*r, step(&c.state, &c.ext), "lane {i}");
    }
    let too_many = vec![cases[0]; 65];
    assert_eq!(step_lanes(&too_many), Err(MachineError::TooManyLanes(65)));
}

const LANES_FOR_TEST: usize = ingot8_isa::LANES;

#[test]
fn op_naming_is_complete() {
    assert_eq!(AluOp::Sbb.name(), "SBB");
    assert_eq!(AluOp::Sbb.name_imm(), "SBI");
    assert_eq!(decode(0x3F).mnemonic(), "RET");
    assert_eq!(decode(0xFF), Op::Hlt);
    assert_eq!(decode(0x04), Op::Undefined);
    assert_eq!(decode(0x04).mnemonic(), "-");
}

/// The canonical effect record, for every first byte, from many random running pre-states,
/// against a derivation from the isa-table row and the pre-state alone. Also: a running state
/// stays inside the invariants (this is what catches a `fault` set without `halted`).
#[test]
fn effect_record_of_every_byte_is_the_table_derived_canonical_form() {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    for i in 0..300 {
        let mut s = State::reset();
        for code in [0u8, 1, 2, 3, 4, 5, 7] {
            s.set_reg(code, (next() >> 32) as u8);
        }
        if i % 4 == 1 {
            // M at the very last address (H[7:6] set too)
            s.set_reg(H, 0xFF);
            s.set_reg(L, 0xFF);
        }
        let n = next();
        s.flags = flags(n & 1 != 0, n & 2 != 0, n & 4 != 0, n & 8 != 0);
        for w in s.stack.iter_mut() {
            *w = (next() >> 40) as u16 & 0x3FFF;
        }
        s.depth = (next() % 8) as u8;
        assert_eq!(s.check(), Ok(()));
        let e = Ext {
            b0: 0,
            b1: (next() >> 24) as u8,
            b2: (next() >> 32) as u8,
            mval: (next() >> 16) as u8,
            pin: (next() >> 8) as u8,
        };
        // Halted and halted+faulted states, at this depth and program counter: a stutter.
        for fault in [false, true] {
            let mut h = s;
            h.halted = true;
            h.fault = fault;
            for b in 0..=255u8 {
                let r = step(&h, &Ext { b0: b, ..e });
                assert_eq!(r.next, h, "halted stutter (fault {fault}) of {b:#04x}");
                assert_eq!(
                    r.fx,
                    Fx::default(),
                    "halted stutter (fault {fault}) of {b:#04x}"
                );
            }
        }
        for b in 0..=255u8 {
            let e = Ext { b0: b, ..e };
            let r = step(&s, &e);
            frame_check(b, &s, &e, &r.next);
            assert_eq!(r.fx, expected_fx(b, &s, &e), "{b:#04x}");
            assert_eq!(r.next.check(), Ok(()), "{b:#04x}: invariants");
            assert_eq!(
                r.next.fault,
                !decode(b).is_defined(),
                "{b:#04x}: fault only for undefined"
            );
        }
    }
}

#[test]
fn clocks_cannot_overflow() {
    for cycles in 0..=255u8 {
        let fx = Fx {
            cycles,
            ..Fx::default()
        };
        assert_eq!(
            fx.clocks(),
            if cycles == 0 {
                1
            } else {
                3 * u16::from(cycles)
            }
        );
    }
    assert_eq!(
        Fx {
            cycles: 255,
            ..Fx::default()
        }
        .clocks(),
        765
    );
}

/// `MOV`, `MVI`, `IN` and `OUT` change no flag, from all 16 flag combinations (the three `z s p`
/// patterns an ALU cannot produce are among them), and `RST` and `JMP` act exactly as the shift
/// register says on a garbage stack at every depth.
#[test]
fn no_flags_for_moves_and_io_and_rst_jmp_on_a_garbage_stack() {
    for byte in (0..=255u8).filter(|&b| {
        matches!(
            decode(b).class(),
            Class::Mov | Class::Mvi | Class::In | Class::Out
        )
    }) {
        for k in 0..16u8 {
            let f = flags(k & 1 != 0, k & 2 != 0, k & 4 != 0, k & 8 != 0);
            let mut s = st(0x40, 0x5A, f);
            s.set_reg(H, 0x12);
            s.set_reg(L, 0x34);
            let mut e = ext(byte, 0x77, 0);
            e.mval = 0x88;
            e.pin = 0x99;
            assert_eq!(step(&s, &e).next.flags, f, "{byte:#04x} flags {k:04b}");
        }
    }
    for depth in 0..=7u8 {
        let mut s = st(0x100, 0, Flags::default());
        s.stack = [0x100, 1, 2, 3, 4, 5, 6, 7];
        s.depth = depth;
        for n in 0..8u8 {
            let r = step(&s, &ext(0x05 | n << 3, 0, 0)).next;
            assert_eq!(
                r.stack,
                [u16::from(n) * 8, 0x101, 1, 2, 3, 4, 5, 6],
                "RST {n}"
            );
            assert_eq!(r.depth, (depth + 1).min(7));
        }
        let r = step(&s, &ext(0x7C, 0x34, 0x12)).next;
        assert_eq!(
            r.stack,
            [0x1234, 1, 2, 3, 4, 5, 6, 7],
            "JMP leaves every other word alone"
        );
        assert_eq!(r.depth, depth);
    }
}

#[test]
fn state_check_finds_a_wide_word_at_every_index_halted_or_not() {
    for index in 0..8usize {
        for halted in [false, true] {
            let mut s = State::reset();
            s.halted = halted;
            s.stack[index] = 0x4000;
            assert_eq!(
                s.check(),
                Err(StateError::WideStackWord {
                    index,
                    value: 0x4000
                }),
                "index {index} halted {halted}"
            );
            let mut stack = [0u16; 8];
            stack[index] = 0xFFFF;
            assert_eq!(
                State::from_parts([0; 7], Flags::default(), stack, 0, halted, halted),
                Err(StateError::WideStackWord {
                    index,
                    value: 0xFFFF
                })
            );
        }
    }
    // A halted, faulted but otherwise legal state is accepted; a halted state with depth 8 is not.
    assert!(State::from_parts([0; 7], Flags::default(), [0; 8], 0, true, true).is_ok());
    assert_eq!(
        State::from_parts([0; 7], Flags::default(), [0; 8], 8, true, true),
        Err(StateError::DepthTooLarge(8))
    );
}

#[test]
fn machine_load_at_a_start_run_bounds_and_error_text() {
    let mut m = Machine::new();
    m.load(&[0xAA, 0xBB], 0x0100).unwrap();
    assert_eq!((m.peek(0x0100), m.peek(0x0101), m.peek(0)), (0xAA, 0xBB, 0));
    // The last bytes of memory, exactly fitting.
    m.load(&[1, 2, 3], 0x3FFD).unwrap();
    assert_eq!((m.peek(0x3FFD), m.peek(0x3FFE), m.peek(0x3FFF)), (1, 2, 3));
    // One byte too many at the top: refused, nothing written.
    assert_eq!(
        m.load(&[9, 9, 9, 9], 0x3FFD),
        Err(MachineError::OutOfRange {
            start: 0x3FFD,
            len: 4
        })
    );
    assert_eq!(m.peek(0x3FFD), 1);
    // run: zero steps, exactly the bound, and a halt inside the bound.
    let mut m = Machine::new(); // memory is all 0x00 = INR B
    assert_eq!(m.run(0), 0);
    assert_eq!(m.state, State::reset());
    assert_eq!(m.run(5), 5);
    assert_eq!((m.state.reg(0), m.state.pc()), (Some(5), 5));
    m.poke(5, 0x76);
    assert_eq!(m.run(100), 1, "HLT counts, the stutter after it does not");
    // Display text names what went wrong.
    assert_eq!(
        MachineError::OutOfRange {
            start: 0x3FFD,
            len: 4
        }
        .to_string(),
        "4 bytes at 0x3ffd exceed the 16 KiB memory"
    );
    assert_eq!(
        MachineError::TooManyLanes(65).to_string(),
        "65 cases exceed the 64 lanes"
    );
    assert_eq!(
        StateError::WideStackWord {
            index: 2,
            value: 0x4000
        }
        .to_string(),
        "stack word 2 is 0x4000, wider than 14 bits"
    );
    assert_eq!(
        StateError::DepthTooLarge(9).to_string(),
        "depth 9 is above 7"
    );
    assert_eq!(
        StateError::FaultWithoutHalt.to_string(),
        "fault is set but halted is not"
    );
}

#[test]
fn from_parts_returns_exactly_what_it_was_given() {
    let f = flags(true, false, true, false);
    let stack = [0x3FFF, 1, 2, 3, 4, 5, 6, 7];
    let regs = [1, 2, 3, 4, 5, 6, 7];
    let s = State::from_parts(regs, f, stack, 5, true, true).unwrap();
    assert_eq!(*s.regs(), regs);
    assert_eq!(s.flags, f);
    assert_eq!(s.stack, stack);
    assert_eq!((s.depth, s.halted, s.fault), (5, true, true));
    let s = State::from_parts(regs, f, stack, 0, false, false).unwrap();
    assert_eq!((s.depth, s.halted, s.fault), (0, false, false));
}

/// `check` reports the wide word first (the lowest index), then the depth, then fault-without-halt.
#[test]
fn state_check_error_precedence() {
    let mut s = State::reset();
    s.stack[3] = 0x4000;
    s.stack[6] = 0x8000;
    s.depth = 9;
    s.fault = true;
    assert_eq!(
        s.check(),
        Err(StateError::WideStackWord {
            index: 3,
            value: 0x4000
        })
    );
    s.stack = [0; 8];
    assert_eq!(s.check(), Err(StateError::DepthTooLarge(9)));
    s.depth = 7;
    assert_eq!(s.check(), Err(StateError::FaultWithoutHalt));
    s.halted = true;
    assert_eq!(s.check(), Ok(()));
}

/// `run` counts the faulting step (as it counts a `HLT`), and stops there.
#[test]
fn run_counts_a_faulting_step() {
    let mut m = Machine::new();
    m.poke(0, 0x00); // INR B
    m.poke(1, 0x04); // undefined
    assert_eq!(m.run(10), 2);
    assert!(m.state.halted && m.state.fault);
    assert_eq!(m.state.pc(), 1, "the program counter is not advanced");
    assert_eq!(m.run(10), 0);
}

/// Every `OpInfo` column is the committed table's column, byte by byte (spec 11.4: `OpInfo`
/// carries every column).
#[test]
fn opinfo_passes_every_table_column_through() {
    let t = ingot8_isa_table_check::committed();
    let mut with_port = 0;
    let mut with_cond = 0;
    let mut with_src = 0;
    for b in 0..=255u8 {
        let (i, r) = (info(b), t.row(b));
        assert_eq!(i.byte, r.byte);
        assert_eq!(i.defined, r.defined, "{b:#04x}");
        assert_eq!(usize::from(i.length), r.length, "{b:#04x}");
        assert_eq!(i.mnemonic, r.mnemonic, "{b:#04x}");
        assert_eq!(i.class.name(), r.class, "{b:#04x}");
        assert_eq!(i.dst, r.dst, "{b:#04x} dst");
        assert_eq!(i.src, r.src, "{b:#04x} src");
        assert_eq!(i.cond, r.cond, "{b:#04x} cond");
        assert_eq!(i.sense, r.sense, "{b:#04x} sense");
        assert_eq!(i.port, r.port, "{b:#04x} port");
        assert_eq!(i.mem, r.mem, "{b:#04x} mem");
        assert_eq!(usize::from(i.cycles), r.cycles, "{b:#04x} cycles");
        assert_eq!(i.bus, r.bus, "{b:#04x} bus");
        with_port += usize::from(r.port.is_some());
        with_cond += usize::from(r.cond.is_some());
        with_src += usize::from(r.src.is_some() && r.class == "ALU");
        // a port only on IN and OUT, a condition only on conditional transfers
        assert_eq!(
            i.port.is_some(),
            matches!(i.class, Class::In | Class::Out),
            "{b:#04x}: port only on IN/OUT"
        );
    }
    assert_eq!(with_port, 12, "8 IN + 4 OUT");
    assert!(with_cond >= 31 && with_src >= 56);
    // all four flag letters occur as a condition, `P` included
    for letter in ['C', 'Z', 'S', 'P'] {
        assert!(
            (0..=255u8).any(|b| info(b).cond == Some(letter)),
            "condition {letter}"
        );
    }
}

/// F10: `IN` and `OUT` are port-decoded in the opcode: 8 `IN` opcodes (ports 0..7) and 4 `OUT`
/// (fields 17, 21, 25, 29), of which two write a latch (F4).
#[test]
fn f10_ports_are_decoded_in_the_opcode() {
    let ins: Vec<u8> = (0..=255u8)
        .filter(|&b| decode(b).class() == Class::In)
        .collect();
    let ports: Vec<u8> = ins.iter().map(|&b| info(b).port.unwrap()).collect();
    assert_eq!(ports, (0..8).collect::<Vec<u8>>());
    for &b in &ins {
        let mut e = ext(b, 0, 0);
        e.pin = 0xA5 ^ b;
        assert_eq!(step(&State::reset(), &e).next.a(), 0xA5 ^ b, "{b:#04x}");
    }
    let outs: Vec<u8> = (0..=255u8)
        .filter(|&b| decode(b).class() == Class::Out)
        .collect();
    let fields: Vec<u8> = outs.iter().map(|&b| info(b).port.unwrap()).collect();
    assert_eq!(fields, vec![17, 21, 25, 29]);
    let mut writing = 0;
    for &b in &outs {
        let r = step(&State::reset(), &ext(b, 0, 0));
        if r.fx.io_we {
            writing += 1;
            assert_eq!(
                info(b).port.unwrap(),
                r.fx.io_port,
                "{b:#04x}: latch = field"
            );
        }
    }
    assert_eq!(writing, 2);
}
