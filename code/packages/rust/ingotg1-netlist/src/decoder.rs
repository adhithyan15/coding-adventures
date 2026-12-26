//! # `ig1_decoder`: the shader decoder, generated from the ISA table (slice G1-05)
//!
//! One instruction byte in, a handful of control lines out. Nothing here is a hand-copied
//! table: every line is defined by a **predicate over [`ingotg1_isa::opcodes::Instr`]**, the
//! plain decoder of the ISA crate (`opcodes.rs`, spec section 2.2), and the gates are *derived*
//! from the 256-entry truth table that predicate produces. If the ISA crate changed an
//! encoding, the netlist would follow.
//!
//! ## From table to gates
//!
//! ```text
//!   Instr predicate --(evaluate on all 256 bytes)--> truth table  f : byte -> {0,1}
//!        truth table --(Quine-McCluskey: merge minterms that differ in one bit)--> prime cubes
//!        prime cubes --(cover loop as in `product_terms`, then drop redundant cubes)--> a sum of products
//!        sum of products --(AND of literals per cube, OR across cubes)--> gates
//! ```
//!
//! A **cube** is a pattern over the eight bits where some bits are "don't care". For example
//! the line `we` (any register-writing instruction) is 1 for bytes `00..5F`, `80..DF` but not
//! the compares `60..7F` and not `E0..FF`. The merge step discovers that this is
//! `NOT b5 OR NOT b6`, which is equivalent to `NAND(b5, b6)`: nobody wrote that down.
//!
//! ```text
//!   byte  b7 b6 b5 b4 | we          reading the cubes:
//!   0x00   0  0  0  0 | 1           ~b5         covers 0x00-0x1F 0x40-0x5F 0x80-0x9F 0xC0-0xDF
//!   0x4F   0  1  0  0 | 1           ~b6         covers 0x00-0x3F 0x80-0xBF
//!   0x60   0  1  1  0 | 0           (the compares: b6 = b5 = 1, b7 = 0)
//!   0xE4   1  1  1  0 | 0           (MSET: b6 = b5 = 1)
//! ```
//!
//! ## The lines
//!
//! ```text
//!   ungated (select the result mux; harmless on their own, the write enable is gated)
//!     h_mov h_add h_sub h_and h_or h_xor   the six writing two-register families (ops 0..5)
//!     h_ldi h_unary h_rds                  LDI, SHL/SHR/NOT/SWP, RDS
//!   gated by `go` (every state-changing line, spec P2: "done gates every state-changing line")
//!     we     a register is written (two-register ops 0..5, LDI, unary, RDS)
//!     out    OUT              cmp   CMPEQ or CMPLT        mset  MSET     mnot  MNOT
//!     end    END
//!   rd[1:0]  the destination register: byte[5:4] for LDI, byte[3:2] for everything else
//!            (the field positions are *derived* from the ISA decoder, see below)
//! ```
//!
//! `rs`, `imm4` and the `RDS`/unary selector are plain wires of the byte (`byte[1:0]`,
//! `byte[3:0]`), so they cost no cell and are not outputs. `CMPEQ` versus `CMPLT` is `byte[4]`.
//!
//! **Reserved bytes `0xE6..=0xFE` and all unlisted codes decode to nothing**: no line rises.
//! That is exactly the ISA's `Instr::Nop`, and the exhaustive test checks it.
//!
//! ## The input `go`
//!
//! The decoder's second input is `go = NOT done_eff` (from [`crate::done_gate`]), *not* the raw
//! `done` flop. Spec section 7.2 P2 counts this as the "`done`" bit (`2^8 x 2 = 512`
//! inputs): it must be `done_eff` because `END` is forgotten at slot 0 (spec 2.4), so gating
//! on the raw flop would freeze slot 0.

use std::collections::{BTreeSet, HashMap};

use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};
use ingotg1_isa::opcodes::{decode as isa_decode, Instr, Op2};

/// A cube over the eight byte bits: `(value, care)`. Bit `k` is a *literal* when
/// `care >> k & 1 == 1`, and the literal is true when `value >> k & 1 == 1`. A cube matches
/// byte `x` when `x & care == value`.
type Cube = (u8, u8);

/// The exact cell count of the generated decoder (inline form). The builder checks that this
/// many cells still fit before building; a test pins it to the real count, so a change to the
/// ISA table that grows the decoder fails loudly instead of being silently under-reserved.
pub const DECODER_CELLS: usize = 39;

/// Number of inputs of the decoder: the byte and `go`.
pub const DECODER_INPUTS: usize = 9;

/// One decoder line: its port name, whether `go` gates it, and its definition as a predicate
/// over the ISA's plain decoder.
struct Line {
    name: &'static str,
    gated: bool,
    pred: fn(Instr) -> bool,
}

