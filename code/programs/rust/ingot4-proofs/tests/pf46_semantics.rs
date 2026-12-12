//! The decoder's control lines, re-derived from what each instruction *does* (PF46 section
//! 4.2 and 4.3, the phase model of section 6.1 and PF46d section 4.1), without the mask/value
//! table of `src/decoder_spec.rs` and without the builder's gate network.
//!
//! The derivation is by mnemonic: first name the instruction a byte is, then say, from what
//! the instruction does, which lines it must raise:
//!
//! ```text
//!   writes ACC   LDM LD XCH ADD SUB IAC CMA TCS BBL CLB RAL RAR TCC
//!   writes CY    ADD SUB IAC CMC CLC TCS CLB RAL RAR TCC
//!   immediate    LDM BBL        swaps ACC with Rn   XCH      pops the stack   BBL
//!   halts        HLT            pushes              JMS      loads PC         JUN JMS (JCN if taken)
//!   two bytes    JCN FIM JUN JMS   (phase 0: only next_phase; the second byte completes it)
//! ```

mod common;
use common::*;

use hw_proof::{BvDomain, Concrete, Spec, SpecIo};
use ingot4_proofs::decoder_spec::{decoder_model, DecoderSpec};
use ingot4_proofs::Blocks;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mn {
    Nop,
    Hlt,
    Jcn,
    Fim,
    Jun,
    Jms,
    Add,
    Sub,
    Ld,
    Xch,
    Bbl,
    Ldm,
    Clb,
    Clc,
    Iac,
    Cmc,
    Cma,
    Ral,
    Rar,
    Tcc,
    Tcs,
}

/// Which instruction a byte is (PF46 4.2; everything else is a one-byte NOP, 4.3).
fn mnemonic(byte: u64) -> Mn {
    match (byte >> 4, byte & 15) {
        (0, 1) => Mn::Hlt,
        (1, _) => Mn::Jcn,
        (2, l) if l % 2 == 0 => Mn::Fim,
        (4, _) => Mn::Jun,
        (5, _) => Mn::Jms,
        (8, _) => Mn::Add,
        (9, _) => Mn::Sub,
        (10, _) => Mn::Ld,
        (11, _) => Mn::Xch,
        (12, _) => Mn::Bbl,
        (13, _) => Mn::Ldm,
        (15, 0) => Mn::Clb,
        (15, 1) => Mn::Clc,
        (15, 2) => Mn::Iac,
        (15, 3) => Mn::Cmc,
        (15, 4) => Mn::Cma,
        (15, 5) => Mn::Ral,
        (15, 6) => Mn::Rar,
        (15, 7) => Mn::Tcc,
        (15, 9) => Mn::Tcs,
        _ => Mn::Nop,
    }
}

/// The ALU operation an instruction asks for (the PF46 6.4 table; HOLD when it does no ALU work).
fn alu_op(m: Mn) -> u64 {
    match m {
        Mn::Ld | Mn::Xch | Mn::Ldm | Mn::Bbl => 1,
        Mn::Add => 2,
        Mn::Sub => 3,
        Mn::Iac => 4,
        Mn::Cma => 5,
        Mn::Clc => 6,
        Mn::Cmc => 7,
        Mn::Tcc => 8,
        Mn::Clb => 9,
        Mn::Ral => 10,
        Mn::Rar => 11,
        Mn::Tcs => 12,
        _ => 0,
    }
}

/// The expected outputs, packed like the decoder's ports (`alu_op` in bits 0 to 3, then
/// `b_imm acc_we cy_we xch_we fim_we push ret jump jcn halt next_phase`).
fn semantic_packed(p: u64) -> u64 {
    use Mn::*;
    let (byte, phase) = (p & 255, (p >> 8) & 1);
    let m = mnemonic(byte);
    let two_byte = matches!(m, Jcn | Fim | Jun | Jms);
    let b = |c: bool| u64::from(c);
    // One-byte instructions act in the clock that reads them (phase 0); two-byte instructions
    // take their first byte in phase 0 and complete in phase 1; nothing else happens.
    let acts_now = if two_byte { phase == 1 } else { phase == 0 };
    let a = |c: bool| acts_now && c;
    let ops = if acts_now { alu_op(m) } else { 0 };
    let lines = [
        a(matches!(m, Ldm | Bbl)), // b_imm
        a(matches!(
            m,
            Ldm | Ld | Xch | Add | Sub | Iac | Cma | Tcs | Bbl | Clb | Ral | Rar | Tcc
        )), // acc_we
        a(matches!(
            m,
            Add | Sub | Iac | Cmc | Clc | Tcs | Clb | Ral | Rar | Tcc
        )), // cy_we
        a(m == Xch),               // xch_we
        a(m == Fim),               // fim_we
        a(m == Jms),               // push
        a(m == Bbl),               // ret
        a(matches!(m, Jun | Jms)), // jump
        a(m == Jcn),               // jcn
        a(m == Hlt),               // halt
        two_byte && phase == 0,    // next_phase
    ];
    lines
        .iter()
        .enumerate()
        .fold(ops, |acc, (k, &v)| acc | (b(v) << (4 + k)))
}

#[test]
fn the_decoder_model_agrees_with_the_instruction_semantics_on_all_512_inputs() {
    for p in 0..512u64 {
        assert_eq!(
            decoder_packed(p),
            semantic_packed(p),
            "byte {:#04x} phase {}",
            p & 255,
            p >> 8
        );
        // The native form's raw array, unpacked, is the same thing.
        let o = decoder_model(p & 255, p >> 8);
        assert_eq!(o[0], semantic_packed(p) & 15);
    }
}

#[test]
fn the_decoder_specification_agrees_with_the_instruction_semantics_on_all_512_inputs() {
    let lanes = |v: u64, w: usize| -> Vec<u64> {
        (0..w)
            .map(|k| if (v >> k) & 1 == 1 { !0 } else { 0 })
            .collect()
    };
    for p in 0..512u64 {
        let io = SpecIo {
            inputs: vec![lanes(p & 255, 8), lanes(p >> 8, 1)],
            state: vec![],
        };
        let mut d = Concrete::new();
        let out = DecoderSpec.eval(&mut d, &io);
        assert!(d.fault().is_none());
        let got = out.outputs.iter().enumerate().fold(0u64, |acc, (k, v)| {
            let shift = if k == 0 { 0 } else { 3 + k };
            acc | (v
                .iter()
                .enumerate()
                .fold(0u64, |s, (j, w)| s | ((w & 1) << j))
                << shift)
        });
        assert_eq!(
            got,
            semantic_packed(p),
            "byte {:#04x} phase {}",
            p & 255,
            p >> 8
        );
    }
}

#[test]
fn the_decoder_netlist_agrees_with_the_instruction_semantics_on_all_512_inputs() {
    let b = Blocks::build().unwrap();
    let m = Model {
        n_in: 9,
        f: semantic_packed,
    };
    assert!(matches_model(&b.decoder, &m));
}

#[test]
fn the_derivation_itself_has_the_expected_shape() {
    // Guards against a derivation that is vacuous: 21 instructions (NOP included), and the
    // sets are not empty.
    let mut names: Vec<Mn> = (0..256u64).map(mnemonic).collect();
    names.sort_by_key(|m| *m as u8);
    names.dedup();
    assert_eq!(names.len(), 21);
    assert!(
        (0..512u64)
            .filter(|p| (semantic_packed(*p) >> 5) & 1 == 1)
            .count()
            > 100
    );
}
