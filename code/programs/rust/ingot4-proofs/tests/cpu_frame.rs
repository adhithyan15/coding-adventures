//! The first-byte frame claims (`cpu_frame.rs`, VER18 7.6.6): the receipt, the tests of the test,
//! and the mutant that found the hole.
//!
//! The mutant is `c96/in0-const1` of the W = 8 CPU: the `phase` input of the gate that enables a
//! register write replaced by constant 1. No claim of `cpu.txt` fails on it (the boundary
//! refinement compares instruction boundaries only); the frame claim does.

use hnl_flat::FlatNetlist;
use hw_proof::labels::forbidden_word_in;
use hw_proof::{
    apply_mutant, mutants, prove, BvDomain, Claim, ClaimDetector, Counterexample, Detector,
    Failure, Full, Generated, Pred, Refinement, Report, SpecIo,
};
use ingot4_proofs::cpu::{self, CpuSpecs, Cpus};
use ingot4_proofs::cpu_frame::{
    check_bytes, frame_id, frame_inv_id, frame_reset_id, generate, refinement_under, FrameFault,
    FrameInv, FrameMachine, FrameSpecs, FrameWidth,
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
        &ingot4_proofs::cpu_frame::limits(),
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
            "the second byte steps the ISA from PC instead of PC - 1 (a phase-1 fault)",
            fw.machine.with_fault(FrameFault::StepsFromPc),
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
        let d = ClaimDetector::new(job.claim, ingot4_proofs::cpu_frame::limits());
        killed |= d.full(&mutant) == Full::Killed;
    }
    assert!(killed, "the frame claim must kill c96/in0-const1");
}

/// The phase-1 fault is a counterexample that is **in phase 1**: the claim is stated from any
/// phase, so a fault in the second byte's specification is found, not only one in the first's.
#[test]
fn a_phase_one_specification_fault_is_found_in_phase_one() {
    let (parts, fw) = (&specs().w8, &frame().w8);
    let m = fw.machine.with_fault(FrameFault::StepsFromPc);
    let (w, _) = with_machine(fw, &m);
    let r = ingot4_proofs::cpu_frame::refinement(parts, &w);
    let c = counterexample(run(&r));
    // The state of the counterexample has the phase flop set: the two-byte instruction's second
    // byte is what disagrees. (`c.s` is the premise state, flop order.)
    let phase = parts.layout.phase;
    assert!(c.s[phase], "{c:?}");
}

/// The weaker invariant (stack pointer only) does not pin `IR` when `phase = 1`: a state with
/// `phase = 1` and a one-byte opcode in `IR` is a state the ISA has no step for, and the claim
/// stated under it fails. The real invariant is what makes the claim true.
#[test]
fn the_weak_invariant_breaks_the_frame_claim() {
    /// Test only: the stack pointer is not 3, and nothing about `phase` or `IR`.
    struct WeakInv(FrameInv);
    impl Pred for WeakInv {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
            let p0 = d.bit(&io.state, self.0.ptr[0]);
            let p1 = d.bit(&io.state, self.0.ptr[1]);
            let both = d.and(&p1, &p0);
            d.not(&both)
        }
    }
    let (parts, fw) = (&specs().w8, &frame().w8);
    let weak = WeakInv(fw.inv);
    let r = refinement_under(parts, &fw.machine, &weak);
    let c = counterexample(run(&r));
    assert!(!c.groups.is_empty(), "{c:?}");
    // And the healthy one holds (the receipt above).
    let healthy = ingot4_proofs::cpu_frame::refinement(parts, fw);
    assert!(run(&healthy).is_ok());
}

/// The start-set witnesses name every specification class, the clock count and, through the
/// `second-byte` class, a start state with `phase = 1`.
#[test]
fn every_class_clock_and_the_phase_one_start_are_witnessed() {
    let (parts, fw) = (&specs().w8, &frame().w8);
    let r = ingot4_proofs::cpu_frame::refinement(parts, fw);
    let claim = Claim::refine(&frame_id(8), &r, &frame_inv_id(8), &frame_reset_id(8));
    let ws = hw_proof::start_set(&claim, &cpus().w8, &ingot4_proofs::cpu_frame::limits()).unwrap();
    let get = |n: &str| ws.iter().find(|(k, _)| k == n).map(|(_, v)| *v);
    for name in [
        "case-first-byte-two-byte",
        "case-first-byte-one-byte",
        "case-second-byte",
        "clock-1",
        "boundary",
        "inv",
        "premise",
    ] {
        assert_eq!(get(name), Some(true), "{name}: {ws:?}");
    }
}

/// The frame machine takes the instruction length from the ISA; the local table `is_two_byte`
/// (kept for the wrong-rule tests of the test and for nothing else) agrees with it on all 256
/// first bytes.
#[test]
fn the_local_length_table_agrees_with_the_isa_over_every_byte() {
    use hw_proof::{BvDomain, Concrete};
    use ingot4_isa::state::State;
    use ingot4_isa::Isa;
    use ingot4_proofs::cpu_spec::is_two_byte;
    let isa = Isa::new(8).unwrap();
    for b in 0u128..256 {
        let mut d = Concrete::new();
        let st = State::reset(&mut d, 8);
        let byte = d.constant(8, b);
        let (z8, z1) = (d.constant(8, 0), d.constant(1, 0));
        let step = isa.step_with(&mut d, &st, &byte, &z8, &z1, None).unwrap();
        let isa_two = !step.done_1[0] & 1;
        let local_two = is_two_byte(&mut d, LengthRule::Correct, &byte)[0] & 1;
        assert_eq!(isa_two, local_two, "byte {b:#04x}");
        let table = ingot4_proofs::cpu_frame::two_byte_table(8).unwrap();
        assert_eq!(
            u64::from((table[(b >> 6) as usize] >> (b & 63)) & 1 == 1),
            local_two,
            "the invariant's table, byte {b:#04x}"
        );
    }
}

#[test]
fn the_frame_rows_carry_the_wrapped_machine_label() {
    let refine_rows: Vec<&str> = COMMITTED
        .lines()
        .filter(|l| l.contains("/frame ") && l.starts_with("claim "))
        .collect();
    assert_eq!(refine_rows.len(), 2);
    for l in refine_rows {
        assert!(
            l.contains("a_machine_built_on_the_ISA_model"),
            "the frame row must not claim a refinement to the ISA model itself: {l}"
        );
        assert!(!l.contains("to_the_ISA_model"), "{l}");
    }
    // The invariant is `.../frame/inv`, not a stack-pointer id: it says more than that.
    assert!(!COMMITTED.contains("frame/inv/stack-ptr"));
    assert!(COMMITTED.contains("gate/ingot4/cpu-w8/frame/inv/base"));
}