fn two(i: Instr, want: Op2) -> bool {
    matches!(i, Instr::Two { op, .. } if op == want)
}

const LINES: [Line; 15] = [
    Line {
        name: "h_mov",
        gated: false,
        pred: |i| two(i, Op2::Mov),
    },
    Line {
        name: "h_add",
        gated: false,
        pred: |i| two(i, Op2::Add),
    },
    Line {
        name: "h_sub",
        gated: false,
        pred: |i| two(i, Op2::Sub),
    },
    Line {
        name: "h_and",
        gated: false,
        pred: |i| two(i, Op2::And),
    },
    Line {
        name: "h_or",
        gated: false,
        pred: |i| two(i, Op2::Or),
    },
    Line {
        name: "h_xor",
        gated: false,
        pred: |i| two(i, Op2::Xor),
    },
    Line {
        name: "h_ldi",
        gated: false,
        pred: |i| matches!(i, Instr::Ldi { .. }),
    },
    Line {
        name: "h_unary",
        gated: false,
        pred: |i| matches!(i, Instr::One { .. }),
    },
    Line {
        name: "h_rds",
        gated: false,
        pred: |i| matches!(i, Instr::Rds { .. }),
    },
    Line {
        name: "we",
        gated: true,
        pred: |i| i.writes_reg().is_some(),
    },
    Line {
        name: "out",
        gated: true,
        pred: |i| matches!(i, Instr::Out { .. }),
    },
    Line {
        name: "cmp",
        gated: true,
        pred: |i| matches!(i, Instr::Two { op, .. } if op.is_compare()),
    },
    Line {
        name: "mset",
        gated: true,
        pred: |i| matches!(i, Instr::Mset),
    },
    Line {
        name: "mnot",
        gated: true,
        pred: |i| matches!(i, Instr::Mnot),
    },
    Line {
        name: "end",
        gated: true,
        pred: |i| matches!(i, Instr::End),
    },
];

/// The 1-bit output ports of the decoder module, in order (everything but `rd`).
pub const DECODER_SINGLE_PORTS: [&str; 15] = [
    "h_mov", "h_add", "h_sub", "h_and", "h_or", "h_xor", "h_ldi", "h_unary", "h_rds", "we", "out",
    "cmp", "mset", "mnot", "end",
];

/// The decoder's control lines.
#[derive(Clone, Debug)]
pub struct Decoded {
    /// `MOV`: `rd <- rs`.
    pub h_mov: Sig,
    /// `ADD`.
    pub h_add: Sig,
    /// `SUB`.
    pub h_sub: Sig,
    /// `AND`.
    pub h_and: Sig,
    /// `OR`.
    pub h_or: Sig,
    /// `XOR`.
    pub h_xor: Sig,
    /// `LDI`.
    pub h_ldi: Sig,
    /// `SHL`, `SHR`, `NOT` or `SWP` (the kind is `byte[1:0]`).
    pub h_unary: Sig,
    /// `RDS` (the selector is `byte[1:0]`).
    pub h_rds: Sig,
    /// A register is written, gated by `go`.
    pub we: Sig,
    /// `OUT`, gated by `go`.
    pub out: Sig,
    /// `CMPEQ` or `CMPLT`, gated by `go`.
    pub cmp: Sig,
    /// `MSET`, gated by `go`.
    pub mset: Sig,
    /// `MNOT`, gated by `go`.
    pub mnot: Sig,
    /// `END`, gated by `go`.
    pub end: Sig,
    /// The destination register number, 2 bits.
    pub rd: Bus,
}

impl Decoded {
    fn from_lines(l: &[Sig], rd: Bus) -> Self {
        let at = |k: usize| l[k];
        Decoded {
            h_mov: at(0),
            h_add: at(1),
            h_sub: at(2),
            h_and: at(3),
            h_or: at(4),
            h_xor: at(5),
            h_ldi: at(6),
            h_unary: at(7),
            h_rds: at(8),
            we: at(9),
            out: at(10),
            cmp: at(11),
            mset: at(12),
            mnot: at(13),
            end: at(14),
            rd,
        }
    }

    /// The 1-bit lines in [`DECODER_SINGLE_PORTS`] order.
    pub fn singles(&self) -> [Sig; 15] {
        [
            self.h_mov,
            self.h_add,
            self.h_sub,
            self.h_and,
            self.h_or,
            self.h_xor,
            self.h_ldi,
            self.h_unary,
            self.h_rds,
            self.we,
            self.out,
            self.cmp,
            self.mset,
            self.mnot,
            self.end,
        ]
    }

