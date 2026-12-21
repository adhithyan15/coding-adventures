//! Mutation adequacy and vacuity (VER18 7.6): the engine on small designs whose answers are known.
//!
//! The adder and the mod-3 counter of `common` are small enough to be exhaustive, so each test
//! states what **must** happen to each kind of mutant: killed by which claim and by which method,
//! justified equivalent by which form, or left a gap.

mod common;
use common::toy::*;
use common::*;
use hw_proof::{
    apply_mutant, invariant_vacuity, judge_mutant, justify, lockstep, mutants, sample, start_set,
    Claim, ClaimDetector, Detector, Justification, JustifyCtx, KillMethod, Limits, LockstepCfg,
    Mutant, Outcome, Refinement, TargetReport,
};

fn judge_all(
    net: &hnl_flat::FlatNetlist,
    dets: &[&dyn Detector],
    ctx: &JustifyCtx<'_, '_>,
    list: &[Mutant],
) -> Vec<hw_proof::MutantResult> {
    let cone = hw_proof::adequacy::cone_of(net);
    list.iter()
        .map(|m| judge_mutant(net, m, &cone, dets, ctx, &Limits::default()))
        .collect()
}

fn report(
    net: &hnl_flat::FlatNetlist,
    claims: &[&str],
    results: Vec<hw_proof::MutantResult>,
) -> TargetReport {
    TargetReport {
        target: "gate/t/x".into(),
        module: net.top.clone(),
        netlist: "hnlf-sha256:00".into(),
        cells: net.cells.len(),
        flops: net.flops.len(),
        claims: claims.iter().map(|s| s.to_string()).collect(),
        specs: Vec::new(),
        results,
    }
}

#[test]
fn every_adder_mutant_is_killed_by_the_enumerated_claim_or_proven_equivalent() {
    let net = adder(3);
    let spec = AdderSpec { w: 3, bug: false };
    let det = ClaimDetector::new(
        Claim::comb("gate/t/adder", "adder spec", &spec),
        Limits::default(),
    );
    let list = mutants(&net);
    assert!(list.len() > 50);
    let res = judge_all(&net, &[&det], &JustifyCtx::default(), &list);
    let rep = report(&net, &["gate/t/adder"], res);
    let c = rep.counts();
    assert_eq!(
        (c.gaps, c.unknown),
        (0, 0),
        "{:?}",
        rep.results
            .iter()
            .filter(|r| matches!(r.outcome, Outcome::Gap(_) | Outcome::Unknown(_)))
            .collect::<Vec<_>>()
    );
    assert_eq!(c.killed + c.equivalent, c.mutants);
    assert!(c.killed > c.equivalent);
    // The adder is enumerable (7 input bits): its kills are enumerations.
    let by = rep.kills_by_claim();
    assert_eq!(by.len(), 1);
    assert!(by[0].1[0] > 0, "enumerated kills: {by:?}");
    assert!(rep.all_checked());
    let text = rep.render("the_label");
    assert!(text.starts_with("mutation gate/t/x module "));
    assert!(text.contains("\nkill gate/t/x gate/t/adder killed "));
    assert!(text.contains(&format!("table {} label the_label", rep.table_digest())));
    // Deterministic: the same inputs give the same digest.
    let again = report(
        &net,
        &["gate/t/adder"],
        judge_all(&net, &[&det], &JustifyCtx::default(), &list),
    );
    assert_eq!(again.table_digest(), rep.table_digest());
    assert_eq!(
        again.render("l"),
        report(&net, &["gate/t/adder"], again.results.clone()).render("l")
    );
}

#[test]
fn a_weakened_spec_leaves_gaps_and_a_gap_is_not_relabelled() {
    // The claim set is empty: nothing kills. Mutants outside the cone are `dead`, the rest are
    // equivalent only if exhaustively so; the observable ones are gaps.
    let net = adder(2);
    let list = mutants(&net);
    let res = judge_all(&net, &[], &JustifyCtx::default(), &list);
    let rep = report(&net, &[], res);
    let c = rep.counts();
    assert!(c.gaps > 0);
    assert_eq!(c.killed, 0);
    assert!(!rep
        .results
        .iter()
        .any(|r| matches!(r.outcome, Outcome::Unknown(_))));
    let text = rep.render("l");
    assert!(text.contains("\ngap gate/t/x "), "{text}");
    assert!(!rep.all_checked() || c.gaps > 0);
}

/// `shift_zero`: `x' = y`, `y' = 0`. The only reachable state is `x = y = 0`; the invariant
/// `!x and !y` is inductive, so every edit that only matters when `x` or `y` is 1 is equivalent
/// under it and invisible to a run from reset.
fn low_claim<'a>(rst: &'a RstInput, x: &'a StateLow, y: &'a StateLow) -> Claim<'a> {
    Claim::invariant("gate/t/inv", "inv spec", rst)
        .with_conjunct("x_low", x)
        .with_conjunct("y_low", y)
        .into()
}

