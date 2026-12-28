//! The acceptance items of VER04y slice 6b: the two-clock adder is `checked`, every refused
//! edit of 6.4 gives its code, controls fire, and a disagreeing evaluator is W0821.

mod common;

use coding_adventures_warrant_grammar::codegen::EvalValue;
use common::*;
use hw_proof::labels::{label_warrant, LABEL_WARRANT_NO_OUT, LABEL_WARRANT_OBSERVED};
use hw_proof::{ClockRun, Failure, Replay, RowKind, Rung};
use warrant_machine::discharge::{
    discharge_document, discharge_document_with, WitnessHook, ASSUMPTIONS,
};
use warrant_machine::load::with_document;
use warrant_machine::prepare::with_prepared;
use warrant_machine::witness::Judge;
use warrant_machine::{Diagnostic, DischargeLimits};

// ------------------------------------------------------------------ the good claim --

#[test]
fn the_two_clock_adder_is_checked_with_rows_init_and_refine() {
    let r = run(TWO_CLOCK).unwrap();
    let ids: Vec<&str> = r.rows.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(ids, ["acc_two_clock/init", "acc_two_clock/refine"]);
    assert_eq!(r.rung, Rung::Checked);
    assert_eq!(r.label, LABEL_WARRANT_OBSERVED);
    assert_eq!(r.assumptions, ASSUMPTIONS);
    let refine = &r.rows[1];
    let iface = refine.iface.as_deref().unwrap();
    for part in [
        "K=2",
        "inv=none",
        "impl=AccCarry2",
        "spec=AccCarry",
        "shared=none",
        "optional=o0_phase+o1_acc",
    ] {
        assert!(iface.split(',').any(|p| p == part), "{iface} lacks {part}");
    }
    assert!(refine.netlist.starts_with("warrant:"));
    // Every control fired: a row is only built when one did, and each names it.
    for row in &r.rows {
        assert_eq!(
            row.control,
            hw_proof::receipt::ControlKind::Sat,
            "{}",
            row.id
        );
        row.render().unwrap();
    }
}

#[test]
fn a_parameter_named_result_is_not_mistaken_for_the_output_port() {
    let src = edit(
        TWO_CLOCK,
        "model acc2_out(s: Acc2State) -> Acc2Out = Acc2Out(s.phase, s.acc)",
        "model acc2_out(result: Acc2State) -> Acc2Out = Acc2Out(result.phase, result.acc)",
    );
    assert_eq!(run(&src).unwrap().rung, Rung::Checked);
}

#[test]
fn a_machine_with_no_out_and_an_invariant_has_four_rows_and_the_no_out_label() {
    let r = run_with(COUNTER, "same", &DischargeLimits::default()).unwrap();
    let kinds: Vec<_> = r.rows.iter().map(|x| x.kind).collect();
    assert_eq!(
        kinds,
        [
            Some(RowKind::InvariantBase),
            Some(RowKind::InvariantStep),
            Some(RowKind::Init),
            Some(RowKind::Refine)
        ]
    );
    assert_eq!(r.rung, Rung::Checked);
    assert_eq!(
        r.rows[3].cites,
        ["same/init", "same/inv/base", "same/inv/step"]
    );
    // Both machines call the one `step` model: the label says so.
    assert_eq!(r.label, label_warrant(false, &["step"]));
    assert!(r.label.starts_with(LABEL_WARRANT_NO_OUT));
    assert!(r.rows[3].iface.as_deref().unwrap().ends_with("shared=step"));
}

// ------------------------------------------------------- the refused edits of 6.4 --

#[test]
fn an_abstraction_that_computes_or_reads_wrong_bits_is_w0816() {
    let wire = "model acc2_abs(s: Acc2State) -> AccState = AccState(s.acc, s.cy)";
    for abs in [
        "AccState(s.acc + bits<4>(0), s.cy)",
        "AccState(s.acc, bit(s.acc, 7))",
        "AccState(zext<4>(extract<1,0>(s.acc)), s.cy)",
    ] {
        let src = edit(
            TWO_CLOCK,
            wire,
            &format!("model acc2_abs(s: Acc2State) -> AccState = {abs}"),
        );
        let d = run(&src).unwrap_err();
        assert_eq!(d.code, "W0816", "{abs}: {d}");
    }
}

