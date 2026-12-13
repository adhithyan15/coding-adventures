//! The whole-CPU refinement claims (VER18 5.6, 12.4): the receipt, and the tests of the test.
//!
//! The first half says what the receipt holds; the second half breaks the claim in every way the
//! task lists, one at a time, and requires the engine to notice:
//!
//! ```text
//!   a wrong abstraction rotation          ->  SAT, (c) abs field stack*
//!   a mis-wired gate in the netlist       ->  SAT (or the mutant is shown equivalent)
//!   a wrong length(b1)                    ->  SAT, (b) / (b') / (c)
//!   a step_A that differs on one opcode   ->  SAT, (c) abs field ...
//!   a wrong Init_A, a wrong machine       ->  refused by the citation closure (HW10)
//! ```

use hnl_flat::FlatNetlist;
use hw_proof::labels::forbidden_word_in;
use hw_proof::mutate::{apply, catalogue_in, cone_of_flops_and};
use hw_proof::{
    closure, prove, rung_of, rungs, Claim, Code, Counterexample, Failure, Generated, Job, Mutation,
    Report, Row, RowKind, Rung,
};
use ingot4_isa::Defect;
use ingot4_proofs::cpu::{
    check_bytes, cpu_id, generate, inv_id, jobs, limits, refine_id, reset_all_id, reset_id,
    CpuSpecs, Cpus, CHIP,
};
use ingot4_proofs::cpu_dbg::dbg_id;
use ingot4_proofs::cpu_spec::{InitRule, LengthRule, CPU_RST, ORACLE_FROM_KIT};
use std::sync::OnceLock;

fn cpus() -> &'static Cpus {
    static C: OnceLock<Cpus> = OnceLock::new();
    C.get_or_init(|| Cpus::build().expect("the CPU netlists build"))
}

fn specs() -> &'static CpuSpecs {
    static S: OnceLock<CpuSpecs> = OnceLock::new();
    S.get_or_init(|| CpuSpecs::new(cpus()).expect("the layouts resolve"))
}

/// The receipt, generated once: every row, every certificate checked, every control replayed.
fn generated() -> &'static Generated {
    static G: OnceLock<Generated> = OnceLock::new();
    G.get_or_init(|| generate(cpus(), specs()).expect("the CPU claims hold"))
}

fn committed() -> &'static str {
    include_str!("../receipts/cpu.txt")
}

/// A claim of this receipt, run alone (its own gates; the citations are `gen`'s business).
fn run(w: usize, net: &FlatNetlist, r: &hw_proof::Refinement<'_>) -> Result<Report, Failure> {
    prove(
        &Claim::refine(&refine_id(w), r, &inv_id(w), &reset_id(w)),
        net,
        &limits(),
    )
}

fn counterexample(r: Result<Report, Failure>) -> Counterexample {
    match r {
        Err(Failure::Counterexample(c)) => *c,
        other => panic!("expected a counterexample, got {other:?}"),
    }
}

fn at(
    w: usize,
) -> (
    &'static FlatNetlist,
    &'static ingot4_proofs::cpu_spec::CpuParts,
) {
    match w {
        8 => (&cpus().w8, &specs().w8),
        _ => (&cpus().w12, &specs().w12),
    }
}

// ------------------------------------------------------------------ the receipt --

#[test]
fn the_receipt_is_five_claims_a_width_every_row_unsat_and_checked() {
    let g = generated();
    let ids: Vec<&str> = g.rows.iter().map(|r| r.id.as_str()).collect();
    let mut want: Vec<String> = Vec::new();
    for w in [8, 12] {
        want.push(format!("{}/base", inv_id(w)));
        want.push(format!("{}/step", inv_id(w)));
        want.push(reset_id(w));
        want.push(refine_id(w));
        want.push(reset_all_id(w));
        want.push(format!("{}/miter", dbg_id(w)));
    }
    assert_eq!(ids, want);
    let ladder = rungs(&g.rows);
    for (row, rung) in g.rows.iter().zip(&ladder) {
        assert_eq!(*rung, Rung::Checked, "{}", row.id);
        let line = row.render().unwrap();
        // Rows are `checked`: no row carries a word the engine forbids (VER18 8.6).
        assert_eq!(forbidden_word_in(&line), None, "{line}");
        assert!(line.contains(" verdict unsat "), "{line}");
        assert!(line.contains(" control sat"), "{line}");
        // A claim with a premise (a boundary, an invariant, `Rst`) shows it satisfiable; the
        // dbg comb claim has none.
        let premise = !row.id.ends_with("/dbg/miter");
        assert_eq!(row.witness, premise, "{}: premise witness", row.id);
        if let Some((k, n)) = row.conj_controls {
            assert_eq!(k, n, "{}", row.id);
        }
    }
    // The rung of the refinement read alone is `tested`: it cites, and `rungs` is what resolves
    // the citations (engine behaviour, VER18 8.8).
    let refine = g.rows.iter().find(|r| r.id == refine_id(8)).unwrap();
    assert_eq!(rung_of(refine), Rung::Tested);
}