    pub(crate) fn failed_for(b: &NetlistBuilder) -> Self {
        let p = b.placeholder();
        Decoded::from_lines(&[p; 15], Vec::new())
    }
}

/// The port names of the lines, as the generator knows them (the tests check that this is
/// [`DECODER_SINGLE_PORTS`]).
pub fn line_names() -> [&'static str; 15] {
    std::array::from_fn(|k| LINES[k].name)
}

/// The truth table of one line over all 256 bytes.
fn truth_table(pred: fn(Instr) -> bool) -> [bool; 256] {
    std::array::from_fn(|byte| pred(isa_decode(byte as u8)))
}

/// All prime implicants of `table` (Quine-McCluskey: repeatedly merge two cubes that agree
/// on their care set and differ in exactly one care bit).
fn prime_implicants(table: &[bool; 256]) -> Vec<Cube> {
    let mut current: BTreeSet<Cube> = (0..=255u8)
        .filter(|&x| table[usize::from(x)])
        .map(|x| (x, 0xFF))
        .collect();
    let mut primes: BTreeSet<Cube> = BTreeSet::new();
    while !current.is_empty() {
        let list: Vec<Cube> = current.iter().copied().collect();
        let mut merged: BTreeSet<Cube> = BTreeSet::new();
        let mut next: BTreeSet<Cube> = BTreeSet::new();
        for (i, &(v1, m1)) in list.iter().enumerate() {
            for &(v2, m2) in &list[i + 1..] {
                let d = v1 ^ v2;
                if m1 == m2 && d.count_ones() == 1 {
                    next.insert((v1 & !d, m1 & !d));
                    merged.insert((v1, m1));
                    merged.insert((v2, m2));
                }
            }
        }
        primes.extend(list.iter().filter(|c| !merged.contains(c)));
        current = next;
    }
    primes.into_iter().collect()
}

/// A small sum-of-products cover of `table`. Repeat: take the lowest still-uncovered byte;
/// the best prime implicant overall (most uncovered bytes, fewest literals on a tie) is chosen
/// if it covers that byte, otherwise the first prime implicant that does. So it is greedy
/// only when the global best happens to cover the lowest byte. Afterwards any cube that the
/// others make redundant is dropped. Deterministic. The result is **exact**: the OR of the
/// cubes is 1 on precisely the bytes where `table` is 1.
pub fn product_terms(table: &[bool; 256]) -> Vec<(u8, u8)> {
    let primes = prime_implicants(table);
    let mut uncovered: BTreeSet<u8> = (0..=255u8).filter(|&x| table[usize::from(x)]).collect();
    let mut chosen: Vec<Cube> = Vec::new();
    while let Some(first) = uncovered.first().copied() {
        let best = primes.iter().copied().max_by_key(|&(v, m)| {
            let gain = uncovered.iter().filter(|&&x| x & m == v).count();
            (gain, 8 - m.count_ones(), std::cmp::Reverse((v, m)))
        });
        // (the prime implicants always cover every minterm, so the fallback, the minterm
        // itself, is never needed; it keeps the loop total without a panic)
        let (v, m) = best
            .filter(|&(v, m)| first & m == v)
            .or_else(|| primes.iter().copied().find(|&(v, m)| first & m == v))
            .unwrap_or((first, 0xFF));
        uncovered.retain(|&x| x & m != v);
        chosen.push((v, m));
    }
    let mut k = 0;
    while k < chosen.len() {
        let others: Vec<Cube> = chosen
            .iter()
            .enumerate()
            .filter(|&(j, _)| j != k)
            .map(|(_, &c)| c)
            .collect();
        let redundant = (0..=255u8)
            .filter(|&x| x & chosen[k].1 == chosen[k].0)
            .all(|x| others.iter().any(|&(v, m)| x & m == v));
        if redundant {
            chosen.remove(k);
        } else {
            k += 1;
        }
    }
    chosen
}

/// Which two-bit field of the byte holds the register number picked by `pick`: the offset
/// at which `pick(decode(byte))` equals `byte >> offset & 3` for every byte it applies to.
fn field_offset(pick: fn(Instr) -> Option<u8>) -> Option<usize> {
    (0..=6usize).find(|&off| {
        let mut seen = false;
        for byte in 0..=255u8 {
            if let Some(rd) = pick(isa_decode(byte)) {
                seen = true;
                if rd != (byte >> off) & 3 {
                    return false;
                }
            }
        }
        seen
    })
}

fn rd_of_ldi(i: Instr) -> Option<u8> {
    match i {
        Instr::Ldi { rd, .. } => Some(rd),
        _ => None,
    }
}