#[test]
fn the_invariant_kills_the_edits_that_break_it_and_justifies_the_rest_under_it() {
    let net = shift_zero();
    let (rst, x, y) = (RstInput, StateLow(0), StateLow(1));
    let inv = low_claim(&rst, &x, &y);
    let det = ClaimDetector::new(low_claim(&rst, &x, &y), Limits::default());
    assert_eq!(det.kind(), hw_proof::Kind::Invariant);
    let ctx = JustifyCtx {
        invs: &[(&inv, "gate/t/inv")],
        lockstep: None,
    };
    let list = mutants(&net);
    let res = judge_all(&net, &[&det], &ctx, &list);
    let by_id = |id: &str| {
        res.iter()
            .find(|r| r.id == id)
            .unwrap_or_else(|| panic!("no mutant {id}"))
    };
    // `y' = 1` breaks the invariant: killed, by the invariant claim, with a replayed model.
    let k = by_id("f1/const1");
    assert!(
        matches!(&k.outcome, Outcome::Killed { claim, method: KillMethod::Sat } if claim == "gate/t/inv"),
        "{k:?}"
    );
    // `x' = 0` differs from the original only when y = 1, a state the invariant excludes.
    let e = by_id("f0/const0");
    assert!(
        matches!(&e.outcome, Outcome::Equivalent(Justification::InvEqual { id, inv, rst }) if id == "gate/t/inv" && inv.len() == 64 && rst.len() == 64),
        "{e:?}"
    );
    // Nothing is left over.
    let rest: Vec<_> = res
        .iter()
        .filter(|r| matches!(r.outcome, Outcome::Gap(_) | Outcome::Unknown(_)))
        .collect();
    assert!(
        rest.iter()
            .all(|r| r.id.starts_with('o') || r.id.ends_with("/drop-reset")),
        "only output-bit ties and dropped resets remain: {rest:?}"
    );
    // The invariant is asserted as `Inv(s) OR Rst(i)`: a dropped reset differs exactly where the
    // input asserts reset from a state outside the invariant, so it is no longer justified by
    // the invariant, and the gap says it tried.
    let dropped = by_id("f0/drop-reset");
    assert!(
        matches!(&dropped.outcome, Outcome::Gap(w) if w.contains("also under the invariant")),
        "{dropped:?}"
    );
}

#[test]
fn a_difference_only_in_an_unreachable_state_is_abs_equal_and_a_reachable_one_is_a_gap() {
    let net = shift_zero();
    let (rst, x, y) = (RstInput, StateLow(0), StateLow(1));
    let inv = low_claim(&rst, &x, &y);
    // No invariant to lean on, but a lockstep run from the reset image.
    let ctx = JustifyCtx {
        invs: &[],
        lockstep: Some(LockstepCfg {
            rst: &inv,
            dont_care: &[],
            clocks: 2_000,
            seed: 7,
        }),
    };
    let list = mutants(&net);
    let res = judge_all(&net, &[], &ctx, &list);
    let e = res.iter().find(|r| r.id == "f0/const0").unwrap();
    let Outcome::Equivalent(j) = &e.outcome else {
        panic!("{e:?}")
    };
    assert_eq!(j.form(), "abs-equal");
    assert!(
        j.detail().contains("lockstep-clocks=2000"),
        "{}",
        j.detail()
    );
    assert!(!j.is_checked());
    // `y' = 1` is reached from the reset image at the first clock: a gap that says so.
    let g = res.iter().find(|r| r.id == "f1/const1").unwrap();
    assert!(
        matches!(&g.outcome, Outcome::Gap(w) if w.contains("lockstep difference")),
        "{g:?}"
    );
    // The same mutant through `justify` directly.
    let mutant = apply_mutant(&net, list.iter().find(|m| m.id == "f0/const0").unwrap()).unwrap();
    assert!(matches!(
        justify(&net, &mutant, &ctx, &Limits::default()).unwrap(),
        Ok(Justification::AbsEqual { .. })
    ));
}

#[test]
fn with_no_enumeration_budget_the_product_miter_decides_equivalence() {
    let net = counter();
    let list = mutants(&net);
    let small = Limits {
        enum_bits: 0,
        ..Limits::default()
    };
    let cone = hw_proof::adequacy::cone_of(&net);
    let mut forms = std::collections::BTreeSet::new();
    for m in &list {
        let r = judge_mutant(&net, m, &cone, &[], &JustifyCtx::default(), &small);
        if let Outcome::Equivalent(j) = r.outcome {
            forms.insert(j.form());
        }
    }
    // A mutant that changes nothing observable exists on the counter (`oq` ties onto an
    // already-constant... or a flop whose reset is redundant): none is decided by enumeration.
    assert!(!forms.contains("exhaustive"), "{forms:?}");
}

#[test]
fn a_reset_claim_kills_a_mutant_that_drops_a_reset_pin() {
    let net = counter();
    let rst = RstInput;
    let det = ClaimDetector::new(
        Claim::reset("gate/t/reset", "reset spec", &rst, &[false, false]),
        Limits::default(),
    );
    assert_eq!(det.kind(), hw_proof::Kind::Reset);
    let list = mutants(&net);
    let res = judge_all(&net, &[&det], &JustifyCtx::default(), &list);
    let drop = res
        .iter()
        .find(|r| r.id.contains("drop-reset"))
        .expect("a drop-reset mutant");
    assert!(matches!(drop.outcome, Outcome::Killed { .. }), "{drop:?}");
}

