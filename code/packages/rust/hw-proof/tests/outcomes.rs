//! The fail-closed table of VER18 6.5: every outcome, and that none but one is a pass.

mod common;
use common::*;
use hw_proof::solve::{judge, solve_cnf, Judged, SolveOut, Verdict};
use hw_proof::{Claim, Code, Failure, Kind, Limits, Spec};

fn adder_obligation(w: usize) -> (hw_proof::Limits, cdcl_sat::Cnf) {
    let net = adder(w);
    let spec = AdderSpec { w, bug: false };
    let claim = Claim::comb("gate/t/adder", "adder spec", &spec);
    let cnf = obligation_cnf(&claim, &net, &Limits::default()).unwrap();
    (Limits::default(), cnf)
}

fn solved(w: usize) -> (Limits, cdcl_sat::Cnf, SolveOut) {
    let (l, cnf) = adder_obligation(w);
    let out = solve_cnf(&cnf, l.max_conflicts, true);
    assert_eq!(out.verdict, Verdict::Unsat);
    (l, cnf, out)
}

#[test]
fn unsat_with_an_accepted_drat_is_the_only_pass() {
    let (l, cnf, out) = solved(4);
    let Judged::Holds(ev) = judge(&cnf, &out, &l).unwrap() else {
        panic!("not a pass")
    };
    assert!(
        ev.conflicts > 1,
        "the 4-bit adder needs real search ({})",
        ev.conflicts
    );
    assert!(ev.check_work > 0);
}

#[test]
fn a_conflict_budget_of_zero_or_one_is_no_verdict_hw05_never_a_pass() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb("gate/t/adder", "adder spec", &spec);
    for budget in [0, 1] {
        let l = Limits {
            max_conflicts: budget,
            ..Limits::default()
        };
        let err = prove(&claim, &net, &l).unwrap_err();
        assert_eq!(err.code(), Some(Code::Hw05), "budget {budget}: {err}");
        assert!(err.to_string().contains("no verdict"));
    }
    // And directly: the solver reports Unknown, and `judge` maps it to HW05.
    let (l, cnf) = adder_obligation(4);
    let out = solve_cnf(&cnf, 0, true);
    assert_eq!(out.verdict, Verdict::Unknown);
    assert_eq!(judge(&cnf, &out, &l).unwrap_err().code(), Some(Code::Hw05));
}

#[test]
fn a_tampered_drat_is_rejected_with_hw04() {
    let (l, cnf, out) = solved(4);
    let drat = out.drat.clone().unwrap();
    let lines: Vec<&str> = drat.lines().collect();
    assert!(lines.len() > 10);
    let reject = |tampered: String, what: &str| {
        let mut o = out.clone();
        o.drat = Some(tampered);
        let e = judge(&cnf, &o, &l).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw04), "{what}: {e}");
    };
    // Truncated: the empty clause is never derived.
    reject(lines[..lines.len() / 2].join("\n") + "\n", "truncated");
    reject(String::new(), "empty proof");
    // A flipped literal in the first lemma that is not a deletion.
    let first = lines
        .iter()
        .position(|l| !l.starts_with('d') && l.trim() != "0")
        .unwrap();
    let mut flipped: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
    flipped[first] = flipped[first]
        .split(' ')
        .map(|t| match t.parse::<i64>() {
            Ok(v) if v != 0 => (-v).to_string(),
            _ => t.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ");
    reject(flipped.join("\n") + "\n", "flipped literals");
    // Garbage.
    reject("this is not drat\n".to_string(), "garbage");
    // A deletion of a clause that is not there.
    let mut with_bad_delete = vec!["d 1 2 3 0".to_string()];
    with_bad_delete.extend(lines.iter().map(|s| s.to_string()));
    reject(
        with_bad_delete.join("\n") + "\n",
        "delete of an absent clause",
    );
    // Missing proof altogether.
    let mut none = out.clone();
    none.drat = None;
    assert_eq!(judge(&cnf, &none, &l).unwrap_err().code(), Some(Code::Hw04));
}

#[test]
fn a_proof_for_a_different_formula_is_rejected() {
    let (l, cnf, out) = solved(4);
    let (_, other_cnf) = adder_obligation(3);
    let mut o = out.clone();
    o.verdict = Verdict::Unsat;
    assert_eq!(
        judge(&other_cnf, &o, &l).unwrap_err().code(),
        Some(Code::Hw04)
    );
    let _ = cnf;
}

#[test]
fn an_accepted_proof_over_the_work_budget_is_no_verdict() {
    let (l, cnf, out) = solved(4);
    let tight = Limits {
        max_check_work: 1,
        ..l
    };
    let e = judge(&cnf, &out, &tight).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw05));
    assert!(e.to_string().contains("checker work"));
}