fn rd_of_other(i: Instr) -> Option<u8> {
    match i {
        Instr::Two { rd, .. } | Instr::One { rd, .. } | Instr::Rds { rd, .. } => Some(rd),
        _ => None,
    }
}

/// Inline decoder. `byte` must be 8 bits; `go` is `NOT done_eff`.
pub fn decode(b: &mut NetlistBuilder, byte: &Bus, go: Sig) -> Decoded {
    decode_with(b, byte, go, rd_of_ldi, rd_of_other)
}

/// [`decode`] with the two register-field pickers made explicit, so that the failure path
/// (an ISA table with no consistent `rd` field) can be exercised by the unit tests.
fn decode_with(
    b: &mut NetlistBuilder,
    byte: &Bus,
    go: Sig,
    ldi_pick: fn(Instr) -> Option<u8>,
    other_pick: fn(Instr) -> Option<u8>,
) -> Decoded {
    if !(b.check_eq("ig1 decoder byte", 8, byte.len()) && b.budget(Some(DECODER_CELLS))) {
        return Decoded::failed_for(b);
    }
    let fields = field_offset(ldi_pick).zip(field_offset(other_pick));
    if fields.is_none() {
        b.fail(BuildError::BadParameter(
            "ig1 decoder: the ISA table has no consistent rd field".to_string(),
        ));
    }
    let (ldi_at, std_at) = fields.unwrap_or((0, 0));
    if !b.is_ok() {
        return Decoded::failed_for(b);
    }

    // Inverted literals are made on first use, so an unused inverter never exists.
    let mut inverted: [Option<Sig>; 8] = [None; 8];
    let mut terms: HashMap<Cube, Sig> = HashMap::new();
    let mut lines: Vec<Sig> = Vec::with_capacity(LINES.len());
    for line in &LINES {
        let mut products: Vec<Sig> = Vec::new();
        for cube in product_terms(&truth_table(line.pred)) {
            if let Some(&s) = terms.get(&cube) {
                products.push(s);
                continue;
            }
            let (v, m) = cube;
            let mut lits: Vec<Sig> = Vec::new();
            for k in 0..8 {
                if (m >> k) & 1 == 1 {
                    lits.push(if (v >> k) & 1 == 1 {
                        byte[k]
                    } else {
                        *inverted[k].get_or_insert_with(|| b.not(byte[k]))
                    });
                }
            }
            let s = b.and_n(&lits);
            terms.insert(cube, s);
            products.push(s);
        }
        let f = b.or_n(&products);
        lines.push(if line.gated { b.and(f, go) } else { f });
    }

    // rd = LDI ? byte[ldi_at+1:ldi_at] : byte[std_at+1:std_at]
    let ldi = lines[6];
    let rd: Bus = (0..2)
        .map(|k| b.mux(byte[std_at + k], byte[ldi_at + k], ldi))
        .collect();
    Decoded::from_lines(&lines, rd)
}

/// Defines module `ig1_decoder`: inputs `byte[8]`, `go`; outputs `rd[2]` and the 1-bit lines
/// of [`DECODER_SINGLE_PORTS`]. Returns its name.
pub fn decoder_module(b: &mut NetlistBuilder) -> String {
    let name = "ig1_decoder".to_string();
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let byte = m.input("byte", 8);
            let go = m.input_bit("go");
            let d = decode(m, &byte, go);
            m.output_bus("rd", &d.rd);
            for (port, sig) in DECODER_SINGLE_PORTS.iter().zip(d.singles()) {
                m.output_sig(port, sig);
            }
        });
    });
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picker that contradicts itself: every register-bearing byte claims rd = 3.
    fn always_three(i: Instr) -> Option<u8> {
        rd_of_other(i).map(|_| 3)
    }

    fn never(_: Instr) -> Option<u8> {
        None
    }

    #[test]
    fn an_inconsistent_rd_field_is_a_build_error_not_a_panic() {
        for (a, o) in [
            (
                rd_of_ldi as fn(Instr) -> Option<u8>,
                always_three as fn(Instr) -> Option<u8>,
            ),
            (never as fn(Instr) -> Option<u8>, rd_of_other),
        ] {
            let mut b = NetlistBuilder::new("t");
            let byte = b.input("byte", 8);
            let go = b.input_bit("go");
            let d = decode_with(&mut b, &byte, go, a, o);
            assert!(d.rd.is_empty());
            assert!(matches!(b.finish(), Err(BuildError::BadParameter(_))));
        }
    }

    #[test]
    fn the_real_rd_fields_are_bits_5_4_for_ldi_and_3_2_otherwise() {
        assert_eq!(field_offset(rd_of_ldi), Some(4));
        assert_eq!(field_offset(rd_of_other), Some(2));
    }
}