#[test]
fn the_refine_rows_say_what_they_cover_and_cite_what_they_rest_on() {
    let g = generated();
    for w in [8usize, 12] {
        let row: &Row = g.rows.iter().find(|r| r.id == refine_id(w)).unwrap();
        assert_eq!(row.kind, Some(RowKind::Refine));
        assert_eq!(row.k, Some(2));
        assert_eq!(row.module, format!("ingot4_top_w{w}"));
        assert_eq!(row.inv.as_deref(), Some(inv_id(w).as_str()));
        assert_eq!(row.reset.as_deref(), Some(reset_id(w).as_str()));
        // Basis for `gate.isa-equivalence`: the fetch address is observed.
        // and the ROM byte is the data input, and `rst` is the only reset input.
        assert!(
            row.supports_isa_equivalence(&["rom_addr"], &["rom_data"], &["rst"]),
            "w{w}"
        );
        assert!(
            !row.supports_isa_equivalence(&["not_a_port"], &["rom_data"], &["rst"]),
            "w{w}"
        );
        // Another data input, or a reset set that is not exactly `rst`, is no basis.
        assert!(
            !row.supports_isa_equivalence(&["rom_addr"], &["test"], &["rst"]),
            "w{w}"
        );
        assert!(
            !row.supports_isa_equivalence(&["rom_addr"], &["rom_data"], &["rst", "test"]),
            "w{w}"
        );
        assert!(
            !row.supports_isa_equivalence(&["rom_addr"], &["rom_data"], &["test"]),
            "w{w}"
        );
        let iface = row.iface.as_deref().unwrap();
        for part in [
            "memory=rom_addr",
            "optional=cy+halted+phase",
            "ignored=dbg",
            "data=rom_data",
            "reset=rst",
            ",bonly=phase0:",
        ] {
            assert!(iface.contains(part), "{iface}");
        }
        assert_eq!(row.cites.len(), 3, "{:?}", row.cites);
        // 4 observed ports + 24 abs fields + (a) + (b' ) + Boundary + Inv, all with controls.
        assert!(row.conj_controls.unwrap().0 >= 28);
        // The size of the miter: 2 clocks of the CPU, the ISA step and the cones.
        let ands = row.ands.unwrap();
        assert!(
            (3_000..8_192).contains(&ands),
            "w{w}: {ands} ANDs outside the budget limit"
        );
        let second: &Row = g.rows.iter().find(|r| r.id == reset_id(w)).unwrap();
        assert_eq!(second.kind, Some(RowKind::ResetSecondForm));
        assert!(!second.supports_isa_equivalence(&["rom_addr"], &["rom_data"], &["rst"]));
        // The same edges: the second form and the refinement agree on every shared digest.
        for key in [
            "boundary=",
            "bonly=",
            "abs=",
            "init=",
            "mach=",
            "rst=",
            "inv=",
        ] {
            let pick = |r: &Row| {
                let i = r.iface.as_deref().unwrap();
                let s = i.find(key).unwrap() + key.len();
                i[s..].split(',').next().unwrap().to_string()
            };
            assert_eq!(pick(row), pick(second), "{key} at w{w}");
        }
    }
    // Both widths hold two different claims: different netlists, different digests.
    let a = g.rows.iter().find(|r| r.id == refine_id(8)).unwrap();
    let b = g.rows.iter().find(|r| r.id == refine_id(12)).unwrap();
    assert_ne!(a.netlist, b.netlist);
    assert_ne!(a.abs, b.abs);
}

#[test]
fn the_committed_receipt_is_what_gen_prints_and_check_accepts_it() {
    assert_eq!(generated().text, committed());
    check_bytes(cpus(), specs(), committed().as_bytes())
        .expect("check accepts the committed bytes");
    assert_eq!(CHIP, "ingot4");
    assert_eq!(cpu_id(8), "gate/ingot4/cpu-w8");
    // The block receipt is untouched by this one: its header still says the route budget.
    let blocks = include_str!("../receipts/blocks.txt");
    assert!(blocks.starts_with("hw-proof 1\nchip ingot4\nbudget route "));
    assert!(committed().starts_with("hw-proof 1\nchip ingot4\nbudget reduced "));
}

