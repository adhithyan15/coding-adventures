//! Decoder: all 256 bytes in both phases, expected values derived from the
//! `intel4004-gatelevel` decoder, narrowed to the 21-opcode Ingot-4 subset.
//!
//! Where the oracle and PF46 differ on purpose, PF46 wins and the test models
//! it explicitly (see `CLASSES` and the README's "oracle disagreements").

mod common;

use common::blocks::*;
use common::oracle::alu_instruction;
use common::*;
use hnl_builder::datapath::is_zero;
use hnl_builder::NetlistBuilder;
use ingot4_netlist::{alu_op, jcn_taken, jcn_taken_module};
use intel4004_gatelevel::decoder::decode as oracle_decode;
use intel4004_gatelevel::Intel4004GateLevel;

#[test]
fn all_256_bytes_in_both_phases() {
    for f in FORMS {
        let nl = decoder_nl(f);
        assert_valid(&nl);
        decoder_check(&nl).unwrap_or_else(|e| panic!("{f:?}: {e}"));
    }
}

#[test]
fn there_are_exactly_21_opcodes() {
    let mut names: Vec<&str> = (0..=255u8)
        .filter_map(|b| match classify(b) {
            Class::Opcode(n) => Some(n),
            _ => None,
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 21, "{names:?}");
    for n in [
        "LDM", "LD", "XCH", "ADD", "SUB", "IAC", "CMA", "CLC", "CMC", "TCC", "FIM", "JCN", "JUN",
        "JMS", "BBL", "HLT", "CLB", "RAL", "RAR", "NOP", "TCS",
    ] {
        assert!(names.contains(&n), "missing {n}");
    }
}

#[test]
fn two_byte_opcodes_agree_with_the_oracle_length_flag() {
    for byte in 0..=255u8 {
        if let Class::Opcode(n) = classify(byte) {
            let oracle_two = oracle_decode(byte, None).is_two_byte == 1;
            let ours = matches!(n, "JCN" | "FIM" | "JUN" | "JMS");
            assert_eq!(oracle_two, ours, "{byte:#04x} {n}");
        }
    }
}

/// OBSERVED disagreement: the oracle treats ISZ (0x7_) as a two-byte
/// instruction; PF46 leaves it out of v1, so it is a ONE-byte NOP here.
#[test]
fn observed_isz_is_two_bytes_in_the_oracle_but_a_one_byte_nop_here() {
    for byte in 0x70..=0x7Fu8 {
        assert_eq!(oracle_decode(byte, None).is_two_byte, 1);
        assert_eq!(classify(byte), Class::OutOfSubset);
        assert_eq!(expected(byte, false), Exp::default());
        assert!(!expected(byte, false).next_phase);
    }
    decoder_check(&decoder_nl(Form::Inline)).unwrap();
}

/// OBSERVED disagreement: bytes the oracle rejects with `UnknownOpcode`
/// (0x02..=0x0F, 0xFE, 0xFF) are NOPs in PF46.
#[test]
fn observed_oracle_rejected_bytes_are_nops_here() {
    let mut cpu = Intel4004GateLevel::new();
    for byte in (0x02..=0x0Fu8).chain([0xFE, 0xFF]) {
        cpu.load_program(&[byte]).unwrap();
        assert!(cpu.step().is_err(), "oracle accepted {byte:#04x}");
        assert_eq!(classify(byte), Class::OracleRejects);
        assert_eq!(expected(byte, false), Exp::default());
    }
}

/// How many bytes fall into each class (documented in the README).
#[test]
fn class_census() {
    let mut oop = 0;
    let mut rej = 0;
    let mut ops = 0;
    for byte in 0..=255u8 {
        match classify(byte) {
            Class::Opcode(_) => ops += 1,
            Class::OutOfSubset => oop += 1,
            Class::OracleRejects => rej += 1,
        }
    }
    assert_eq!((ops, oop, rej), (163, 77, 16));
}

#[test]
fn every_alu_op_has_a_decodable_instruction() {
    // Link the decoder to the ALU oracle table: the instruction that exercises
    // ALU op k decodes (phase 0) to alu_op == k.
    for k in alu_op::PASS_B..alu_op::COUNT {
        let byte = alu_instruction(k).unwrap();
        assert_eq!(expected(byte, false).alu_op, k, "op {k} byte {byte:#04x}");
    }
}

// ----------------------------------------------------------------- JCN

#[test]
fn jcn_condition_matches_the_oracle_cpu() {
    let mut b = NetlistBuilder::new("top");
    let cond = b.input("cond", 4);
    let acc = b.input("acc", 4);
    let cy = b.input_bit("cy");
    let test = b.input_bit("test");
    let z = is_zero(&mut b, &acc);
    let t = jcn_taken(&mut b, &cond, z, cy, test);
    b.output_sig("taken", t);
    let nl = b.finish().unwrap();
    assert_valid(&nl);
    assert_eq!(count_kind(&nl, "XOR2"), 1);
    assert_eq!(cell_count(&nl), 5 + 1, "5 jcn cells + one NOR4 for is_zero");

    // Oracle: run `JCN cond, 0x42` from pc 0 on the gate-level CPU (TEST pin is
    // hard-wired to 0 there, so the oracle check covers test = 0).
    let mut cpu = Intel4004GateLevel::new();
    let base = cpu.snapshot();
    let mut oracle = std::collections::HashMap::new();
    for c in 0..16u8 {
        for a in [0u8, 1, 8, 15] {
            for carry in [false, true] {
                let mut s = base.clone();
                s.rom[0] = 0x10 | c;
                s.rom[1] = 0x42;
                s.accumulator = a;
                s.carry = carry;
                s.pc = 0;
                cpu.restore(&s).unwrap();
                cpu.step().unwrap();
                let taken = cpu.pc() == 0x42;
                assert!(taken || cpu.pc() == 2);
                oracle.insert((c, a, carry), taken);
            }
        }
    }
    // The spec formula (PF46 4.2): OR of the selected tests, XOR C3.
    let spec = |c: u8, a: u8, carry: bool, test: bool| {
        let sel =
            ((c >> 2) & 1 == 1 && a == 0) || ((c >> 1) & 1 == 1 && carry) || (c & 1 == 1 && test);
        sel ^ ((c >> 3) & 1 == 1)
    };
    // The oracle's TEST pin is hard-wired to 0, so it speaks for test = 0.
    for (&(c, a, carry), &taken) in &oracle {
        assert_eq!(
            spec(c, a, carry, false),
            taken,
            "cond {c:#x} acc {a} cy {carry}"
        );
    }
    comb_check(
        &nl,
        &[("cond", 4), ("acc", 4), ("cy", 1), ("test", 1)],
        &[("taken", 1)],
        Vectors::Exhaustive,
        &|v| {
            vec![u64::from(spec(
                v[0] as u8,
                v[1] as u8,
                v[2] == 1,
                v[3] == 1,
            ))]
        },
    )
    .unwrap();
}

#[test]
fn jcn_module_defines_once() {
    let mut b = NetlistBuilder::new("top");
    let n1 = jcn_taken_module(&mut b);
    let n2 = jcn_taken_module(&mut b);
    assert_eq!(n1, n2);
}