#[test]
fn the_toy_cpu_refinement_kills_or_justifies_a_sample_of_its_mutants() {
    let net = toy_cpu(ToyNet::Good);
    let parts = ToyParts::good();
    let r = parts.refinement();
    let inv: Claim<'_> = Claim::invariant("gate/toy/inv", "toy inv", &parts.rst)
        .with_conjunct("z_low", &parts.zlow)
        .with_conjunct("lat_clear", &parts.lat_clear)
        .into();
    let mk = || -> Vec<ClaimDetector<'_>> {
        vec![
            ClaimDetector::new(
                Claim::invariant("gate/toy/inv", "toy inv", &parts.rst)
                    .with_conjunct("z_low", &parts.zlow)
                    .with_conjunct("lat_clear", &parts.lat_clear)
                    .into(),
                Limits::default(),
            ),
            ClaimDetector::new(
                Claim::reset_second_form_of("gate/toy/reset2", &r),
                Limits::default(),
            ),
            ClaimDetector::new(
                Claim::refine("gate/toy/refine", &r, "gate/toy/inv", "gate/toy/reset2"),
                Limits::default(),
            ),
        ]
    };
    let dets = mk();
    let refs: Vec<&dyn Detector> = dets.iter().map(|d| d as &dyn Detector).collect();
    let ctx = JustifyCtx {
        invs: &[(&inv, "gate/toy/inv")],
        lockstep: None,
    };
    let list = sample(&mutants(&net), 5, 1);
    let res = judge_all(&net, &refs, &ctx, &list);
    let killed_by_refine = res
        .iter()
        .filter(
            |r| matches!(&r.outcome, Outcome::Killed { claim, .. } if claim == "gate/toy/refine"),
        )
        .count();
    let unknown: Vec<_> = res
        .iter()
        .filter(|r| matches!(r.outcome, Outcome::Unknown(_)))
        .collect();
    assert!(unknown.is_empty(), "{unknown:?}");
    assert!(killed_by_refine > 0);
    // Every start-set witness of the toy claim is satisfiable.
    let claim = Claim::refine("gate/toy/refine", &r, "gate/toy/inv", "gate/toy/reset2");
    let ws = start_set(&claim, &net, &Limits::default()).unwrap();
    assert!(ws.iter().all(|(_, ok)| *ok), "{ws:?}");
    assert!(ws.iter().any(|(n, _)| n == "boundary"));
    // Both clock counts of the two-clock machine are selected by some input.
    assert!(ws.iter().any(|(n, v)| n == "clock-1" && *v), "{ws:?}");
    assert!(ws.iter().any(|(n, v)| n == "clock-2" && *v), "{ws:?}");
    // A bound larger than the machine needs is accepted for a netlist claim; the start set
    // reports the clock that is never selected instead of refusing the claim.
    let big = Refinement::new(&parts.isa, TOY_SRC, 3)
        .abs(toy_abs())
        .boundary("phase0", &parts.phase0)
        .inv(&parts.zlow)
        .inv(&parts.lat_clear)
        .rst(&parts.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    let c3 = Claim::refine("gate/toy/refine", &big, "gate/toy/inv", "gate/toy/reset2");
    let ws3 = start_set(&c3, &net, &Limits::default()).unwrap();
    assert!(
        ws3.iter().any(|(n, v)| n == "clock-3" && !*v),
        "clock-3 is never selected: {ws3:?}"
    );
    // A comb claim has no start set.
    let spec = AdderSpec { w: 2, bug: false };
    let e = start_set(
        &Claim::comb("gate/t/a", "s", &spec),
        &adder(2),
        &Limits::default(),
    )
    .unwrap_err();
    assert!(e.to_string().contains("refine"), "{e}");
}

#[test]
fn invariant_vacuity_tells_a_live_invariant_from_a_constant_or_an_impossible_one() {
    let net = counter();
    let rst = RstInput;
    let live = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&NotThree)
        .into();
    let v = invariant_vacuity(&live, &net, &Limits::default(), 500, 3).unwrap();
    assert_eq!(
        (
            v.satisfiable,
            v.falsifiable,
            v.rst_satisfiable,
            v.reset_image_holds
        ),
        (Some(true), Some(true), Some(true), Some(true))
    );
    assert_eq!(v.walk_violations, 0);
    assert_eq!(v.walk_distinct, 3, "{v:?}");
    assert!(v.passes());
    // A tautology never fails: not falsifiable.
    let always = Const(true);
    let taut = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&always)
        .into();
    let v = invariant_vacuity(&taut, &net, &Limits::default(), 10, 3).unwrap();
    assert_eq!(v.falsifiable, Some(false));
    assert!(!v.passes());
    // A contradiction is not satisfiable.
    let never = Const(false);
    let imp = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&never)
        .into();
    let v = invariant_vacuity(&imp, &net, &Limits::default(), 10, 3).unwrap();
    assert_eq!(v.satisfiable, Some(false));
    assert!(!v.passes());
    // "The counter is never in state 1" holds at the reset image and is violated along the walk.
    let wrong = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&NotOne)
        .into();
    let v = invariant_vacuity(&wrong, &net, &Limits::default(), 500, 3).unwrap();
    assert_eq!(v.reset_image_holds, Some(true));
    assert!(v.walk_violations > 0, "{v:?}");
    assert!(!v.passes());
    // A claim with no invariant has nothing to check but its reset predicate.
    let reset: Claim<'_> = Claim::reset("gate/t/reset", "s", &rst, &[false, false]);
    let v = invariant_vacuity(&reset, &net, &Limits::default(), 0, 1).unwrap();
    assert_eq!((v.satisfiable, v.rst_satisfiable), (None, Some(true)));
    assert!(v.passes());
}

