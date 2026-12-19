//! Every instruction row of spec section 2.3, tested at 8 bits against an expectation written
//! out by hand per row (not through the interpreter).
//!
//! * Each two-register row is run over **all 65,536 `(a, b)` pairs** with `rd = r0`, `rs = r1`,
//!   in four contexts (active, masked off, frozen by `done`, slot 0 re-arming), and over a
//!   sample of pairs for **all 16 `(rd, rs)` combinations**.
//! * The one-register rows are run over all 256 values for every `rd`.
//! * `LDI` over all 16 immediates and 4 destinations, `RDS` over several `(g, y, f)`, `OUT`
//!   over all 256 values, and every one of the 256 bytes is run once for "touches nothing but
//!   what its row says".

mod common;

use common::{random_state, Rng};
use ingotg1_isa::concrete::{step_cases, CASES};
use ingotg1_isa::opcodes::{decode, encode, Instr, Op1, Op2, Sel};
use ingotg1_isa::state::{ArrayScalar, Clock};

/// What an instruction does to one lane, per the table of section 2.3.
#[derive(Clone, Copy, Debug)]
enum Eff {
    /// `r[rd] <- v`, predicated.
    Reg(usize, u8),
    /// `m <- m_eff AND cond`.
    Cmp(bool),
    /// `c <- v`, predicated.
    Colour(u8),
    /// `m <- 1`.
    Mset,
    /// `m <- NOT m_eff`.
    Mnot,
    /// Nothing but the default `m <- m_eff`.
    Nothing,
}

/// The expectation for the whole array after one clock.
fn expect(
    before: &ArrayScalar,
    clk: &Clock,
    eff: &dyn Fn(usize, &ArrayScalar) -> Eff,
    is_end: bool,
) -> ArrayScalar {
    let mut after = *before;
    let done_eff = before.done && clk.t != 0;
    for k in 0..4 {
        let l = &before.lanes[k];
        let m_eff = clk.t == 0 || !l.moff;
        let n = &mut after.lanes[k];
        if !done_eff {
            let mut m = m_eff;
            match eff(k, before) {
                Eff::Reg(rd, v) => {
                    if m_eff {
                        n.r[rd] = v;
                    }
                }
                Eff::Cmp(cond) => m = m_eff && cond,
                Eff::Colour(v) => {
                    if m_eff {
                        n.c = v & 63;
                    }
                }
                Eff::Mset => m = true,
                Eff::Mnot => m = !m_eff,
                Eff::Nothing => {}
            }
            n.moff = !m;
        }
        if clk.t == 15 {
            n.d = n.c;
        }
    }
    after.done = done_eff || is_end;
    after
}

/// The four contexts every row is run in: (t, moff, done).
const CONTEXTS: [(u8, bool, bool); 7] = [
    (3, false, false),  // active
    (3, true, false),   // masked off
    (3, false, true),   // frozen by END
    (0, true, true),    // slot 0: mask forced active, freeze lifted
    (15, true, false),  // slot 15, masked: d loads the unchanged c
    (15, false, false), // slot 15, active: d loads the c the last OUT writes
    (15, false, true),  // slot 15 while frozen: d still loads c (spec 4.3)
];

/// Run `cases` (any number) through the model 64 at a time and compare with `want`.
fn check(cases: &[(ArrayScalar, Clock)], want: &[ArrayScalar], what: &str) {
    for (chunk, wchunk) in cases.chunks(CASES).zip(want.chunks(CASES)) {
        let got = step_cases(chunk).expect("a concrete step");
        for (i, (g, w)) in got.iter().zip(wchunk).enumerate() {
            assert_eq!(g, w, "{what}: case {i}: {:?}", chunk[i]);
        }
    }
}

fn base_state(rd: usize, rs: usize, a: u8, b: u8, lane_k: usize, junk: &mut Rng) -> [u8; 4] {
    let mut r = [junk.byte(), junk.byte(), junk.byte(), junk.byte()];
    r[rd] = a.wrapping_add(lane_k as u8);
    r[rs] = b;
    r
}