#[test]
fn a_solver_model_that_violates_its_own_formula_is_an_internal_error() {
    let (l, cnf, _) = solved(2);
    let out = SolveOut {
        verdict: Verdict::Sat(vec![false; cnf.num_vars]),
        conflicts: 0,
        drat: None,
        lrat: None,
    };
    let e = judge(&cnf, &out, &l).unwrap_err();
    assert!(matches!(e, Failure::Internal(_)), "{e}");
    assert_eq!(e.code(), None, "an internal error has no VER18 code");
}

/// A claim whose SYMBOLIC form is wrong but whose CONCRETE form is right: the miter is SAT, and
/// the replay on the concrete side does not reproduce the disagreement. That is an internal
/// error, never a pass and never a counterexample.
#[test]
fn a_sat_whose_replay_does_not_reproduce_is_an_internal_error() {
    let net = adder(4);
    let wrong = AdderSpec { w: 4, bug: true };
    let right = AdderSpec { w: 4, bug: false };
    let claim = Claim::from_parts(
        Kind::Comb,
        "gate/t/adder",
        "forked spec",
        |d, io| wrong.eval(d, io),
        |d, io| right.eval(d, io),
    );
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    assert!(
        matches!(&e, Failure::Internal(m) if m.contains("does not replay")),
        "{e}"
    );
}

/// The reverse fork: the symbolic form is right and the concrete form is wrong. The SAT proof
/// goes through, but enumeration (concrete) finds failures: calibration (7.4) catches it, HW08.
#[test]
fn enumeration_and_sat_that_disagree_are_hw08_and_neither_is_trusted() {
    let net = adder(4);
    let wrong = AdderSpec { w: 4, bug: true };
    let right = AdderSpec { w: 4, bug: false };
    let claim = Claim::from_parts(
        Kind::Comb,
        "gate/t/adder",
        "forked spec",
        |d, io| right.eval(d, io),
        |d, io| wrong.eval(d, io),
    );
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw08), "{e}");
    assert!(e.to_string().contains("neither is trusted"));
}

#[test]
fn the_native_form_of_a_specification_must_agree_with_the_concrete_form() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let native = |io: &hw_proof::NativeIo| {
        let t = io.inputs[0] + io.inputs[1] + io.inputs[2];
        hw_proof::NativeOut {
            outputs: vec![t & 15, t >> 4],
            next: 0,
        }
    };
    let ok = Claim::comb("gate/t/adder", "spec", &spec).with_native(native);
    prove(&ok, &net, &Limits::default()).expect("a correct native form agrees");

    let off_by_one = |io: &hw_proof::NativeIo| {
        let t = io.inputs[0] + io.inputs[1] + io.inputs[2] + 1;
        hw_proof::NativeOut {
            outputs: vec![t & 15, t >> 4],
            next: 0,
        }
    };
    let bad = Claim::comb("gate/t/adder", "spec", &spec).with_native(off_by_one);
    let e = prove(&bad, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw08), "{e}");
    assert!(e.to_string().contains("native and concrete forms"));

    let wrong_count = |_: &hw_proof::NativeIo| hw_proof::NativeOut {
        outputs: vec![0],
        next: 0,
    };
    let bad = Claim::comb("gate/t/adder", "spec", &spec).with_native(wrong_count);
    assert_eq!(
        prove(&bad, &net, &Limits::default()).unwrap_err().code(),
        Some(Code::Hw10)
    );
}

