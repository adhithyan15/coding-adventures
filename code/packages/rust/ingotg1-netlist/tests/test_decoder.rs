//! G1-05 / P2: `ig1_decoder` is total and correct.
//!
//! The decoder has nine inputs (the byte and `go`, the P2 "`done`" bit), so the check
//! enumerates **2^9 = 512** vectors and asserts that count. The expected values are written
//! here as a plain `match` on `ingotg1_isa::opcodes::decode`, with no code shared with the
//! generator in `src/decoder.rs`; a second test rebuilds the ISA's own `Instr` from the
//! netlist's outputs for every byte and requires it to equal `decode(byte)`.

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hnl_builder::{Bus, NetlistBuilder, Sig};
use ingotg1_isa::opcodes::{decode as isa_decode, Instr, Op1, Op2, Sel};
use ingotg1_netlist::{
    decode, decoder_module, line_names, product_terms, DECODER_INPUTS, DECODER_SINGLE_PORTS,
};

const INS: [(&str, u32); 2] = [("byte", 8), ("go", 1)];
const OUTS: [(&str, u32); 16] = [
    ("rd", 2),
    ("h_mov", 1),
    ("h_add", 1),
    ("h_sub", 1),
    ("h_and", 1),
    ("h_or", 1),
    ("h_xor", 1),
    ("h_ldi", 1),
    ("h_unary", 1),
    ("h_rds", 1),
    ("we", 1),
    ("out", 1),
    ("cmp", 1),
    ("mset", 1),
    ("mnot", 1),
    ("end", 1),
];

fn build(wrap: impl FnOnce(&mut NetlistBuilder, &Bus, Sig) -> ingotg1_netlist::Decoded) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let byte = b.input("byte", 8);
    let go = b.input_bit("go");
    let d = wrap(&mut b, &byte, go);
    b.output_bus("rd", &d.rd);
    for (port, sig) in DECODER_SINGLE_PORTS.iter().zip(d.singles()) {
        b.output_sig(port, sig);
    }
    b.finish().expect("build")
}

fn decoder_nl() -> Netlist {
    build(decode)
}

/// The expected outputs for `(byte, go)`: `[rd, h_mov .. h_rds, we, out, cmp, mset, mnot, end]`.
fn expected(byte: u8, go: bool) -> Vec<u64> {
    let i = isa_decode(byte);
    let two = |op: Op2| matches!(i, Instr::Two { op: o, .. } if o == op);
    let ldi = matches!(i, Instr::Ldi { .. });
    // rd: the ISA's own field (bits 5:4 for LDI, bits 3:2 otherwise); for the instructions
    // that have no destination the value is a deterministic don't-care, bits 3:2.
    let rd = match i {
        Instr::Ldi { rd, .. } | Instr::Two { rd, .. } | Instr::One { rd, .. } => u64::from(rd),
        Instr::Rds { rd, .. } => u64::from(rd),
        _ => u64::from((byte >> 2) & 3),
    };
    let g = |x: bool| u64::from(x && go);
    let u = |x: bool| u64::from(x);
    vec![
        rd,
        u(two(Op2::Mov)),
        u(two(Op2::Add)),
        u(two(Op2::Sub)),
        u(two(Op2::And)),
        u(two(Op2::Or)),
        u(two(Op2::Xor)),
        u(ldi),
        u(matches!(i, Instr::One { .. })),
        u(matches!(i, Instr::Rds { .. })),
        g(i.writes_reg().is_some()),
        g(matches!(i, Instr::Out { .. })),
        g(matches!(i, Instr::Two { op, .. } if op.is_compare())),
        g(matches!(i, Instr::Mset)),
        g(matches!(i, Instr::Mnot)),
        g(matches!(i, Instr::End)),
    ]
}

fn check(nl: &Netlist) -> Result<usize, String> {
    exhaustive(nl, &INS, &OUTS, &|v| expected(v[0] as u8, v[1] == 1))
}

#[test]
fn p2_exhaustive_all_512_inputs() {
    let nl = decoder_nl();
    assert_valid(&nl);
    let n = check(&nl).expect("the decoder equals the ISA table");
    let bits: u32 = INS.iter().map(|x| x.1).sum();
    assert_eq!(bits as usize, DECODER_INPUTS);
    assert_eq!(n, 1usize << bits, "enumerated count must equal 2^inputs");
    assert_eq!(n, 512);
}