/// Build the cases of one two-register row over `pairs`, in every context.
fn two_reg_row(
    name: &str,
    op: u8,
    rd: usize,
    rs: usize,
    pairs: &mut dyn Iterator<Item = (u8, u8)>,
    f: &dyn Fn(u8, u8) -> Eff,
) {
    let byte = (op << 4) | ((rd as u8) << 2) | rs as u8;
    let mut junk = Rng(0x1234_5678_9ABC_DEF1);
    let mut cases = Vec::new();
    let mut wants = Vec::new();
    for (a, b) in pairs {
        for &(t, moff, done) in &CONTEXTS {
            let mut s = ArrayScalar::default();
            for (k, l) in s.lanes.iter_mut().enumerate() {
                l.r = base_state(rd, rs, a, b, k, &mut junk);
                l.moff = moff;
                l.c = junk.byte() & 63;
                l.d = junk.byte() & 63;
            }
            s.done = done;
            let clk = Clock {
                byte,
                t,
                g: 7,
                y: 9,
                f: 11,
            };
            let eff = |k: usize, st: &ArrayScalar| f(st.lanes[k].r[rd], st.lanes[k].r[rs]);
            wants.push(expect(&s, &clk, &eff, false));
            cases.push((s, clk));
        }
    }
    check(&cases, &wants, name);
}

fn all_pairs() -> impl Iterator<Item = (u8, u8)> {
    (0..=255u8).flat_map(|a| (0..=255u8).map(move |b| (a, b)))
}

#[test]
fn two_register_rows_exhaustive_over_all_a_b() {
    let rd = 0;
    two_reg_row("MOV", 0, rd, 1, &mut all_pairs(), &|_, b| Eff::Reg(rd, b));
    two_reg_row("ADD", 1, rd, 1, &mut all_pairs(), &|a, b| {
        Eff::Reg(rd, a.wrapping_add(b))
    });
    two_reg_row("SUB", 2, rd, 1, &mut all_pairs(), &|a, b| {
        Eff::Reg(rd, a.wrapping_sub(b))
    });
    two_reg_row("AND", 3, rd, 1, &mut all_pairs(), &|a, b| {
        Eff::Reg(rd, a & b)
    });
    two_reg_row("OR", 4, rd, 1, &mut all_pairs(), &|a, b| {
        Eff::Reg(rd, a | b)
    });
    two_reg_row("XOR", 5, rd, 1, &mut all_pairs(), &|a, b| {
        Eff::Reg(rd, a ^ b)
    });
    two_reg_row("CMPEQ", 6, rd, 1, &mut all_pairs(), &|a, b| {
        Eff::Cmp(a == b)
    });
    two_reg_row("CMPLT", 7, rd, 1, &mut all_pairs(), &|a, b| Eff::Cmp(a < b));
}

#[test]
fn two_register_rows_in_every_register_combination() {
    let mut rng = Rng(42);
    let sample: Vec<(u8, u8)> = [
        (0, 0),
        (0, 255),
        (255, 0),
        (255, 255),
        (1, 2),
        (2, 1),
        (128, 127),
    ]
    .into_iter()
    .chain((0..120).map(|_| (rng.byte(), rng.byte())))
    .collect();
    for rd in 0..4 {
        for rs in 0..4 {
            let it = || sample.iter().copied();
            // when rd == rs both operands are the one register, whose value is `b`
            two_reg_row("MOV", 0, rd, rs, &mut it(), &|_, b| Eff::Reg(rd, b));
            two_reg_row("ADD", 1, rd, rs, &mut it(), &|a, b| {
                Eff::Reg(rd, a.wrapping_add(b))
            });
            two_reg_row("SUB", 2, rd, rs, &mut it(), &|a, b| {
                Eff::Reg(rd, a.wrapping_sub(b))
            });
            two_reg_row("AND", 3, rd, rs, &mut it(), &|a, b| Eff::Reg(rd, a & b));
            two_reg_row("OR", 4, rd, rs, &mut it(), &|a, b| Eff::Reg(rd, a | b));
            two_reg_row("XOR", 5, rd, rs, &mut it(), &|a, b| Eff::Reg(rd, a ^ b));
            two_reg_row("CMPEQ", 6, rd, rs, &mut it(), &|a, b| Eff::Cmp(a == b));
            two_reg_row("CMPLT", 7, rd, rs, &mut it(), &|a, b| Eff::Cmp(a < b));
        }
    }
}