#[test]
fn a_claim_with_a_row_missing_or_misshapen_is_w0816() {
    for (from, to) in [
        ("    control  phase lo c2 hib\n", ""),
        ("    done 2 always2\n", ""),
        (
            "model obs2(a: AccState, i1: AccIn)",
            "model obs2(a: AccState, i1: AccIn, i2: AccIn)",
        ),
        // steps 1 with the second clock's rows left in: index out of range.
        ("    steps    2\n", "    steps    1\n"),
    ] {
        let d = run(&edit(TWO_CLOCK, from, to)).unwrap_err();
        assert_eq!(d.code, "W0816", "{from:?}: {d}");
    }
}

#[test]
fn a_state_field_that_is_not_hardware_is_w0817() {
    let src = edit(
        TWO_CLOCK,
        "hib: Bits<2>)",
        "hib: Bits<2>, o: Option<Bits<2>>)",
    );
    let src = edit(&src, "s.lo, s.c2, s.hib)", "s.lo, s.c2, s.hib, s.o)");
    let src = edit(&src, "extract<3,2>(e.b))", "extract<3,2>(e.b), s.o)");
    refused(&src, "W0817", &[]);
}

#[test]
fn dropping_the_latched_carry_is_w0818_at_refine_c() {
    let src = edit(
        TWO_CLOCK,
        "zext<3>(s.hib) + (if s.c2 then bits<3>(1) else bits<3>(0)))",
        "zext<3>(s.hib))",
    );
    let d = refused(
        &src,
        "W0818",
        &[
            "refine (c)",
            "state: acc=",
            "inputs[1]:",
            "the failing state need not be reachable; strengthen `inv`",
        ],
    );
    assert!(d.detail.contains("claim `acc_two_clock`"));
}

#[test]
fn a_boundary_that_is_true_everywhere_is_w0818_at_b_prime() {
    let src = edit(
        TWO_CLOCK,
        "model not_phase(s: Acc2State) -> Bool = not s.phase",
        "model not_phase(s: Acc2State) -> Bool = not ((s.c2 and s.cy) and ((not s.c2) and s.phase))",
    );
    refused(&src, "W0818", &["refine (b')"]);
}

#[test]
fn a_one_clock_claim_of_a_two_clock_machine_is_w0818_at_a() {
    let mut src = edit(TWO_CLOCK, "    steps    2\n", "    steps    1\n");
    for row in ["    ext 2 ext2\n", "    done 2 always2\n", "    obs 2 obs2"] {
        src = edit(&src, row, "");
    }
    refused(&src, "W0818", &["refine (a)"]);
}

// --------------------------------------------------------- the other refutations --

#[test]
fn an_output_the_specification_does_not_expect_is_w0818_at_d() {
    let src = edit(
        TWO_CLOCK,
        "model obs1(a: AccState) -> Acc2Out = Acc2Out(false, a.acc)",
        "model obs1(a: AccState) -> Acc2Out = Acc2Out(true, a.acc)",
    );
    refused(&src, "W0818", &["refine (d): out differs at clock 1"]);
}

#[test]
fn a_boundary_the_machine_does_not_return_to_is_w0818_at_b() {
    let src = edit(
        TWO_CLOCK,
        "model not_phase(s: Acc2State) -> Bool = not s.phase",
        "model not_phase(s: Acc2State) -> Bool = (not s.phase) and s.lo == bits<2>(0)",
    );
    let src = edit(
        &src,
        "s.acc == bits<4>(0)\n",
        "s.acc == bits<4>(0) and s.lo == bits<2>(0)\n",
    );
    refused(&src, "W0818", &["refine (b)"]);
}

#[test]
fn an_initial_state_the_specification_refuses_is_w0818_at_init() {
    let src = edit(
        TWO_CLOCK,
        "(not s.phase) and (not s.cy) and s.acc == bits<4>(0)",
        "(not s.phase) and (not s.cy)",
    );
    refused(&src, "W0818", &["row `init`", "init: A.init"]);
    let src = edit(
        TWO_CLOCK,
        "(not s.phase) and (not s.cy) and s.acc == bits<4>(0)",
        "(not s.cy) and s.acc == bits<4>(0)",
    );
    refused(&src, "W0818", &["row `init`", "init: boundary not_phase.0"]);
}

