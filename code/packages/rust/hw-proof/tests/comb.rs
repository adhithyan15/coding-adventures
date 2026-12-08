//! `comb-equiv` (VER18 5.1): the adder and the mux, holds / fails / calibrated.

mod common;
use common::*;
use hw_proof::mutate::{apply, catalogue};
use hw_proof::{calibrate, prove, rung_of, Claim, Code, Failure, Limits, Rung};

fn adder_claim<'a>(spec: &'a AdderSpec) -> Claim<'a> {
    Claim::comb("gate/t/adder", "adder spec v1", spec)
}

#[test]
fn a_four_bit_adder_holds_with_a_checked_drat_and_enumeration_agrees() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = adder_claim(&spec).with_native(adder_native(4));
    let report = prove(&claim, &net, &Limits::default()).expect("the adder holds");
    assert_eq!(report.rows.len(), 2);
    let (miter, exhaustive) = (&report.rows[0], &report.rows[1]);
    assert_eq!(miter.id, "gate/t/adder/miter");
    assert_eq!(exhaustive.id, "gate/t/adder/exhaustive");
    assert_eq!(rung_of(miter), Rung::Checked);
    assert_eq!(rung_of(exhaustive), Rung::Exhaustive);
    assert_eq!(exhaustive.domain, "full");
    assert_eq!(exhaustive.cases, Some(512), "2^9 patterns: a, b, cin");
    assert!(miter.ands.unwrap() > 0 && miter.vars.unwrap() > 0 && miter.clauses.unwrap() > 0);
    // Not collapsed: the netlist adder is built differently from the specification's.
    assert_eq!(miter.label, hw_proof::labels::LABEL_SAT_DRAT);
    // The uncommitted evidence is real: a certificate, work done, within the budget.
    let ev = &report.uncommitted.evidence;
    assert_eq!(ev.certificate.len(), 64);
    assert!(ev.check_work > 0 && ev.check_work <= Limits::ROUTE.max_check_work);
    assert!(ev.conflicts <= Limits::ROUTE.max_conflicts);
    let cal = report.calibration.expect("9 bits are enumerable");
    assert_eq!((cal.cases, cal.control_failing > 0), (512, true));
    assert!(report.uncommitted.control.starts_with("M-"));
}

#[test]
fn every_single_mutation_of_the_adder_is_judged_like_the_ground_truth() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let mutations = catalogue(&net, 256);
    assert!(
        mutations.len() > 30,
        "a 4-bit adder has plenty of candidates"
    );
    let (mut caught, mut equivalent) = (0, 0);
    for m in &mutations {
        let mutant = apply(&net, m).expect("a netlist edit");
        let truth = adder_is_correct(&mutant, 4);
        match prove(&adder_claim(&spec), &mutant, &Limits::default()) {
            Ok(_) => {
                assert!(
                    truth,
                    "{m:?}: proved a netlist that enumeration says is wrong"
                );
                equivalent += 1;
            }
            Err(Failure::Counterexample(c)) => {
                assert!(
                    !truth,
                    "{m:?}: reported a counterexample for a correct netlist"
                );
                caught += 1;
                // The counterexample is a REAL disagreement, checked here independently of the
                // crate's own replay: the netlist's output differs from a + b + cin.
                let o = impl_outputs(&mutant, &c.i, &[]);
                let want = field(&c.i, 0, 4) + field(&c.i, 4, 4) + field(&c.i, 8, 1);
                assert!(
                    field(&o, 0, 4) != want & 15 || field(&o, 4, 1) != want >> 4,
                    "{m:?}: {c:?} does not actually disagree"
                );
                assert!(!c.groups.is_empty());
            }
            Err(Failure::Finding {
                code: Code::Hw06, ..
            }) => {
                // A mutant that is wrong everywhere or nowhere can leave the engine no control
                // (every candidate of the mutant is itself caught... fail closed, never a pass).
                assert!(
                    truth,
                    "{m:?}: a failed control must not hide a wrong netlist"
                );
            }
            Err(e) => panic!("{m:?}: unexpected {e}"),
        }
    }
    assert!(caught > 20, "most mutations are caught ({caught})");
    println!(
        "caught {caught}, equivalent {equivalent}, of {}",
        mutations.len()
    );
}