#[test]
fn one_register_rows_over_all_values() {
    let mut junk = Rng(7);
    for (kk, name) in [(0u8, "SHL"), (1, "SHR"), (2, "NOT"), (3, "SWP")] {
        for rd in 0..4usize {
            let byte = 0xC0 | ((rd as u8) << 2) | kk;
            let mut cases = Vec::new();
            let mut wants = Vec::new();
            for a in 0..=255u8 {
                for &(t, moff, done) in &CONTEXTS {
                    let mut s = random_state(&mut junk);
                    for (k, l) in s.lanes.iter_mut().enumerate() {
                        l.r[rd] = a.wrapping_mul(3).wrapping_add(k as u8 * 17);
                        l.moff = moff;
                    }
                    s.done = done;
                    let clk = Clock {
                        byte,
                        t,
                        ..Clock::default()
                    };
                    let eff = |k: usize, st: &ArrayScalar| {
                        let v = st.lanes[k].r[rd];
                        Eff::Reg(
                            rd,
                            match kk {
                                0 => (u16::from(v) << 1) as u8,
                                1 => v >> 1,
                                2 => 255 - v,
                                _ => (v & 0x0F) * 16 + v / 16,
                            },
                        )
                    };
                    wants.push(expect(&s, &clk, &eff, false));
                    cases.push((s, clk));
                }
            }
            check(&cases, &wants, name);
        }
    }
}

#[test]
fn ldi_over_all_immediates_and_destinations() {
    let mut junk = Rng(99);
    let mut cases = Vec::new();
    let mut wants = Vec::new();
    for rd in 0..4usize {
        for imm in 0..16u8 {
            for &(t, moff, done) in &CONTEXTS {
                let mut s = random_state(&mut junk);
                for l in s.lanes.iter_mut() {
                    l.moff = moff;
                }
                s.done = done;
                let clk = Clock {
                    byte: 0x80 | ((rd as u8) << 4) | imm,
                    t,
                    ..Clock::default()
                };
                let eff = |_: usize, _: &ArrayScalar| Eff::Reg(rd, imm);
                wants.push(expect(&s, &clk, &eff, false));
                cases.push((s, clk));
            }
        }
    }
    check(&cases, &wants, "LDI");
}

#[test]
fn rds_reads_x_y_f_and_lane() {
    let mut junk = Rng(5);
    let mut cases = Vec::new();
    let mut wants = Vec::new();
    for rd in 0..4usize {
        for sel in 0..4u8 {
            for (g, y, f) in [(0u8, 0u8, 0u8), (20, 3, 255), (39, 239, 128), (63, 255, 1)] {
                for &(t, moff, done) in &CONTEXTS {
                    let mut s = random_state(&mut junk);
                    for l in s.lanes.iter_mut() {
                        l.moff = moff;
                    }
                    s.done = done;
                    let clk = Clock {
                        byte: 0xD0 | ((rd as u8) << 2) | sel,
                        t,
                        g,
                        y,
                        f,
                    };
                    let eff = move |k: usize, _: &ArrayScalar| {
                        Eff::Reg(
                            rd,
                            match sel {
                                0 => g.wrapping_mul(4).wrapping_add(k as u8), // 4*g + k
                                1 => y,
                                2 => f,
                                _ => k as u8,
                            },
                        )
                    };
                    wants.push(expect(&s, &clk, &eff, false));
                    cases.push((s, clk));
                }
            }
        }
    }
    check(&cases, &wants, "RDS");
}