/// The two-clock claim with an invariant `body` on the implementation machine.
fn with_inv(body: &str) -> String {
    let src = edit(
        TWO_CLOCK,
        "  machine AccCarry2:",
        &format!("  model keeps(s: Acc2State) -> Bool = {body}\n\n  machine AccCarry2:"),
    );
    edit(
        &src,
        "    out acc2_out\n",
        "    out acc2_out\n    inv keeps\n",
    )
}

#[test]
fn an_invariant_false_at_the_start_or_not_kept_is_w0818_on_its_own_row() {
    refused(&with_inv("s.cy"), "W0818", &["row `inv/base`"]);
    refused(
        &with_inv("s.lo == bits<2>(0)"),
        "W0818",
        &["row `inv/base`"],
    );
    // True at the start (init is strengthened) and not kept by the first clock.
    let src = edit(
        &with_inv("s.phase or s.lo == bits<2>(0)"),
        "s.acc == bits<4>(0)\n",
        "s.acc == bits<4>(0) and s.lo == bits<2>(0)\n",
    );
    refused(
        &src,
        "W0818",
        &["row `inv/step`", "inputs[1]:", "strengthen `inv`"],
    );
}

#[test]
fn an_initial_state_outside_the_specification_invariant_is_w0818() {
    let src = edit(
        TWO_CLOCK,
        "  machine AccCarry:\n    state  AccState\n    inputs AccIn\n    init   acc_init\n    step   acc_step\n",
        "  model small(a: AccState) -> Bool = a.acc != bits<4>(0)\n\n  machine AccCarry:\n    state  AccState\n    inputs AccIn\n    init   acc_init\n    step   acc_step\n    inv    small\n",
    );
    refused(&src, "W0818", &["init: A.inv"]);
    // True at the start, but the boundary does not promise it: obligation (e).
    let src = edit(&src, "a.acc != bits<4>(0)", "a.acc != bits<4>(15)");
    refused(&src, "W0818", &["refine (e)"]);
}

// --------------------------------------------------------------- vacuity, control --

#[test]
fn an_invariant_that_is_never_true_is_w0820() {
    refused(&with_inv("false"), "W0820", &["vacuous claim"]);
}

#[test]
fn a_clock_count_no_input_selects_is_w0820_and_reported_before_the_refutation() {
    let src = edit(
        TWO_CLOCK,
        "model always2(a: AccState, i1: AccIn, i2: AccIn) -> Bool = true",
        "model always2(a: AccState, i1: AccIn, i2: AccIn) -> Bool = false",
    );
    refused(&src, "W0820", &["unreachable clock count"]);
}

#[test]
fn a_conjunct_no_sabotage_can_make_fail_is_w0820() {
    refused(
        &with_inv("not ((s.c2 and s.cy) and ((not s.c2) and s.phase))"),
        "W0820",
        &["control did not fire: unreachable conjunct"],
    );
}

// -------------------------------------------------------------- budgets and sizes --

#[test]
fn an_exhausted_budget_is_w0819_and_never_a_pass() {
    let mut limits = DischargeLimits::default();
    limits.hw.max_check_work = 1;
    let d = run_with(TWO_CLOCK, "acc_two_clock", &limits).unwrap_err();
    expect(&d, "W0819", &["no verdict"]);
    let mut limits = DischargeLimits::default();
    limits.hw.max_refine_ands = 10;
    let d = run_with(TWO_CLOCK, "acc_two_clock", &limits).unwrap_err();
    expect(&d, "W0819", &[]);
}