#[test]
fn a_wrong_specification_is_a_counterexample() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: true };
    let err = prove(&adder_claim(&spec), &net, &Limits::default()).unwrap_err();
    assert_eq!(err.code(), Some(Code::Hw03));
    let Failure::Counterexample(c) = err else {
        panic!()
    };
    assert_eq!(c.claim, "gate/t/adder");
    assert!(c.s.is_empty());
    assert!(!c.groups.is_empty());
    assert!(format!("{}", Failure::Counterexample(c))
        .starts_with("HW03: counterexample for gate/t/adder"));
}

#[test]
fn a_mux_holds_and_transposed_operands_are_caught() {
    let net = mux(4);
    let claim = || Claim::comb("gate/t/mux", "mux spec", &MuxSpec);
    prove(&claim(), &net, &Limits::default()).expect("the mux holds");

    // Transpose the operands of one MUX2 cell (A <-> B): caught, and the counterexample is a
    // point where A != B and the select picks the swapped bit.
    let m = hw_proof::Mutation::MuxSwap { cell: 0 };
    let bad = apply(&net, &m).unwrap();
    let Failure::Counterexample(c) = prove(&claim(), &bad, &Limits::default()).unwrap_err() else {
        panic!("a transposed mux must be a counterexample")
    };
    let (a, b) = (field(&c.i, 0, 4), field(&c.i, 4, 4));
    assert_ne!(
        a & 1,
        b & 1,
        "bit 0 is the transposed one, so A and B differ there"
    );

    // The same bug built into the netlist from the start (operands passed in the wrong order).
    let mut bl = hnl_builder::NetlistBuilder::new("mux");
    let a = bl.input("a", 4);
    let x = bl.input("b", 4);
    let s = bl.input_bit("s");
    let y = bl.mux_bus(&x, &a, s);
    bl.output_bus("y", &y);
    let wrong = flat(bl.finish().unwrap());
    assert_eq!(
        prove(&claim(), &wrong, &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw03)
    );
}

#[test]
fn calibration_runs_both_engines_and_they_agree() {
    let net = adder(3);
    let spec = AdderSpec { w: 3, bug: false };
    let cal = calibrate(&adder_claim(&spec), &net, &Limits::default()).unwrap();
    assert_eq!(cal.cases, 1 << 7);
    assert!(cal.control_failing >= 1);
    // Too big to enumerate: nothing to calibrate against.
    let small = Limits {
        enum_bits: 4,
        ..Limits::default()
    };
    assert_eq!(
        calibrate(&adder_claim(&spec), &net, &small)
            .unwrap_err()
            .code(),
        Some(Code::Hw01)
    );
}

#[test]
fn a_wide_adder_is_sat_proved_without_enumeration() {
    // 16 bits: 33 AIG input bits, above MAX_ENUM_BITS, so only the SAT path exists and the
    // controls carry the weight (VER18 7.4).
    let net = adder(16);
    let spec = AdderSpec { w: 16, bug: false };
    let r = prove(
        &Claim::comb("gate/t/add16", "adder spec", &spec),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(r.rows.len(), 1);
    assert!(r.calibration.is_none());
    assert_eq!(r.rows[0].conj_controls, Some((2, 2)));
}

#[test]
fn without_a_native_form_there_is_no_full_domain_row() {
    // VER18 7.5: the `domain: full` label says "checked against a native function". A claim
    // without one still enumerates (calibration), but only the `/miter` row is emitted.
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let report = prove(&adder_claim(&spec), &net, &Limits::default()).unwrap();
    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.rows[0].id, "gate/t/adder/miter");
    assert_eq!(
        report.calibration.expect("calibration still ran").cases,
        512
    );
    assert!(report.rows.iter().all(|r| r.domain != "full"));
}