#[test]
fn the_budgets_are_the_measured_need_not_the_route_ceilings() {
    let l = limits();
    let route = hw_proof::Limits::ROUTE;
    l.validate().unwrap();
    assert!(l.max_conflicts < route.max_conflicts);
    assert!(l.max_check_work < route.max_check_work);
    assert!(l.max_refine_ands < route.max_refine_ands);
    assert!(l.max_refine_solves < route.max_refine_solves);
    // Each must be above what the real claims used (they ran), and not by much.
    let g = generated();
    for row in g.rows.iter().filter(|r| r.kind == Some(RowKind::Refine)) {
        assert!(
            row.ands.unwrap() * 4 > l.max_refine_ands * 3 / 2 / 2,
            "{}",
            row.id
        );
    }
    for r in &g.reports {
        let ev = &r.uncommitted.evidence;
        assert!(
            ev.conflicts * 2 <= l.max_conflicts,
            "{} conflicts",
            ev.conflicts
        );
        assert!(
            ev.check_work * 2 <= l.max_check_work,
            "{} work",
            ev.check_work
        );
    }
}

#[test]
fn the_closure_is_one_group_the_claims_are_emitted_together_or_not_at_all() {
    let s = specs();
    let refs = s.refinements();
    let all = jobs(cpus(), s, &refs);
    assert_eq!(all.len(), 10);
    let c = closure(CHIP, &limits(), &all).expect("the closure holds");
    assert!(c.refused.is_empty(), "{:?}", c.refused);
    assert_eq!(c.emitted.len(), 12);
    // Leave out the invariant of W = 8: the W = 8 refinement cites a claim that is not in the
    // job list, so it emits nothing and says why; the W = 12 claims are unaffected.
    let missing: Vec<Job<'_>> = jobs(cpus(), s, &refs)
        .into_iter()
        .filter(|j| j.claim.id() != inv_id(8))
        .collect();
    assert_eq!(missing.len(), 9);
    let c = closure(CHIP, &limits(), &missing).expect("a job list that is well-formed");
    let refused: Vec<&str> = c.refused.iter().map(|r| r.claim.as_str()).collect();
    assert_eq!(refused, [refine_id(8)]);
    assert!(c
        .emitted
        .iter()
        .all(|r| !r.id.starts_with("gate/ingot4/cpu-w8/refine")));
    // `gen` makes no partial receipt of it.
    let e = hw_proof::gen(CHIP, &limits(), &missing).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    // Leave out the second-form reset of W = 12.
    let no_reset: Vec<Job<'_>> = jobs(cpus(), s, &refs)
        .into_iter()
        .filter(|j| j.claim.id() != reset_id(12))
        .collect();
    let e = hw_proof::gen(CHIP, &limits(), &no_reset).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
}

// ----------------------------------------------------------------- the rotation --

#[test]
fn a_wrong_abstraction_rotation_is_sat_at_a_stack_slot_or_the_pc() {
    for w in [8usize, 12] {
        let (net, parts) = at(w);
        // The identity numbering (the kit's own, not the oracle's), and two other wrong ones.
        for rot in [[0usize, 1, 2], [2, 0, 1], [1, 0, 2]] {
            let r = parts.refinement_with(&parts.machine, rot);
            let c = counterexample(run(w, net, &r));
            assert!(
                c.groups.iter().any(|g| g.starts_with("(c) abs field")),
                "w{w} {rot:?}: {:?}",
                c.groups
            );
        }
        // A map that is not a permutation (one kit entry feeds two slots, another feeds none)
        // is not even a map of this machine: refused structurally, before any solver runs.
        let r = parts.refinement_with(&parts.machine, [1, 2, 1]);
        match run(w, net, &r) {
            Err(Failure::Finding { code, message }) => {
                assert_eq!(code, Code::Hw10);
                assert!(message.contains("exactly one role"), "{message}");
            }
            other => panic!("expected HW10, got {other:?}"),
        }
        // The right one is the control of this test: it holds.
        let r = parts.refinement_with(&parts.machine, ORACLE_FROM_KIT);
        run(w, net, &r).expect("the oracle's rotation holds");
    }
}