#[test]
fn the_module_form_is_the_same_function() {
    let mut b = NetlistBuilder::new("top");
    let name = decoder_module(&mut b);
    let byte = b.input("byte", 8);
    let go = b.input_bit("go");
    let o = b.instance("u_dec", &name, &[("byte", &byte), ("go", &vec![go])]);
    let rd = b.out_bus(&o, "rd");
    b.output_bus("rd", &rd);
    for p in DECODER_SINGLE_PORTS {
        let s = b.out_sig(&o, p);
        b.output_sig(p, s);
    }
    let nl = b.finish().expect("build");
    assert_valid(&nl);
    assert_eq!(check(&nl).expect("module form"), 512);
    assert_eq!(cell_count(&nl), cell_count(&decoder_nl()));
}

#[test]
fn every_byte_decodes_to_exactly_what_the_isa_decodes() {
    let nl = decoder_nl();
    let seen = observe(&nl, &INS, &OUTS);
    assert_eq!(seen.len(), 512);
    let mut nops = 0;
    for (v, o) in &seen {
        let (byte, go) = (v[0] as u8, v[1] == 1);
        if !go {
            // frozen: every state-changing line is low whatever the byte is
            assert_eq!(&o[10..16], &[0u64; 6], "byte {byte:#04x} with go = 0");
            continue;
        }
        let rd = o[0] as u8;
        let rs = byte & 3;
        let lines = &o[1..];
        let high: Vec<usize> = (0..lines.len()).filter(|&k| lines[k] == 1).collect();
        // `we` is the union of the nine writing classes, so it is high *with* its class line.
        // Class lines: 0..=8 are h_*, 9 = we, 10 = out, 11 = cmp, 12 = mset, 13 = mnot, 14 = end.
        let class: Vec<usize> = high.iter().copied().filter(|&k| k != 9).collect();
        assert!(class.len() <= 1, "{byte:#04x}: several classes {class:?}");
        let got = match class.first().copied() {
            Some(k @ 0..=5) => Instr::Two {
                op: [Op2::Mov, Op2::Add, Op2::Sub, Op2::And, Op2::Or, Op2::Xor][k],
                rd,
                rs,
            },
            Some(6) => Instr::Ldi { rd, imm: byte & 15 },
            Some(7) => Instr::One {
                op: Op1::from_bits(byte & 3),
                rd,
            },
            Some(8) => Instr::Rds {
                rd,
                sel: Sel::from_bits(byte & 3),
            },
            Some(10) => Instr::Out { rs },
            Some(11) => Instr::Two {
                op: if (byte >> 4) & 1 == 1 {
                    Op2::CmpLt
                } else {
                    Op2::CmpEq
                },
                rd,
                rs,
            },
            Some(12) => Instr::Mset,
            Some(13) => Instr::Mnot,
            Some(14) => Instr::End,
            None => {
                nops += 1;
                Instr::Nop(byte)
            }
            Some(k) => panic!("unexpected class {k}"),
        };
        assert_eq!(got, isa_decode(byte), "byte {byte:#04x}");
        // `we` is high exactly for the instructions that write a register
        assert_eq!(
            lines[9] == 1,
            got.writes_reg().is_some(),
            "we for {byte:#04x}"
        );
    }
    // 0xE6..=0xFE is 25 reserved bytes
    assert_eq!(nops, 25);
}

#[test]
fn the_line_names_are_the_port_names() {
    assert_eq!(line_names(), DECODER_SINGLE_PORTS);
}

#[test]
fn cell_count_is_recorded() {
    // The spec estimated about 70 cells (section 3.4); the generated decoder is smaller.
    let nl = decoder_nl();
    assert_eq!(cell_count(&nl), 39);
    assert_eq!(cell_count(&nl), ingotg1_netlist::DECODER_CELLS);
    assert_eq!(count_kind(&nl, "NOT"), 8);
    assert_eq!(count_kind(&nl, "MUX2"), 2);
}

// ----------------------------------------------------------------- the generator itself