#[test]
fn the_input_bit_limit_applies_to_the_flat_lowering_path() {
    // One step of the implementation: 11 state bits and 5 input bits make 16.
    let mut limits = DischargeLimits::default();
    limits.blast.max_input_bits = Some(15);
    let d = run_with(TWO_CLOCK, "acc_two_clock", &limits).unwrap_err();
    expect(&d, "W0813", &["input bits", "AccCarry2", "16", "15"]);
    limits.blast.max_input_bits = Some(16);
    assert!(run_with(TWO_CLOCK, "acc_two_clock", &limits).is_ok());
    // The refine obligation: 11 state bits + 2 x 5 input bits.
    limits.max_free_bits = 20;
    let d = run_with(TWO_CLOCK, "acc_two_clock", &limits).unwrap_err();
    expect(&d, "W0813", &["21 free bits"]);
}

#[test]
fn a_limit_above_its_ceiling_is_refused_not_clamped() {
    let mut limits = DischargeLimits::default();
    limits.blast.max_input_bits = Some(513);
    let d = run_with(TWO_CLOCK, "acc_two_clock", &limits).unwrap_err();
    expect(&d, "W0813", &[]);
    let limits = DischargeLimits {
        max_free_bits: 4096,
        ..DischargeLimits::default()
    };
    let d = run_with(TWO_CLOCK, "acc_two_clock", &limits).unwrap_err();
    expect(&d, "W0813", &["above its ceiling"]);
    let mut limits = DischargeLimits::default();
    limits.hw.max_conflicts = u64::MAX;
    let d = run_with(TWO_CLOCK, "acc_two_clock", &limits).unwrap_err();
    expect(&d, "W0819", &[]);
    // A lowering budget too small for any model is W0813, under the model's name.
    let mut limits = DischargeLimits::default();
    limits.blast.max_lower_nodes = 3;
    let d = run_with(TWO_CLOCK, "acc_two_clock", &limits).unwrap_err();
    expect(&d, "W0813", &["acc2_step"]);
}

/// A machine whose `step` makes a tuple of five copies of its state.
fn wide() -> String {
    let fields: Vec<String> = (0..15).map(|i| format!("f{i}: Bits<15>")).collect();
    format!(
        "warrant wide v1 profile machine\n  record S({})\n  record E(en: Bool)\n\n  model step(s: S, e: E) -> S = (s, s, s, s, s).0\n  model init(s: S) -> Bool = true\n  model wire(s: S) -> S = s\n\n  machine M:\n    state S\n    inputs E\n    init init\n    step step\n\n  machine N:\n    state S\n    inputs E\n    init init\n    step step\n\n  refines same:\n    impl M\n    spec N\n    abs wire\n    steps 1\n",
        fields.join(", ")
    )
}

#[test]
fn an_intermediate_aggregate_over_1024_leaf_bits_is_w0812_naming_the_model() {
    let d = run_with(&wide(), "same", &DischargeLimits::default()).unwrap_err();
    expect(&d, "W0812", &["step"]);
}

#[test]
fn a_document_that_does_not_parse_or_check_or_has_no_such_claim_is_refused() {
    refused("warrant x v1 profile machine\n  machine\n", "syntax", &[]);
    let d = run_with(TWO_CLOCK, "nope", &DischargeLimits::default()).unwrap_err();
    expect(&d, "W0821", &["no such refines claim"]);
}

#[test]
fn a_document_model_with_the_reserved_conjunct_name_is_refused() {
    let src = edit(
        TWO_CLOCK,
        "  model acc2_abs",
        "  model not_phase__boundary_conjunct0(s: Acc2State) -> Bool = true\n  model acc2_abs",
    );
    refused(&src, "W0821", &["reserved"]);
}

// ----------------------------------------------------------- the second witness --

/// A second engine that answers for another document: the evaluator of `source`. Offered as
/// the witness of a claim it disagrees with, it is what a wrong lowering looks like.
struct Other {
    source: String,
}