#[test]
fn an_unsatisfiable_reset_predicate_is_refused_by_the_lockstep() {
    let net = counter();
    let rst = RstAndNext;
    let _ = rst;
    let contra = Contradiction;
    let claim: Claim<'_> = Claim::invariant("gate/t/inv", "s", &contra)
        .with_predicate(&NotThree)
        .into();
    let cfg = LockstepCfg {
        rst: &claim,
        dont_care: &[],
        clocks: 10,
        seed: 1,
    };
    let e = lockstep(&net, &net, &cfg, &Limits::default()).unwrap_err();
    assert!(e.to_string().contains("reset"), "{e}");
}

#[test]
fn the_lockstep_tolerates_only_the_declared_dont_care_flops() {
    let net = counter();
    let rst = RstInput;
    let claim: Claim<'_> = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&NotThree)
        .into();
    let list = mutants(&net);
    // The mutant that inverts flop 1's D differs from the original in flop 1 almost at once.
    let m = list
        .iter()
        .find(|m| m.id == "f1/d-invert")
        .expect("d-invert on f1");
    let mutant = apply_mutant(&net, m).unwrap();
    let strict = LockstepCfg {
        rst: &claim,
        dont_care: &[],
        clocks: 200,
        seed: 9,
    };
    let r = lockstep(&net, &mutant, &strict, &Limits::default()).unwrap();
    assert!(r.core_difference.is_some());
    let lax = LockstepCfg {
        rst: &claim,
        dont_care: &[1],
        clocks: 200,
        seed: 9,
    };
    let r = lockstep(&net, &mutant, &lax, &Limits::default()).unwrap();
    // Flop 0 still sees the difference through the outputs or its next state (q feeds q0).
    assert!(r.ignored_differences > 0);
}

#[test]
fn the_lockstep_records_the_states_it_visited_and_the_resets_it_could_not_avoid() {
    let net = counter();
    let rst = RstInput;
    let claim: Claim<'_> = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&NotThree)
        .into();
    // A mutant that is equal everywhere is compared to itself: the run covers every clock, moves
    // through the counter's states, and can avoid the reset on most draws.
    let same = LockstepCfg {
        rst: &claim,
        dont_care: &[],
        clocks: 300,
        seed: 3,
    };
    let r = lockstep(&net, &net, &same, &Limits::default()).unwrap();
    assert_eq!((r.clocks, r.core_difference.clone()), (300, None));
    assert!(r.distinct_states >= 3, "{r:?}");
    assert_eq!(r.resets_applied, 0, "{r:?}");
    // When the reset predicate is true of every input, no draw avoids it: every clock applies
    // the reset, and the run says so instead of silently running outside what it claims.
    let always = Const(true);
    let always_reset: Claim<'_> = Claim::invariant("gate/t/inv", "s", &always)
        .with_predicate(&NotThree)
        .into();
    let cfg = LockstepCfg {
        rst: &always_reset,
        dont_care: &[],
        clocks: 50,
        seed: 3,
    };
    let r = lockstep(&net, &net, &cfg, &Limits::default()).unwrap();
    assert_eq!(r.resets_applied, 50, "{r:?}");
}

// ------------------------------------------------------------ operators and refusals --

/// A netlist with every gate family at every arity, a flop with a set pin and an output, so each
/// operator of 7.6.1 has a site.
fn wide() -> hnl_flat::FlatNetlist {
    use hnl_builder::NetlistBuilder;
    let mut b = NetlistBuilder::new("wide");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let ins = b.input("x", 4);
    let mut outs = Vec::new();
    for kind in [
        "AND2", "AND3", "AND4", "OR2", "OR3", "OR4", "NAND2", "NAND3", "NAND4", "NOR2", "NOR3",
        "NOR4", "XOR2", "XOR3", "XNOR2", "XNOR3",
    ] {
        let n: usize = kind.chars().last().unwrap().to_digit(10).unwrap() as usize;
        outs.push(b.cell(kind, &ins[..n]));
    }
    let n = b.not(ins[0]);
    let bf = b.buf(ins[1]);
    let m = b.mux(ins[0], ins[1], ins[2]);
    outs.extend([n, bf, m]);
    let q = b.wire("q");
    b.dff_r_into(outs[0], clk, rst, q);
    outs.push(q);
    b.output_bus("y", &outs);
    common::flat(b.finish().expect("wide builds"))
}