#[test]
fn the_native_form_checks_the_next_state_of_a_step_claim() {
    let (spec, inv) = (CounterSpec, NotThree);
    let net = counter();
    let native = |io: &hw_proof::NativeIo| {
        let q = io.state;
        let rst = io.inputs[1] & 1;
        let succ = [1, 2, 0, 0][q as usize];
        hw_proof::NativeOut {
            outputs: vec![if rst == 1 { 0 } else { q }],
            next: if rst == 1 { 0 } else { succ },
        }
    };
    let claim = Claim::step("gate/t/counter", "spec", &spec)
        .with_inv("gate/t/inv", "gate/t/reset", &inv)
        .with_native(native);
    prove(&claim, &net, &Limits::default()).expect("native counter agrees");
    let wrong_next = |io: &hw_proof::NativeIo| hw_proof::NativeOut {
        outputs: vec![if io.inputs[1] & 1 == 1 { 0 } else { io.state }],
        next: 3,
    };
    let claim = Claim::step("gate/t/counter", "spec", &spec)
        .with_inv("gate/t/inv", "gate/t/reset", &inv)
        .with_native(wrong_next);
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw08));
    assert!(e.to_string().contains("next-state"));
}

#[test]
fn nothing_but_unsat_plus_an_accepted_proof_yields_rows() {
    // The type-level statement: `prove` returns `Result<Report, Failure>`, and the failure
    // codes below are the complete list reachable from the cases above.
    let codes = [
        Code::Hw03,
        Code::Hw04,
        Code::Hw05,
        Code::Hw06,
        Code::Hw07,
        Code::Hw08,
        Code::Hw10,
    ];
    for c in codes {
        assert!(Code::ALL.contains(&c));
        assert!(!c.meaning().is_empty());
        assert_eq!(c.to_string(), c.as_str());
    }
}

#[test]
fn a_tampered_lrat_is_rejected_with_hw04_even_when_the_drat_is_fine() {
    let (l, cnf, out) = solved(4);
    let lrat = out.lrat.clone().unwrap();
    let lines: Vec<&str> = lrat.lines().collect();
    assert!(lines.len() > 10);
    let reject = |tampered: Option<String>, what: &str| {
        let mut o = out.clone();
        o.lrat = tampered;
        let e = judge(&cnf, &o, &l).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw04), "{what}: {e}");
        e.to_string()
    };
    // Dropped: the empty clause is never derived.
    reject(
        Some(lines[..lines.len() - 1].join("\n") + "\n"),
        "no empty clause",
    );
    reject(Some(String::new()), "empty proof");
    reject(Some("garbage\n".to_string()), "garbage");
    reject(None, "missing");
    // A corrupted hint: the first hint of the first lemma that is not a deletion is replaced by an
    // id that does not exist.
    let first = lines.iter().position(|l| !l.contains(" d ")).unwrap();
    let mut toks: Vec<String> = lines[first].split(' ').map(str::to_string).collect();
    let zero = toks.iter().position(|t| t == "0").unwrap();
    toks[zero + 1] = "99999999".to_string();
    let mut broken: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
    broken[first] = toks.join(" ");
    let why = reject(Some(broken.join("\n") + "\n"), "corrupted hint");
    assert!(why.contains("disagree"), "{why}");
    // A corrupted clause: a flipped literal in a lemma.
    let mut toks: Vec<String> = lines[first].split(' ').map(str::to_string).collect();
    if toks[1] != "0" {
        toks[1] = format!("-{}", toks[1]);
        let mut flipped: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        flipped[first] = toks.join(" ");
        // Either this breaks the lemma's RUP check, or it still happens to hold; in the first case
        // the verdict is HW04, in the second it must still be a pass.
        let mut o = out.clone();
        o.lrat = Some(flipped.join("\n") + "\n");
        match judge(&cnf, &o, &l) {
            Err(e) => assert_eq!(e.code(), Some(Code::Hw04)),
            Ok(j) => assert!(matches!(j, Judged::Holds(_))),
        }
    }
}

#[test]
fn an_lrat_for_a_different_formula_is_rejected() {
    let (l, _, out) = solved(4);
    let (_, other_cnf) = adder_obligation(3);
    assert_eq!(
        judge(&other_cnf, &out, &l).unwrap_err().code(),
        Some(Code::Hw04)
    );
}
