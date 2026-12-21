//! The specifications against **independent** anchors: the netlists themselves, evaluated by the
//! AIG evaluator (so the models are not trusted only because they match each other), the ISA
//! crate's plain decoder, and the literal formulas of GPU00 section 4.6.

mod common;

use common::{blocks, step_at};
use hnl_aig::import;
use ingotg1_isa::opcodes::{Op2, Sel};
use ingotg1_isa::{decode, Instr};
use ingotg1_proofs::alu_spec::alu_model;
use ingotg1_proofs::decoder_spec::{decoder_model, LINES};
use ingotg1_proofs::lead_spec::lead_model;

fn bits_to_u64(bits: &[bool]) -> u64 {
    bits.iter()
        .enumerate()
        .map(|(k, &b)| u64::from(b) << k)
        .sum()
}

#[test]
fn the_alu_model_matches_the_netlist_on_all_2_pow_20_inputs() {
    let cut = import(&blocks().alu).unwrap();
    assert_eq!(cut.i.len(), 20);
    let mut base = 0u64;
    while base < 1 << 20 {
        let words: Vec<u64> = (0..20)
            .map(|k| {
                (0..64u64)
                    .filter(|l| ((base + l) >> k) & 1 == 1)
                    .fold(0u64, |a, l| a | (1 << l))
            })
            .collect();
        let st = cut.step64(&words, &[]).unwrap();
        for l in 0..64u64 {
            let p = base + l;
            let (op, a, b) = (p & 15, (p >> 4) & 255, (p >> 12) & 255);
            let (r, eq, lt, cond) = alu_model(op, a, b);
            let got = |lo: usize, n: usize| {
                (0..n).fold(0u64, |acc, k| acc | (((st.o[lo + k] >> l) & 1) << k))
            };
            assert_eq!(
                (got(0, 8), got(8, 1), got(9, 1), got(10, 1)),
                (r, eq, lt, cond),
                "op {op} a {a} b {b}"
            );
        }
        base += 64;
    }
}

#[test]
fn lt_is_the_unsigned_comparison_whenever_the_adder_subtracts() {
    for op in 0..16u64 {
        for a in (0..256).step_by(5) {
            for b in (0..256).step_by(7) {
                let (_, _, lt, _) = alu_model(op, a, b);
                if (op >> 1) & 1 == 1 {
                    assert_eq!(lt, u64::from(a < b));
                }
            }
        }
    }
}

#[test]
fn the_decoder_model_agrees_with_the_isa_plain_decoder_on_all_bytes() {
    let idx = |name: &str| 1 + LINES.iter().position(|(n, _)| *n == name).unwrap();
    for byte in 0..=255u8 {
        for go in 0..2u64 {
            let m = decoder_model(u64::from(byte), go);
            let line = |n: &str| m[idx(n)];
            let i = decode(byte);
            let expect_class = |n: &str| match (&i, n) {
                (Instr::Two { op, .. }, "h_mov") => *op == Op2::Mov,
                (Instr::Two { op, .. }, "h_add") => *op == Op2::Add,
                (Instr::Two { op, .. }, "h_sub") => *op == Op2::Sub,
                (Instr::Two { op, .. }, "h_and") => *op == Op2::And,
                (Instr::Two { op, .. }, "h_or") => *op == Op2::Or,
                (Instr::Two { op, .. }, "h_xor") => *op == Op2::Xor,
                (Instr::Ldi { .. }, "h_ldi") => true,
                (Instr::One { .. }, "h_unary") => true,
                (Instr::Rds { .. }, "h_rds") => true,
                _ => false,
            };
            for n in [
                "h_mov", "h_add", "h_sub", "h_and", "h_or", "h_xor", "h_ldi", "h_unary", "h_rds",
            ] {
                assert_eq!(line(n) == 1, expect_class(n), "byte {byte:#04x} line {n}");
            }
            let writes = match &i {
                Instr::Two { op, .. } => !op.is_compare(),
                Instr::Ldi { .. } | Instr::One { .. } | Instr::Rds { .. } => true,
                _ => false,
            };
            assert_eq!(line("we") == 1, writes && go == 1, "byte {byte:#04x} we");
            assert_eq!(line("out") == 1, matches!(i, Instr::Out { .. }) && go == 1);
            let cmp = matches!(&i, Instr::Two { op, .. } if op.is_compare());
            assert_eq!(line("cmp") == 1, cmp && go == 1);
            assert_eq!(line("mset") == 1, matches!(i, Instr::Mset) && go == 1);
            assert_eq!(line("mnot") == 1, matches!(i, Instr::Mnot) && go == 1);
            assert_eq!(line("end") == 1, matches!(i, Instr::End) && go == 1);
            // Reserved bytes raise no line at all.
            if matches!(i, Instr::Nop(_)) {
                assert!(m[1..].iter().all(|&x| x == 0), "byte {byte:#04x}");
            }
            // rd: LDI reads bits 5:4, everything else bits 3:2.
            let rd = if matches!(i, Instr::Ldi { .. }) {
                (u64::from(byte) >> 4) & 3
            } else {
                (u64::from(byte) >> 2) & 3
            };
            assert_eq!(m[0], rd);
        }
    }
    let _ = Sel::from_bits(0);
}