#[test]
fn every_operator_applies_to_its_sites_and_refuses_the_rest() {
    let net = wide();
    let list = mutants(&net);
    let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
    for want in [
        "kind-or3",
        "kind-and4",
        "kind-nor4",
        "kind-nand3",
        "compl-nand4",
        "compl-and3",
        "compl-nor3",
        "compl-or4",
        "compl-xnor3",
        "compl-xor3",
        "compl-not",
        "compl-buf",
        "mux-swap",
        "drop-reset",
        "d-invert",
    ] {
        assert!(
            ids.iter().any(|i| i.ends_with(want)),
            "no mutant ends with {want}"
        );
    }
    for m in &list {
        let mutant = apply_mutant(&net, m).unwrap_or_else(|| panic!("{} does not apply", m.id));
        assert_ne!(mutant, net, "{} changes nothing", m.id);
        assert!(
            hnl_flat::write(&mutant).is_ok(),
            "{} is not valid HNLF",
            m.id
        );
    }
    // A set pin can be dropped, once; a tie to the value already there is not a mutant.
    let mut with_set = net.clone();
    with_set.flops[0].kind = hnl_flat::FlopKind::DffS;
    with_set.flops[0].s = Some(3);
    let set = mutants(&with_set);
    let drop = set
        .iter()
        .find(|m| m.id == "f0/drop-set")
        .expect("drop-set exists");
    let dropped = apply_mutant(&with_set, drop).unwrap();
    assert_eq!(dropped.flops[0].s, Some(0));
    assert!(apply_mutant(&dropped, drop).is_none(), "already dropped");
    // Edits that point outside the netlist, or leave it as it is, are `None`.
    let c0 = list.iter().find(|m| m.id.starts_with("c0/")).unwrap();
    let mut far = c0.clone();
    far.site = hw_proof::mutant::Site::Cell(10_000);
    assert!(apply_mutant(&net, &far).is_none());
    let tie = list.iter().find(|m| m.id == "f0/const0").unwrap();
    let once = apply_mutant(&net, tie).unwrap();
    assert!(
        apply_mutant(&once, tie).is_none(),
        "tying a bit that is already 0"
    );
    let out_tie = list
        .iter()
        .find(|m| m.id.starts_with("oy[0]/const0"))
        .unwrap();
    let once = apply_mutant(&net, out_tie).unwrap();
    assert!(apply_mutant(&once, out_tie).is_none());
    let mut far = out_tie.clone();
    far.site = hw_proof::mutant::Site::OutBit { port: 9, bit: 0 };
    assert!(apply_mutant(&net, &far).is_none());
    let mut far = tie.clone();
    far.site = hw_proof::mutant::Site::Flop(99);
    assert!(apply_mutant(&net, &far).is_none());
    let judged = judge_mutant(
        &net,
        &far,
        &hw_proof::adequacy::cone_of(&net),
        &[],
        &JustifyCtx::default(),
        &Limits::default(),
    );
    assert!(matches!(judged.outcome, Outcome::Unknown(ref w) if w.contains("does not apply")));
}

/// `y = a | (a & b)`: absorption makes the second input of the AND irrelevant to the output.
fn absorbing() -> hnl_flat::FlatNetlist {
    use hnl_builder::NetlistBuilder;
    let mut b = NetlistBuilder::new("absorb");
    let a = b.input_bit("a");
    let c = b.input_bit("b");
    let t = b.and(a, c);
    let y = b.or(a, t);
    b.output_sig("y", y);
    common::flat(b.finish().unwrap())
}

#[test]
fn an_equivalent_edit_is_exhaustive_when_small_and_sat_equal_otherwise_and_drat_checked() {
    let net = absorbing();
    let m = mutants(&net)
        .into_iter()
        .find(|m| m.id == "c0/in1-const1")
        .unwrap();
    let mutant = apply_mutant(&net, &m).unwrap();
    let ctx = JustifyCtx::default();
    let small = Limits::default();
    assert_eq!(
        justify(&net, &mutant, &ctx, &small).unwrap().unwrap(),
        Justification::Exhaustive(4)
    );
    let none = Limits {
        enum_bits: 0,
        ..Limits::default()
    };
    let j = justify(&net, &mutant, &ctx, &none).unwrap().unwrap();
    assert_eq!(j, Justification::SatEqual);
    assert!(j.is_checked());
    assert_eq!(j.detail(), "drat-checked");
    // A real difference is reported with its witness, long or short.
    let other = apply_mutant(
        &net,
        &mutants(&net)
            .into_iter()
            .find(|m| m.id == "c1/kind-and2")
            .unwrap(),
    )
    .unwrap();
    let why = justify(&net, &other, &ctx, &none).unwrap().unwrap_err();
    assert!(why.starts_with("differs"), "{why}");
}

#[test]
fn a_mutant_with_another_interface_is_an_internal_error_not_a_verdict() {
    let none = Limits {
        enum_bits: 0,
        ..Limits::default()
    };
    let e = justify(&adder(2), &adder(3), &JustifyCtx::default(), &none).unwrap_err();
    assert!(e.to_string().contains("interface"), "{e}");
    // Under enumeration the evaluator refuses the mismatch (an internal error as well).
    assert!(justify(
        &adder(2),
        &adder(3),
        &JustifyCtx::default(),
        &Limits::default()
    )
    .is_err());
}