// --------------------------------------------------------------------- length(b1) --

#[test]
fn a_wrong_length_of_the_first_byte_is_found_as_a_mid_state_or_a_wrong_pc() {
    for w in [8usize, 12] {
        let (net, parts) = at(w);
        let want: [(LengthRule, &str); 3] = [
            // JUN taken for one byte: the netlist is mid-instruction where the model says done.
            (LengthRule::JunIsOneByte, "(b) Boundary conjunct phase0"),
            // SRC taken for two bytes: the netlist is already on a boundary after clock 1.
            (LengthRule::SrcIsTwoBytes, "(b') a mid state"),
            (LengthRule::AlwaysOne, "(b) Boundary conjunct phase0"),
        ];
        for (rule, group) in want {
            let m = parts.machine.with_length_rule(rule);
            let r = parts.refinement_with(&m, ORACLE_FROM_KIT);
            let c = counterexample(run(w, net, &r));
            assert!(
                c.groups.iter().any(|g| g.starts_with(group)),
                "w{w} {rule:?}: {:?}",
                c.groups
            );
        }
    }
}

// ---------------------------------------------------------------- step_A, one opcode --

/// The two rules that cannot be seen at W = 8: the page of a JCN and the high nibble of a jump
/// target both lie above bit 7, which a 8-bit PC does not have.
const INVISIBLE_AT_8: [Defect; 2] = [Defect::JcnPageOfCurrent, Defect::JumpDropsHighNibble];

#[test]
fn a_step_model_that_differs_on_one_rule_is_sat_for_every_rule_at_w12() {
    let (net, parts) = at(12);
    for d in Defect::ALL {
        let m = parts.machine.with_defect(d);
        let r = parts.refinement_with(&m, ORACLE_FROM_KIT);
        let c = counterexample(run(12, net, &r));
        assert!(
            c.groups.iter().all(|g| g.starts_with("(c) abs field")),
            "{d:?}: {:?}",
            c.groups
        );
    }
}

#[test]
fn at_w8_every_rule_but_the_two_above_bit_7_is_sat_and_those_two_are_shown_harmless() {
    let (net, parts) = at(8);
    for d in Defect::ALL {
        let m = parts.machine.with_defect(d);
        let r = parts.refinement_with(&m, ORACLE_FROM_KIT);
        let res = run(8, net, &r);
        if INVISIBLE_AT_8.contains(&d) {
            // The mutant specification is equivalent at W = 8: the refinement still holds.
            res.unwrap_or_else(|e| panic!("{d:?} is invisible at W = 8: {e}"));
        } else {
            counterexample(res);
        }
    }
}

// ---------------------------------------------------------------- the netlist, mutated --

/// The cells (and flops) the refinement compares: the cone of the next state of every flop and
/// of the observed ports. A cell outside it only feeds `dbg`, which is not compared.
fn cone_of_bad(net: &FlatNetlist) -> (Vec<bool>, Vec<bool>) {
    let all = vec![true; net.flops.len()];
    let observed: Vec<u32> = net
        .outputs
        .iter()
        .filter(|p| ["rom_addr", "cy", "halted"].contains(&p.name.as_str()))
        .flat_map(|p| p.bits.iter().copied())
        .collect();
    cone_of_flops_and(net, &all, &observed)
}

/// The gate edits of the catalogue in the cone of `Bad`, in catalogue order.
fn cell_edits(net: &FlatNetlist) -> Vec<Mutation> {
    let (cells, flops) = cone_of_bad(net);
    catalogue_in(net, &cells, &flops, 100_000)
        .into_iter()
        .filter(|m| !matches!(m, Mutation::FlopSibling { .. }))
        .collect()
}

/// Run the refinement against the netlist with each mutation of `edits`: how many were caught
/// (SAT) and which survived (the refinement still holds: shown equivalent, with a certificate).
fn sweep(w: usize, edits: &[&Mutation]) -> (usize, Vec<usize>) {
    let (net, parts) = at(w);
    let r = parts.refinement();
    let mut caught = 0;
    let mut survived = Vec::new();
    for (i, m) in edits.iter().enumerate() {
        let mutant = apply(net, m).expect("the edit applies");
        match run(w, &mutant, &r) {
            Err(Failure::Counterexample(c)) => {
                assert!(!c.groups.is_empty());
                caught += 1;
            }
            Ok(_) => survived.push(i),
            Err(e) => panic!("edit {i} {m:?}: {e}"),
        }
    }
    (caught, survived)
}