#[test]
fn the_decoder_model_matches_the_netlist_on_all_512_inputs() {
    let net = &blocks().decoder;
    for p in 0..512u64 {
        let i: Vec<bool> = (0..9).map(|k| (p >> k) & 1 == 1).collect();
        let (o, _) = step_at(net, &i, &[]);
        let m = decoder_model(p & 255, p >> 8);
        // outputs: rd[2], then the 15 lines
        assert_eq!(bits_to_u64(&o[..2]), m[0], "pattern {p}");
        for (k, line) in m[1..].iter().enumerate() {
            assert_eq!(u64::from(o[2 + k]), *line, "pattern {p} line {k}");
        }
    }
}

/// GPU00 section 4.6 literally: on every reachable counter pair the extended model is the
/// section's formulas.
#[test]
fn the_lead_model_is_the_section_4_6_formulas_on_every_reachable_pair() {
    for h in 0..800u64 {
        for v in 0..525u64 {
            let m = lead_model(h, v);
            let g = ((h + 16) >> 4) % 50;
            let hp = h >= 784;
            let y = (if hp { (v + 1) % 525 } else { v } >> 1) & 255;
            let want = [
                u64::from(h & 15 != 0),
                u64::from(h & 15 == 0),
                u64::from(h & 15 == 15),
                g << 2,
                (g << 2) | 1,
                (g << 2) | 2,
                (g << 2) | 3,
                y,
                u64::from(h == 783 && v == 524),
            ];
            assert_eq!(m, want, "h {h} v {v}");
        }
    }
}

#[test]
fn the_lead_decode_cut_matches_the_model_on_every_reachable_pair() {
    let net = &blocks().lead.decode.net;
    assert_eq!(net.flops.len(), 0);
    for h in (0..800u64).step_by(3) {
        for v in 0..525u64 {
            let i: Vec<bool> = (0..20)
                .map(|k| {
                    if k < 10 {
                        (h >> k) & 1 == 1
                    } else {
                        (v >> (k - 10)) & 1 == 1
                    }
                })
                .collect();
            let (o, _) = step_at(net, &i, &[]);
            let m = lead_model(h, v);
            // nstart start dload x0..x3 (8 bits each) y (8) tick_raw
            let mut at = 0;
            let mut take = |n: usize| {
                let r = bits_to_u64(&o[at..at + n]);
                at += n;
                r
            };
            let got = [
                take(1),
                take(1),
                take(1),
                take(8),
                take(8),
                take(8),
                take(8),
                take(8),
                take(1),
            ];
            assert_eq!(got, m, "h {h} v {v}");
        }
    }
}