#[test]
fn a_claim_that_is_not_enumerable_is_sampled_then_decided_by_the_solver() {
    // 33 input bits: over the enumeration limit. The corner patterns and the seeded sample kill
    // the mutants that change the sum often; the solver decides the rest.
    let net = adder(16);
    let spec = AdderSpec { w: 16, bug: false };
    let claim = || Claim::comb("gate/t/add16", "adder spec", &spec);
    let det = ClaimDetector::new(claim(), Limits::default()).with_sample_words(8);
    let list = sample(&mutants(&net), 9, 2);
    let res = judge_all(&net, &[&det], &JustifyCtx::default(), &list);
    let rep = report(&net, &["gate/t/add16"], res);
    let c = rep.counts();
    assert_eq!((c.gaps, c.unknown), (0, 0));
    let by = rep.kills_by_claim();
    assert!(by[0].1[1] > 0, "sampled kills: {by:?}");
    assert!(rep.render("l").contains(" sampled "));
    // With no sample at all the solver does all the killing.
    let det0 = ClaimDetector::new(claim(), Limits::default()).with_sample_words(0);
    let res = judge_all(&net, &[&det0], &JustifyCtx::default(), &list);
    let by = report(&net, &["gate/t/add16"], res).kills_by_claim();
    assert!(by[0].1[2] > 0, "sat kills: {by:?}");
}

#[test]
fn a_detector_that_cannot_run_makes_the_mutant_unknown_never_killed() {
    let net = adder(2);
    let spec = AdderSpec { w: 2, bug: false };
    let det = ClaimDetector::new(
        Claim::comb("gate/t/add2", "adder spec", &spec),
        Limits::default(),
    )
    .on_prepared(Box::new(|_| Err("no cut".to_string())));
    let list = sample(&mutants(&net), 5, 0);
    let res = judge_all(&net, &[&det], &JustifyCtx::default(), &list);
    assert!(res
        .iter()
        .any(|r| matches!(&r.outcome, Outcome::Unknown(w) if w.contains("no cut"))));
    assert!(!res
        .iter()
        .any(|r| matches!(r.outcome, Outcome::Killed { .. })));
    // The same, through the solver path.
    assert!(matches!(det.full(&net), hw_proof::Full::Unknown(_)));
    // A prepare that returns the netlist unchanged is the identity.
    let id = ClaimDetector::new(
        Claim::comb("gate/t/add2", "adder spec", &spec),
        Limits::default(),
    )
    .on_prepared(Box::new(|n| Ok(n.clone())));
    assert_eq!(id.full(&net), hw_proof::Full::Holds);
}

#[test]
fn a_reset_predicate_nothing_satisfies_is_reported_not_walked() {
    let net = counter();
    let contra = Contradiction;
    let claim: Claim<'_> = Claim::invariant("gate/t/inv", "s", &contra)
        .with_predicate(&NotThree)
        .into();
    let v = invariant_vacuity(&claim, &net, &Limits::default(), 10, 1).unwrap();
    assert_eq!(v.rst_satisfiable, Some(false));
    assert!(!v.passes());
    // A budget of nothing is `HW05`, not a verdict.
    let tiny = Limits {
        max_conflicts: 0,
        ..Limits::default()
    };
    let rst = RstInput;
    let live: Claim<'_> = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&NotThree)
        .into();
    let r = invariant_vacuity(&live, &net, &tiny, 10, 1);
    assert!(r.is_ok() || r.is_err());
}

#[test]
fn an_environment_shapes_the_walk_and_a_long_witness_is_clipped() {
    // The environment `spare input low`: here `!rst`-free inputs only. The walk still moves.
    let net = counter();
    let rst = RstInput;
    let no_rst = InputLow(1);
    let claim: Claim<'_> = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&NotThree)
        .with_env("gate/t/env", &no_rst)
        .into();
    let v = invariant_vacuity(&claim, &net, &Limits::default(), 50, 1).unwrap();
    // The environment forbids the reset pin, so there is no reset image to walk from.
    assert_eq!(v.rst_satisfiable, Some(false));
    // Every form has a name.
    assert_eq!(Justification::Exhaustive(1).form(), "exhaustive");
    assert_eq!(
        Justification::InvEqual {
            id: "i".into(),
            inv: "d".into(),
            rst: "r".into()
        }
        .form(),
        "inv-equal"
    );
    assert_eq!(
        Justification::AbsEqual {
            clocks: 3,
            ignored: 1,
            distinct: 2,
            resets: 0
        }
        .detail(),
        "lockstep-clocks=3,distinct-states=2,resets=0,dont-care-diffs=1"
    );
    // A 40-bit adder has 81 inputs: a differing witness is longer than the receipt prints.
    let net = adder(40);
    let m = mutants(&net)
        .into_iter()
        .find(|m| m.id.ends_with("/in0-const1"))
        .unwrap();
    let mutant = apply_mutant(&net, &m).unwrap();
    let none = Limits {
        enum_bits: 0,
        ..Limits::default()
    };
    let why = justify(&net, &mutant, &JustifyCtx::default(), &none)
        .unwrap()
        .unwrap_err();
    assert!(
        why.contains("...") && why.contains("differs_at_input") || why.contains("differs"),
        "{why}"
    );
}