impl Other {
    fn ask<R>(
        &self,
        f: impl FnOnce(&Judge<'_, '_, '_>) -> Result<R, Failure>,
    ) -> Result<R, Failure> {
        let limits = DischargeLimits::default();
        with_document(self.source.as_bytes(), |file, checked| {
            let mut answer = None;
            let prepared = with_prepared(file, checked, "acc_two_clock", &limits, |p| {
                answer = Some(f(&Judge::new(p)));
                Ok(())
            });
            prepared.ok().and(answer)
        })
        .ok()
        .flatten()
        .unwrap_or_else(|| Err(Failure::Internal("no witness".to_string())))
    }
}

impl Replay for Other {
    fn run(&self, s: &[bool], is: &[Vec<bool>]) -> Result<ClockRun, Failure> {
        self.ask(|j| j.run(s, is))
    }
    fn init(&self, s: &[bool]) -> Result<bool, Failure> {
        self.ask(|j| j.init(s))
    }
    fn name(&self) -> &str {
        "another document's evaluator"
    }
}

fn with_witness(claim_source: &str, witness_source: &str) -> Diagnostic {
    let witness = witness_source.to_string();
    let hook: Box<WitnessHook> = Box::new(move |_| {
        Box::new(Other {
            source: witness.clone(),
        })
    });
    discharge_document_with(
        claim_source.as_bytes(),
        "acc_two_clock",
        &DischargeLimits::default(),
        Some(&*hook),
    )
    .unwrap_err()
}

#[test]
fn a_model_the_evaluator_disagrees_with_is_w0821_and_never_a_verdict() {
    let wrong = edit(
        TWO_CLOCK,
        "zext<3>(s.hib) + (if s.c2 then bits<3>(1) else bits<3>(0)))",
        "zext<3>(s.hib))",
    );
    // The circuit (of the wrong document) is SAT; the witness (the right one) says no.
    let d = with_witness(&wrong, TWO_CLOCK);
    expect(&d, "W0821", &["lowering disagrees with evaluator"]);
    // And the other way round, on a claim that holds: its controls do not replay.
    let d = with_witness(TWO_CLOCK, &wrong);
    expect(&d, "W0821", &["lowering disagrees with evaluator"]);
}

#[test]
fn the_bits_of_a_value_go_both_ways() {
    use warrant_machine::value::{encode, flat};
    let records = Default::default();
    let ty = coding_adventures_warrant_grammar::checker::Type::Tuple(vec![
        coding_adventures_warrant_grammar::checker::Type::Bool,
        coding_adventures_warrant_grammar::checker::Type::Bits(3),
    ]);
    let bits = [true, false, true, true];
    let mut rest = &bits[..];
    let v = encode(&records, &ty, &mut rest).unwrap();
    assert!(rest.is_empty());
    assert_eq!(flat(&v).unwrap(), bits);
    // Too few bits, a type or a value outside the hardware fragment.
    assert!(encode(&records, &ty, &mut &bits[..2]).is_none());
    let nat = coding_adventures_warrant_grammar::checker::Type::Nat;
    assert!(encode(&records, &nat, &mut &bits[..]).is_none());
    let adt = coding_adventures_warrant_grammar::checker::Type::Adt("R".to_string());
    assert!(encode(&records, &adt, &mut &bits[..]).is_none());
    assert!(flat(&EvalValue::Nat(1)).is_none());
}

#[test]
fn a_one_clock_claim_with_the_default_rows_is_refuted_by_name() {
    // The implementation does not wrap: from n = 2 it reaches 3, which the specification
    // never does.
    let src = edit(COUNTER, "  machine Impl:\n    state C\n    inputs E\n    init init\n    step step\n    inv in_range\n", "  model up(s: C, e: E) -> C = if e.en then C(s.n + bits<2>(1)) else s\n\n  machine Impl:\n    state C\n    inputs E\n    init init\n    step up\n");
    let d = run_with(&src, "same", &DischargeLimits::default()).unwrap_err();
    expect(
        &d,
        "W0818",
        &["refine (c): abs differs at clock 1", "inputs[1]: en=1"],
    );
}

#[test]
fn a_source_that_fails_any_front_end_stage_is_refused() {
    let limits = DischargeLimits::default();
    for source in [
        &b"\xff\xfe"[..],
        b"warrant x v1 profile machine\n\tmodel t(a: Bool) -> Bool = a\n",
        b"warrant x v1 profile machine\n  model t(a: Bool) -> = a\n",
    ] {
        let d = discharge_document(source, "c", &limits).unwrap_err();
        expect(&d, "syntax", &[]);
    }
    let d = discharge_document(
        b"warrant x v1 profile machine\n  model t(a: Bool) -> Bool = b\n",
        "c",
        &limits,
    )
    .unwrap_err();
    assert!(d.code.starts_with('W'), "{d}");
}

// ------------------------------------------------------- what the rows rest on --

#[test]
fn every_row_names_the_digest_of_the_bytes_it_was_discharged_from() {
    for (source, name) in [(TWO_CLOCK, "acc_two_clock"), (COUNTER, "same")] {
        let sha = coding_adventures_sha256::sha256_hex(source.as_bytes());
        let want = format!("warrant:{sha}");
        let r = run_with(source, name, &DischargeLimits::default()).unwrap();
        for row in &r.rows {
            assert_eq!(row.netlist, want, "{}", row.id);
            assert_eq!(row.module_sha, want, "{}", row.id);
        }
    }
}

/// Which sabotage fires is part of the evidence: it is pinned, so that a candidate that stops
/// firing, or a list that loses the backend mutants, is seen.
#[test]
fn each_row_names_the_sabotage_that_fired() {
    let two = run(TWO_CLOCK).unwrap();
    assert_eq!(
        two.controls,
        [
            "M-warrant-constant-low-bit-flipped",
            "M-warrant-add-drops-top-carry"
        ]
    );
    assert_eq!(
        two.rows.iter().map(|r| r.control_index).collect::<Vec<_>>(),
        [Some(10), Some(0)]
    );
    let counter = run_with(COUNTER, "same", &DischargeLimits::default()).unwrap();
    assert_eq!(
        counter.controls,
        [
            "M-warrant-init-freed",
            "M-warrant-mux-swaps-arms",
            "M-warrant-constant-low-bit-flipped",
            "M-warrant-add-drops-top-carry"
        ]
    );
    assert_eq!(
        counter
            .rows
            .iter()
            .map(|r| r.control_index)
            .collect::<Vec<_>>(),
        [Some(13), Some(3), Some(10), Some(0)]
    );
}

// ------------------------------------------------------------- vacuous text --

#[test]
fn a_conjunct_that_is_true_in_every_state_is_w0820() {
    for (body, name) in [
        ("(s.lo == s.lo)", "inv conjunct 0"),
        ("(s.phase or s.lo == bits<2>(0)) and true", "inv conjunct 1"),
        ("(s.phase or (not s.phase))", "inv conjunct 0"),
    ] {
        refused(&with_inv(body), "W0820", &[name, "true in every state"]);
    }
    let src = edit(
        TWO_CLOCK,
        "model not_phase(s: Acc2State) -> Bool = not s.phase",
        "model not_phase(s: Acc2State) -> Bool = (not s.phase) and (s.lo == s.lo)",
    );
    refused(
        &src,
        "W0820",
        &["boundary not_phase.1", "true in every state"],
    );
}

/// COUNTER with the specification's `init` true everywhere and no `inv` on the specification.
fn anything_initial() -> String {
    let src = edit(
        COUNTER,
        "model init(s: C) -> Bool = s.n == bits<2>(0)",
        "model init(s: C) -> Bool = s.n == bits<2>(0)\n  model anything(s: C) -> Bool = true",
    );
    edit(
        &src,
        "    init init\n    step step\n    inv in_range\n\n  machine Impl:",
        "    init anything\n    step step\n\n  machine Impl:",
    )
}

#[test]
fn an_init_row_with_nothing_to_check_is_w0820_and_says_why() {
    let limits = DischargeLimits::default();
    let d = run_with(&anything_initial(), "same", &limits).unwrap_err();
    expect(&d, "W0820", &["the `init` row has nothing to check"]);
    // A boundary gives the row something to conclude, and it is then discharged.
    let src = edit(
        &anything_initial(),
        "    steps 1\n",
        "    steps 1\n    boundary in_range\n",
    );
    assert_eq!(run_with(&src, "same", &limits).unwrap().rung, Rung::Checked);
}

#[test]
fn one_model_may_be_both_the_boundary_and_the_invariant() {
    let src = edit(
        COUNTER,
        "    steps 1\n",
        "    steps 1\n    boundary in_range\n",
    );
    let r = run_with(&src, "same", &DischargeLimits::default()).unwrap();
    assert_eq!(r.rows.len(), 4);
    assert_eq!(r.rung, Rung::Checked);
}

// ------------------------------------------------------------ warrant paths --

#[test]
fn an_output_wrong_only_at_the_second_clock_is_w0818_at_d() {
    let src = edit(
        TWO_CLOCK,
        "model obs2(a: AccState, i1: AccIn) -> Acc2Out = Acc2Out(true, a.acc)",
        "model obs2(a: AccState, i1: AccIn) -> Acc2Out = Acc2Out(true, a.acc + bits<4>(1))",
    );
    refused(&src, "W0818", &["refine (d): out differs at clock 2"]);
}

/// The two clock counts name different operands for the specification. Using the row of one
/// count for the other refutes a claim that holds, or accepts one that does not.
#[test]
fn each_clock_count_has_its_own_specification_input() {
    // Under `done 1` (no add) and only there, the operand's `add` bit may be written false.
    let src = edit(
        TWO_CLOCK,
        "model ext1(i1: AccIn) -> AccIn = i1",
        "model ext1(i1: AccIn) -> AccIn = AccIn(false, i1.b)",
    );
    assert_eq!(run(&src).unwrap().rung, Rung::Checked);
    // The second clock's operand instead of the first one's: only the `c = 2` row is wrong.
    let src = edit(
        TWO_CLOCK,
        "model ext2(i1: AccIn, i2: AccIn) -> AccIn = i1",
        "model ext2(i1: AccIn, i2: AccIn) -> AccIn = i2",
    );
    refused(&src, "W0818", &["refine (c)"]);
}

#[test]
fn an_inv_row_on_the_claim_is_the_invariant_of_the_claim() {
    // The machine declares none, the claim declares one that is false at the start.
    let src = edit(
        TWO_CLOCK,
        "  machine AccCarry2:",
        "  model keeps(s: Acc2State) -> Bool = s.cy\n\n  machine AccCarry2:",
    );
    let src = edit(
        &src,
        "    boundary not_phase\n",
        "    boundary not_phase\n    inv keeps\n",
    );
    refused(&src, "W0818", &["row `inv/base`"]);
}

#[test]
fn every_invariant_conjunct_is_an_obligation() {
    // The first conjunct is an invariant; the second is not kept from 1 to 2.
    let src = edit(
        COUNTER,
        "  machine Spec:",
        "  model both(s: C) -> Bool = s.n != bits<2>(3) and s.n != bits<2>(2)\n\n  machine Spec:",
    );
    let src = edit(
        &src,
        "    inv in_range\n\n  model wire",
        "    inv both\n\n  model wire",
    );
    let d = run_with(&src, "same", &DischargeLimits::default()).unwrap_err();
    expect(&d, "W0818", &["row `inv/step`", "inv.1"]);
}

/// What gives the `init` row something to conclude: each of the three arms on its own.
#[test]
fn each_conclusion_of_the_init_row_is_enough_and_a_constant_one_is_not() {
    let limits = DischargeLimits::default();
    let spec = "    init init\n    step step\n    inv in_range\n\n  machine Impl:";
    let anything = "  model anything(s: C) -> Bool = true\n\n  machine Spec:";
    let with_spec = |rows: &str| {
        let src = edit(COUNTER, "  machine Spec:", anything);
        edit(&src, spec, &format!("    {rows}\n\n  machine Impl:"))
    };
    // `A.inv` is there and cannot fail, `A.init` neither: nothing to check.
    let src = with_spec("init anything\n    step step\n    inv anything");
    let d = run_with(&src, "same", &limits).unwrap_err();
    expect(&d, "W0820", &["the `init` row has nothing to check"]);
    // An `A.inv` that could fail is a conclusion, and so is an `A.init` that could.
    for rows in [
        "init anything\n    step step\n    inv in_range",
        "init init\n    step step",
    ] {
        let r = run_with(&with_spec(rows), "same", &limits).unwrap();
        assert_eq!(r.rung, Rung::Checked, "{rows}");
    }
}
