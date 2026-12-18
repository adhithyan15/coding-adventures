//! The reusable sweep harness (`hw_proof::sweep`, ING05 2.8) against the Ingot-4 blocks:
//! "ALU: 0 survivors".
//!
//! `tests/engine.rs` already sweeps the whole catalogue of the ALU, the decoder and the JCN
//! condition, judging each verdict against an exhaustive evaluation of the mutant. This file runs
//! the **harness** on the same claims and holds it to the same ground truth, mutant by mutant:
//!
//! * the harness's mutants are the catalogue's mutants (same count: 514 for the ALU);
//! * a mutant is `Killed` exactly when the exhaustive evaluation says the mutant is wrong
//!   somewhere, and `Equivalent` exactly when it is right everywhere;
//! * so "0 survivors" is the old result, reached by the harness's own classification.
//!
//! The older per-block sabotage test of `ingot4-netlist` (`test_sabotage.rs`, a hand-written
//! check on the gate-netlist-format value) stays as it is: that crate does not depend on the
//! engine.

mod common;

use common::*;
use hnl_flat::FlatNetlist;
use hw_proof::mutate::{apply, catalogue};
use hw_proof::sweep::{sweep, Class, SweepConfig};
use hw_proof::Claim;
use ingot4_proofs::alu_spec::AluSpec;
use ingot4_proofs::decoder_spec::DecoderSpec;
use ingot4_proofs::jcn_spec::JcnSpec;
use ingot4_proofs::{alu_claim, decoder_claim, jcn_claim, Blocks};

fn blocks() -> Blocks {
    Blocks::build().expect("the blocks build")
}

static ALU_SPEC: AluSpec = AluSpec;
static DEC_SPEC: DecoderSpec = DecoderSpec;
static JCN_SPEC: JcnSpec = JcnSpec;

fn cfg() -> SweepConfig {
    SweepConfig {
        limits: hw_proof::Limits {
            enum_bits: 24,
            ..hw_proof::Limits::default()
        },
        ..SweepConfig::default()
    }
}

/// Sweep `net` with `claim`, and hold every classification to the exhaustive truth.
fn swept_and_judged(claim: &Claim<'_>, net: &FlatNetlist, m: &Model, at_least: usize) {
    let report = sweep(net, &[claim], &cfg()).expect("the sweep runs");
    for l in report.lines() {
        println!("{l}");
    }
    let mutations = catalogue(net, usize::MAX);
    assert_eq!(
        report.mutants.len(),
        mutations.len(),
        "the catalogue, whole"
    );
    assert!(
        report.mutants.len() >= at_least,
        "swept {}",
        report.mutants.len()
    );
    for (r, mu) in report.mutants.iter().zip(&mutations) {
        assert_eq!(&r.mutation, mu);
        let mutant = apply(net, mu).expect("an edit");
        let right_everywhere = matches_model(&mutant, m);
        match &r.class {
            Class::Killed { .. } => assert!(!right_everywhere, "{mu:?}: killed, but it is right"),
            Class::Equivalent { .. } => {
                assert!(
                    right_everywhere,
                    "{mu:?}: equivalent, but it is wrong somewhere"
                )
            }
            Class::Survivor { reason } => panic!("{mu:?}: survivor: {reason}"),
        }
    }
    let all = report.score("all");
    assert_eq!(all.survivors, 0);
    assert_eq!(all.killed + all.equivalent, all.total);
    assert!(report.passes());
}

#[test]
fn alu_zero_survivors_by_the_harness() {
    let b = blocks();
    let report = sweep(&b.alu, &[&alu_claim(&ALU_SPEC)], &cfg()).unwrap();
    // The full sweep of tests/engine.rs found 514 ALU candidates, none equivalent.
    assert_eq!(report.mutants.len(), 514);
    let all = report.score("all");
    assert_eq!((all.killed, all.equivalent, all.survivors), (514, 0, 0));
    assert_eq!(all.per_mille(), Some(1000));
    swept_and_judged(&alu_claim(&ALU_SPEC), &b.alu, &ALU, 500);
}

#[test]
fn decoder_zero_survivors_by_the_harness() {
    let b = blocks();
    swept_and_judged(&decoder_claim(&DEC_SPEC), &b.decoder, &DECODER, 350);
}

#[test]
fn jcn_zero_survivors_by_the_harness() {
    let b = blocks();
    swept_and_judged(&jcn_claim(&JCN_SPEC), &b.jcn, &JCN, 20);
}