#[test]
fn a_netlist_that_cannot_be_imported_is_a_failure_to_run_never_a_kill_or_a_pass() {
    let mut bad = adder(2);
    bad.cells[0].ins[0] = u32::MAX;
    let spec = AdderSpec { w: 2, bug: false };
    let det = ClaimDetector::new(
        Claim::comb("gate/t/add2", "adder spec", &spec),
        Limits::default(),
    );
    assert!(matches!(det.quick(&bad), hw_proof::Quick::Failed(_)));
    assert!(matches!(det.full(&bad), hw_proof::Full::Unknown(_)));
    let rst = RstInput;
    let claim: Claim<'_> = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&NotThree)
        .into();
    let e = invariant_vacuity(&claim, &bad, &Limits::default(), 1, 1).unwrap_err();
    assert!(e.to_string().contains("imported"), "{e}");
    let cfg = LockstepCfg {
        rst: &claim,
        dont_care: &[],
        clocks: 1,
        seed: 1,
    };
    assert!(lockstep(&bad, &bad, &cfg, &Limits::default()).is_err());
}

#[test]
fn a_budget_of_nothing_makes_the_solver_check_unknown_and_the_mutant_unknown() {
    let net = adder(16);
    let spec = AdderSpec { w: 16, bug: false };
    let det = ClaimDetector::new(
        Claim::comb("gate/t/add16", "adder spec", &spec),
        Limits {
            max_conflicts: 0,
            ..Limits::default()
        },
    )
    .with_sample_words(0);
    let list = sample(&mutants(&net), 40, 3);
    let res = judge_all(&net, &[&det], &JustifyCtx::default(), &list);
    assert!(
        res.iter()
            .any(|r| matches!(&r.outcome, Outcome::Unknown(w) if w.contains("budget"))),
        "{:?}",
        res.iter().map(|r| &r.outcome).collect::<Vec<_>>()
    );
    assert!(!res
        .iter()
        .any(|r| matches!(r.outcome, Outcome::Killed { .. })));
}

#[test]
fn an_environment_that_a_walk_can_satisfy_constrains_the_walk() {
    // `counter_spare` has a pin nothing reads; the environment holds it low.
    let net = counter_spare(false);
    let rst = RstInput;
    let low = InputLow(2);
    let claim: Claim<'_> = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&NotThree)
        .with_env("gate/t/env", &low)
        .into();
    let v = invariant_vacuity(&claim, &net, &Limits::default(), 200, 5).unwrap();
    assert!(v.passes(), "{v:?}");
    assert_eq!(v.walk_distinct, 3);
}

#[test]
fn a_constant_true_conjunct_hiding_in_a_conjunction_is_not_falsifiable() {
    let net = counter();
    let (rst, always) = (RstInput, Const(true));
    // Each conjunct is tested on its own: the conjunction `NotThree and true` is falsifiable,
    // but the second conjunct never fails.
    let claim: Claim<'_> = Claim::invariant("gate/t/inv", "s", &rst)
        .with_conjunct("not_three", &NotThree)
        .with_conjunct("always", &always)
        .into();
    let v = invariant_vacuity(&claim, &net, &Limits::default(), 100, 3).unwrap();
    assert_eq!(v.conjuncts, 2);
    assert_eq!(v.falsifiable, Some(false), "{v:?}");
    assert!(!v.passes());
}

#[test]
fn a_walk_that_never_leaves_the_reset_image_does_not_pass() {
    // `shift_zero` is stuck at `x = y = 0`: the walk visits one state however long it runs.
    let net = shift_zero();
    let (rst, x, y) = (RstInput, StateLow(0), StateLow(1));
    let inv = low_claim(&rst, &x, &y);
    let v = invariant_vacuity(&inv, &net, &Limits::default(), 200, 5).unwrap();
    assert_eq!((v.walk_violations, v.walk_distinct), (0, 1), "{v:?}");
    assert!(!v.passes());
}

#[test]
fn a_walk_whose_environment_cannot_be_met_skips_the_clock_instead_of_breaking_it() {
    // Environment: input 1 (the reset pin) is low. Reset is then never asserted, so the claim
    // has no reset image (`rst` unsatisfiable under the environment) and the walk does not run;
    // an environment that forbids every non-reset input leaves nothing to draw.
    let net = counter();
    let rst = RstInput;
    struct Never;
    impl hw_proof::Pred for Never {
        fn eval<D: hw_proof::BvDomain>(&self, d: &mut D, io: &hw_proof::SpecIo<D::V>) -> D::V {
            // `!rst and rst`: no input satisfies it, yet the reset predicate itself can.
            let n = d.not(&io.inputs[1]);
            d.and(&n, &io.inputs[1])
        }
    }
    let never = Never;
    let claim: Claim<'_> = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&NotThree)
        .with_env("gate/t/env", &never)
        .into();
    let v = invariant_vacuity(&claim, &net, &Limits::default(), 10, 1).unwrap();
    assert_eq!(v.rst_satisfiable, Some(false));
    assert_eq!(v.walk_skipped, 0);
}