fn eval(cubes: &[(u8, u8)], x: u8) -> bool {
    cubes.iter().any(|&(v, m)| x & m == v)
}

#[test]
fn product_terms_are_exact_for_all_the_fixed_tables() {
    let tables: Vec<[bool; 256]> = vec![
        [false; 256],
        [true; 256],
        std::array::from_fn(|x| x < 0x60),
        std::array::from_fn(|x| x == 0xFF),
        std::array::from_fn(|x| x % 2 == 1),
        std::array::from_fn(|x| (x as u8).count_ones() % 2 == 1),
    ];
    for t in tables {
        let cubes = product_terms(&t);
        for x in 0..=255u8 {
            assert_eq!(eval(&cubes, x), t[usize::from(x)], "byte {x:#04x}");
        }
    }
    assert!(product_terms(&[false; 256]).is_empty());
    assert_eq!(product_terms(&[true; 256]), vec![(0, 0)]);
}

#[test]
fn product_terms_are_exact_for_random_tables() {
    let mut rng = Rng::new(0x1651);
    for density in [1u64, 2, 8, 30] {
        for _ in 0..8 {
            let t: [bool; 256] = std::array::from_fn(|_| rng.below(32) < density);
            let cubes = product_terms(&t);
            for x in 0..=255u8 {
                assert_eq!(eval(&cubes, x), t[usize::from(x)]);
            }
        }
    }
}

// ----------------------------------------------------------------- sabotage controls

#[test]
fn sabotage_flipped_decode_bit_is_caught() {
    // invert one decoded line: `we` is low where it should be high and the reverse
    let bad = build(|b, byte, go| {
        let mut d = decode(b, byte, go);
        d.we = b.not(d.we);
        d
    });
    assert_valid(&bad);
    let why = expect_mismatch(check(&bad), "a flipped decode bit");
    assert!(why.starts_with("output we:"), "{why}");
}

#[test]
fn sabotage_every_line_flipped_in_turn_is_caught() {
    for k in 0..15 {
        let bad = build(|b, byte, go| {
            let mut d = decode(b, byte, go);
            let s = [
                &mut d.h_mov,
                &mut d.h_add,
                &mut d.h_sub,
                &mut d.h_and,
                &mut d.h_or,
                &mut d.h_xor,
                &mut d.h_ldi,
                &mut d.h_unary,
                &mut d.h_rds,
                &mut d.we,
                &mut d.out,
                &mut d.cmp,
                &mut d.mset,
                &mut d.mnot,
                &mut d.end,
            ];
            let line = s.into_iter().nth(k).unwrap();
            *line = b.not(*line);
            d
        });
        expect_mismatch(check(&bad), &format!("line {k}"));
    }
}

#[test]
fn sabotage_ignoring_done_is_caught() {
    // `go` tied high: the gated lines no longer stop when the chip is frozen
    let bad = build(|b, byte, _go| {
        let one = b.konst(true);
        decode(b, byte, one)
    });
    let why = expect_mismatch(check(&bad), "ignoring done");
    assert!(why.starts_with("output we:"), "{why}");
}

#[test]
fn sabotage_a_reserved_byte_promoted_to_a_real_op_is_caught() {
    // 0xE6 (reserved, a NOP) is made to behave as MSET
    let bad = build(|b, byte, go| {
        let mut d = decode(b, byte, go);
        let lits: Vec<Sig> = (0..8)
            .map(|k| {
                if (0xE6u8 >> k) & 1 == 1 {
                    byte[k]
                } else {
                    b.not(byte[k])
                }
            })
            .collect();
        let hit = b.and_n(&lits);
        let hit_go = b.and(hit, go);
        d.mset = b.or(d.mset, hit_go);
        d
    });
    let why = expect_mismatch(check(&bad), "a promoted reserved byte");
    assert!(why.starts_with("output mset:"), "{why}");
}

#[test]
fn every_single_cell_mutation_is_caught() {
    let nl = decoder_nl();
    let (total, alive) = survivors(&nl, &check);
    println!(
        "ig1_decoder: swept {total} single-cell mutants, {} survived",
        alive.len()
    );
    assert!(total >= 30, "swept {total} mutants");
    assert!(alive.is_empty(), "decoder mutants that survived: {alive:?}");
}