#[test]
fn out_keeps_the_low_six_bits_and_masked_lanes_keep_their_colour() {
    let mut junk = Rng(11);
    let mut cases = Vec::new();
    let mut wants = Vec::new();
    for rs in 0..4usize {
        for v in 0..=255u8 {
            for &(t, moff, done) in &CONTEXTS {
                let mut s = random_state(&mut junk);
                for l in s.lanes.iter_mut() {
                    l.r[rs] = v;
                    l.moff = moff;
                }
                s.done = done;
                let clk = Clock {
                    byte: 0xE0 | rs as u8,
                    t,
                    ..Clock::default()
                };
                let eff = move |_: usize, _: &ArrayScalar| Eff::Colour(v);
                wants.push(expect(&s, &clk, &eff, false));
                cases.push((s, clk));
            }
        }
    }
    check(&cases, &wants, "OUT");
}

#[test]
fn mask_instructions_mset_mnot_end_and_the_reserved_nops() {
    let mut junk = Rng(13);
    for byte in 0xE4..=0xFFu8 {
        let mut cases = Vec::new();
        let mut wants = Vec::new();
        for _ in 0..40 {
            for &(t, moff, done) in &CONTEXTS {
                let mut s = random_state(&mut junk);
                for l in s.lanes.iter_mut() {
                    l.moff = moff ^ junk.flag();
                }
                s.done = done;
                let clk = Clock {
                    byte,
                    t,
                    ..Clock::default()
                };
                let eff = move |_: usize, _: &ArrayScalar| match byte {
                    0xE4 => Eff::Mset,
                    0xE5 => Eff::Mnot,
                    _ => Eff::Nothing, // END and every reserved byte change no lane state
                };
                wants.push(expect(&s, &clk, &eff, byte == 0xFF));
                cases.push((s, clk));
            }
        }
        check(&cases, &wants, &format!("byte {byte:#04X}"));
    }
}

#[test]
fn every_byte_decodes_and_encode_inverts_decode() {
    for b in 0..=255u8 {
        assert_eq!(encode(decode(b)), b, "byte {b:#04X}");
    }
    assert_eq!(
        decode(0x00),
        Instr::Two {
            op: Op2::Mov,
            rd: 0,
            rs: 0
        }
    );
    assert_eq!(
        decode(0xC7),
        Instr::One {
            op: Op1::Swp,
            rd: 1
        }
    );
    assert_eq!(decode(0xD6), Instr::Rds { rd: 1, sel: Sel::F });
    assert_eq!(decode(0xE6), Instr::Nop(0xE6));
    assert_eq!(decode(0xFE), Instr::Nop(0xFE));
    assert_eq!(decode(0xFF), Instr::End);
}

#[test]
fn the_mask_demo_from_section_2_4_worked_example() {
    // CMPLT r0,r1 / OUT r2 / MNOT / OUT r3 on lanes x = 80..83 against 81.
    let mut s = ArrayScalar::default();
    for (k, l) in s.lanes.iter_mut().enumerate() {
        l.r = [80 + k as u8, 81, 48, 3];
    }
    let steps = [0x71u8, 0xE2, 0xE5, 0xE3];
    let mut colours = Vec::new();
    for (i, &byte) in steps.iter().enumerate() {
        let clk = Clock {
            byte,
            t: 5 + i as u8,
            ..Clock::default()
        };
        s = step_cases(&[(s, clk)]).unwrap().remove(0);
        colours.push([s.lanes[0].c, s.lanes[1].c, s.lanes[2].c, s.lanes[3].c]);
    }
    assert_eq!(colours[1], [48, 0, 0, 0]);
    assert_eq!(colours[3], [48, 3, 3, 3]);
}