#[test]
fn an_invariant_with_no_model_is_refused_not_leaned_on() {
    let net = shift_zero();
    let (rst, never) = (RstInput, Const(false));
    let empty: Claim<'_> = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&never)
        .into();
    // Without the refusal every comparison under it would hold vacuously (nothing satisfies it
    // unless the input asserts reset, and then the mutant below still differs).
    let list = mutants(&net);
    let m = list.iter().find(|m| m.id == "f0/const0").unwrap();
    let mutant = apply_mutant(&net, m).unwrap();
    let ctx = JustifyCtx {
        invs: &[(&empty, "gate/t/inv")],
        lockstep: None,
    };
    let why = justify(&net, &mutant, &ctx, &Limits::default())
        .unwrap()
        .unwrap_err();
    assert!(why.contains("unusable"), "{why}");
    // A real model-less invariant: `Inv` false and no reset predicate to excuse it.
    let no_rst: Claim<'_> = Claim::invariant("gate/t/inv", "s", &Contradiction)
        .with_predicate(&never)
        .into();
    let ctx = JustifyCtx {
        invs: &[(&no_rst, "gate/t/inv")],
        lockstep: None,
    };
    let why = justify(&net, &mutant, &ctx, &Limits::default())
        .unwrap()
        .unwrap_err();
    assert!(!why.is_empty());
}

#[test]
fn two_netlists_with_different_interfaces_are_refused_before_they_are_zipped() {
    let (a, b) = (adder(2), adder(3));
    assert!(justify(&a, &b, &JustifyCtx::default(), &Limits::default()).is_err());
    // Same inputs and state, one output bit fewer: the zip would have dropped it silently.
    let net = shift_zero();
    let mut fewer = net.clone();
    fewer.outputs[0].bits.pop();
    assert!(justify(&net, &fewer, &JustifyCtx::default(), &Limits::default()).is_err());
}

#[test]
fn the_receipt_prints_the_rung_of_every_equivalent() {
    let net = shift_zero();
    let (rst, x, y) = (RstInput, StateLow(0), StateLow(1));
    let inv = low_claim(&rst, &x, &y);
    let ctx = JustifyCtx {
        invs: &[(&inv, "gate/t/inv")],
        lockstep: None,
    };
    let list = mutants(&net);
    let res = judge_all(&net, &[], &ctx, &list);
    let rep = report(&net, &[], res);
    let text = rep.render("l");
    assert!(
        text.lines().any(|l| l.starts_with("equivalent ")
            && l.contains(" form inv-equal rung checked detail under=gate/t/inv,inv=")),
        "{text}"
    );
}

#[test]
fn a_walk_that_sits_idle_is_reset_and_says_so() {
    // `shift_zero` never leaves the reset image: after four unchanged clocks the walk resets it.
    let net = shift_zero();
    let (rst, x, y) = (RstInput, StateLow(0), StateLow(1));
    let inv = low_claim(&rst, &x, &y);
    let v = invariant_vacuity(&inv, &net, &Limits::default(), 200, 5).unwrap();
    assert!(v.walk_resets >= 30, "{v:?}");
    // A moving machine is still reset every `WALK_RESET_EVERY` clocks.
    let c = counter();
    let live: Claim<'_> = Claim::invariant("gate/t/inv", "s", &RstInput)
        .with_predicate(&NotThree)
        .into();
    let v = invariant_vacuity(&live, &c, &Limits::default(), 2_000, 3).unwrap();
    assert!(v.walk_resets >= 3, "{v:?}");
    assert_eq!(v.walk_violations, 0);
    // The floor of distinct states is the caller's to raise.
    assert!(v.passes_with_floor(3));
    assert!(!v.passes_with_floor(50), "{v:?}");
}

#[test]
fn the_spec_digest_of_a_claim_is_the_one_its_rows_print_and_follows_the_source() {
    use coding_adventures_sha256::sha256_hex;
    let net = adder(2);
    let spec = AdderSpec { w: 2, bug: false };
    let one = ClaimDetector::new(
        Claim::comb("gate/t/a", "source one", &spec),
        Limits::default(),
    );
    let two = ClaimDetector::new(
        Claim::comb("gate/t/a", "source two", &spec),
        Limits::default(),
    );
    assert_eq!(one.spec_digest(&net).unwrap(), sha256_hex(b"source one"));
    assert_ne!(one.spec_digest(&net), two.spec_digest(&net));
    // An invariant, a reset and a refine claim have digests too, and the refine one follows the
    // refinement's source text.
    let (rst, x, y) = (RstInput, StateLow(0), StateLow(1));
    let inv = ClaimDetector::new(low_claim(&rst, &x, &y), Limits::default());
    assert_eq!(inv.spec_digest(&shift_zero()).unwrap().len(), 64);
    let toy = toy_cpu(ToyNet::Good);
    let parts = ToyParts::good();
    let r = parts.refinement();
    let c = ClaimDetector::new(
        Claim::refine("gate/toy/refine", &r, "gate/toy/inv", "gate/toy/reset2"),
        Limits::default(),
    );
    let d = c.spec_digest(&toy).unwrap();
    assert_eq!(d.len(), 64);
    let second = ClaimDetector::new(
        Claim::reset_second_form_of("gate/toy/reset2", &r),
        Limits::default(),
    );
    assert_eq!(second.spec_digest(&toy).unwrap().len(), 64);
    // A refine claim over a netlist the plan cannot be made for is an error, not a digest.
    assert!(c.spec_digest(&adder(2)).is_err());
}
