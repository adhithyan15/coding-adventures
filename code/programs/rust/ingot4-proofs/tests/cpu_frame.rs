//! The first-byte frame claims (`cpu_frame.rs`, VER18 7.6.6): the receipt, the tests of the test,
//! and the mutant that found the hole.
//!
//! The mutant is `c96/in0-const1` of the W = 8 CPU: the `phase` input of the gate that enables a
//! register write replaced by constant 1. No claim of `cpu.txt` fails on it (the boundary
//! refinement compares instruction boundaries only); the frame claim does.

use hnl_flat::FlatNetlist;
use hw_proof::labels::forbidden_word_in;
use hw_proof::{
    apply_mutant, mutants, prove, Claim, ClaimDetector, Counterexample, Detector, Failure, Full,
    Generated, Refinement, Report,
};
use ingot4_proofs::cpu::{self, CpuSpecs, Cpus};
use ingot4_proofs::cpu_frame::{
    check_bytes, frame_id, frame_inv_id, frame_reset_id, generate, FrameFault, FrameMachine,
    FrameSpecs, FrameWidth,
};
use ingot4_proofs::cpu_spec::LengthRule;
use std::sync::OnceLock;

fn cpus() -> &'static Cpus {
    static C: OnceLock<Cpus> = OnceLock::new();
    C.get_or_init(|| Cpus::build().expect("the CPU netlists build"))
}

fn specs() -> &'static CpuSpecs {
    static S: OnceLock<CpuSpecs> = OnceLock::new();
    S.get_or_init(|| CpuSpecs::new(cpus()).expect("the layouts resolve"))
}

fn frame() -> &'static FrameSpecs {
    static F: OnceLock<FrameSpecs> = OnceLock::new();
    F.get_or_init(|| FrameSpecs::new([&specs().w8, &specs().w12]).expect("the frame specs build"))
}

fn generated() -> &'static Generated {
    static G: OnceLock<Generated> = OnceLock::new();
    G.get_or_init(|| {
        generate(cpus(), [&specs().w8, &specs().w12], frame()).expect("the frame claims hold")
    })
}

const COMMITTED: &str = include_str!("../receipts/cpu-frame.txt");

fn run(r: &Refinement<'_>) -> Result<Report, Failure> {
    prove(
        &Claim::refine(&frame_id(8), r, &frame_inv_id(8), &frame_reset_id(8)),
        &cpus().w8,
        &cpu::limits(),
    )
}

fn counterexample(r: Result<Report, Failure>) -> Counterexample {
    match r {
        Err(Failure::Counterexample(c)) => *c,
        other => panic!("expected a counterexample, got {other:?}"),
    }
}

/// The refinement of a width-8 frame claim over another machine.
fn with_machine<'a>(fw: &'a FrameWidth, m: &'a FrameMachine) -> (FrameWidth, &'a FrameMachine) {
    (
        FrameWidth {
            machine: *m,
            inv: fw.inv,
        },
        m,
    )
}

#[test]
fn the_receipt_is_the_committed_one_and_every_row_is_checked() {
    assert_eq!(
        generated().text,
        COMMITTED,
        "run `ingot4-proofs gen-cpu-frame`"
    );
    let rows: Vec<&str> = COMMITTED
        .lines()
        .filter(|l| l.starts_with("claim "))
        .collect();
    // Per width: the invariant's two rows, the second-form reset and the refinement.
    assert_eq!(rows.len(), 8);
    for w in [8, 12] {
        for id in [
            format!("{}/base", frame_inv_id(w)),
            format!("{}/step", frame_inv_id(w)),
            frame_reset_id(w),
            frame_id(w),
        ] {
            let l = rows
                .iter()
                .find(|l| l.starts_with(&format!("claim {id} ")))
                .unwrap_or_else(|| panic!("no row {id}"));
            assert!(
                l.contains(" verdict unsat ") && l.contains(" control sat "),
                "{l}"
            );
        }
    }
    assert_eq!(forbidden_word_in(COMMITTED), None);
    // The committed bytes are what `check` regenerates.
    check_bytes(
        cpus(),
        [&specs().w8, &specs().w12],
        frame(),
        COMMITTED.as_bytes(),
    )
    .expect("check is current");
    let e = check_bytes(
        cpus(),
        [&specs().w8, &specs().w12],
        frame(),
        COMMITTED.replacen("conflicts", "conflicts_", 1).as_bytes(),
    );
    assert!(e.is_err());
    let e = check_bytes(cpus(), [&specs().w8, &specs().w12], frame(), &[0xff, 0xfe]);
    assert!(e.is_err(), "a receipt that is not UTF-8 is refused");
}

#[test]
fn a_wrong_frame_or_length_rule_is_a_counterexample() {
    let (parts, fw) = (&specs().w8, &frame().w8);
    for (what, m) in [
        (
            "the first byte clears ACC",
            fw.machine.with_fault(FrameFault::ClobbersAcc),
        ),
        (
            "the first byte keeps the PC",
            fw.machine.with_fault(FrameFault::KeepsPc),
        ),
        (
            "JUN is a one-byte instruction",
            fw.machine.with_length_rule(LengthRule::JunIsOneByte),
        ),
        (
            "SRC is a two-byte instruction",
            fw.machine.with_length_rule(LengthRule::SrcIsTwoBytes),
        ),
        (
            "every byte is a one-byte instruction",
            fw.machine.with_length_rule(LengthRule::AlwaysOne),
        ),
    ] {
        let (w, m) = with_machine(fw, &m);
        let r = ingot4_proofs::cpu_frame::refinement(parts, &w);
        let _ = m;
        let c = counterexample(run(&r));
        assert!(!c.groups.is_empty(), "{what}: {c:?}");
    }
}

#[test]
fn the_mutant_that_found_the_hole_survives_the_boundary_refinement_and_dies_on_the_frame() {
    let net = &cpus().w8;
    let m = mutants(net)
        .into_iter()
        .find(|m| m.id == "c96/in0-const1")
        .expect("the mutant exists");
    let mutant: FlatNetlist = apply_mutant(net, &m).expect("it applies");
    let (parts, cs, fs) = (&specs().w8, specs(), frame());
    // The claims of `cpu.txt`: none of them sees it.
    let refs = cs.refinements();
    for job in cpu::jobs_at(8, net, (&cpus().dbg8, &cs.dbg8), parts, &refs[0]) {
        if std::ptr::eq(job.net, net) {
            let id = job.claim.id().to_string();
            let d = ClaimDetector::new(job.claim, cpu::limits());
            assert_eq!(d.full(&mutant), Full::Holds, "{id} must not see the mutant");
        }
    }
    // The frame claim does.
    let frefs = fs.refinements([&cs.w8, &cs.w12]);
    let mut killed = false;
    for job in ingot4_proofs::cpu_frame::jobs_at(8, net, &fs.w8, &frefs[0]) {
        let d = ClaimDetector::new(job.claim, cpu::limits());
        killed |= d.full(&mutant) == Full::Killed;
    }
    assert!(killed, "the frame claim must kill c96/in0-const1");
}