#[test]
fn a_sample_of_gate_edits_in_the_cone_is_caught_or_shown_equivalent() {
    // Every 31st edit of the cone's catalogue: a mis-wired ALU gate, a decoder line, a mux, the
    // stack, the register file. The full sweep is `every_gate_edit_...` (release, slow).
    let (net, _) = at(8);
    let all = cell_edits(net);
    assert!(all.len() > 2_000, "{}", all.len());
    let sample: Vec<&Mutation> = all.iter().step_by(31).collect();
    let (caught, survived) = sweep(8, &sample);
    assert!(
        caught >= sample.len() * 9 / 10,
        "caught {caught} of {}",
        sample.len()
    );
    assert!(caught + survived.len() == sample.len());
}

#[test]
fn the_first_mutant_of_every_claim_is_caught_the_receipts_own_control() {
    // The control of the refine row is a gate edit of this very netlist (`control-index 0`):
    // the receipt says so and the edit is the first candidate of the catalogue.
    let g = generated();
    for w in [8usize, 12] {
        let row = g.rows.iter().find(|r| r.id == refine_id(w)).unwrap();
        assert_eq!(row.control_index, Some(0));
        let (net, _) = at(w);
        let first = cell_edits(net)[0].clone();
        let (caught, survived) = sweep(w, &[&first]);
        assert_eq!((caught, survived.len()), (1, 0), "w{w}");
    }
}

// ---------------------------------------------------------- the closure's own refusals --

#[test]
fn a_second_form_of_another_machine_or_another_init_is_refused_by_the_closure() {
    let s = specs();
    let net = &cpus().w8;
    let parts = &s.w8;
    let good = parts.refinement();
    // `mach=`: the second form built from a machine whose step differs.
    let other = parts.machine.with_defect(Defect::CmaNoop);
    let bad_mach = parts.refinement_with(&other, ORACLE_FROM_KIT);
    // `init=`: the second form built from a weaker Init_A that the reset image still meets.
    let weak = parts.machine.with_init_rule(InitRule::PcZeroOnly);
    let bad_init = parts.refinement_with(&weak, ORACLE_FROM_KIT);
    // `abs=`: the second form built from another rotation.
    let bad_abs = parts.refinement_with(&parts.machine, [0, 1, 2]);
    for (what, second) in [("mach", &bad_mach), ("init", &bad_init), ("abs", &bad_abs)] {
        let inv: Claim<'_> = Claim::invariant(&inv_id(8), "src", &CPU_RST)
            .with_predicate(&parts.ptr)
            .into();
        let jobs = vec![
            Job { claim: inv, net },
            Job {
                claim: Claim::reset_second_form_of(&reset_id(8), second),
                net,
            },
            Job {
                claim: Claim::refine(&refine_id(8), &good, &inv_id(8), &reset_id(8)),
                net,
            },
        ];
        let e = hw_proof::gen(CHIP, &limits(), &jobs).unwrap_err();
        // The reset claim is not the claim that fails (a bad abs or machine is not a reset
        // bug): the citation is what is refused, with the mismatching part named.
        assert_eq!(e.code(), Some(Code::Hw10), "{what}: {e}");
        assert!(e.to_string().contains(what), "{what}: {e}");
    }
}

#[test]
fn a_refine_row_whose_invariant_is_a_claim_about_another_netlist_is_refused() {
    // The block-level invariant (the stack module's) is not a claim about the CPU netlist, even
    // though it is the same sentence: the citation rule asks for the same predicate edges.
    let s = specs();
    let parts = &s.w8;
    let r = parts.refinement();
    let blocks = ingot4_proofs::Blocks::build().unwrap();
    let stack_inv: Claim<'_> = Claim::invariant(
        "gate/ingot4/cpu-w8/inv/stack-ptr",
        "src",
        &ingot4_proofs::reset_spec::STACK_RST,
    )
    .with_predicate(&ingot4_proofs::stack_inv::PtrNotThree { w: 8 })
    .into();
    let net = &cpus().w8;
    let jobs = vec![
        Job {
            claim: stack_inv,
            net: &blocks.stack8,
        },
        Job {
            claim: Claim::reset_second_form_of(&reset_id(8), &r),
            net,
        },
        Job {
            claim: Claim::refine(&refine_id(8), &r, &inv_id(8), &reset_id(8)),
            net,
        },
    ];
    let e = hw_proof::gen(CHIP, &limits(), &jobs).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
}
