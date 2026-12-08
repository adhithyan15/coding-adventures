//! The review findings of slice 1, each as a test: labels that claim only what was done,
//! citations that must resolve, identifiers that cannot forge a field, foreign edges, live
//! case counts, the independent cycle-model replay, and the HW04/HW05 split.

mod common;
use bit_blaster::aig::Aig;
use bit_blaster::bv::BitVec;
use common::*;
use hnl_aig::import;
use hnl_flat::Machine;
use hw_proof::receipt::Row;
use hw_proof::{
    gen, prove, BvDomain, Claim, Code, Concrete, Job, Kind, Lanes, Limits, Pred, SpecIo, SpecOut,
    Symbolic,
};

/// "The state is always 0": a non-inductive claim about the mod-3 counter (0 steps to 1).
struct IsZero;
impl Pred for IsZero {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let z = d.constant(2, 0);
        d.eq(&io.state, &z)
    }
}

// ------------------------------------------------------------------ F1 --

#[test]
fn a_full_domain_row_needs_a_native_form_and_a_restricted_one_does_not_claim_one() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let plain = prove(
        &Claim::comb("gate/t/a", "s", &spec),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(plain.rows.len(), 1);
    let with = prove(
        &Claim::comb("gate/t/a", "s", &spec).with_native(adder_native(4)),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(with.rows.len(), 2);
    assert_eq!(with.rows[1].domain, "full");
    // A restricted row's label makes no native claim, so it needs none.
    let env = CinZero;
    let r = prove(
        &Claim::comb("gate/t/a", "s", &spec).with_env("gate/t/cin0", &env),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(r.rows.len(), 2);
    assert_eq!(r.rows[1].label, hw_proof::labels::LABEL_ENUM_RESTRICTED);
}

// ------------------------------------------------------------------ F2 --

#[test]
fn gen_refuses_a_claim_under_an_inv_because_its_citations_resolve_to_nothing() {
    let net = counter();
    // The inductive invariant (`!(q1 & q0)`) and a plainly non-inductive one are both refused:
    // slice 1 cannot establish either, so neither may be printed at rung `checked`.
    let (spec, good, bad) = (CounterSpec, NotThree, IsZero);
    for (name, claim) in [
        (
            "good",
            Claim::step("gate/c/counter", "s", &spec).with_inv("gate/c/inv", "gate/c/reset", &good),
        ),
        (
            "non-inductive",
            Claim::step("gate/c/counter", "s", &spec).with_inv("gate/c/inv", "gate/c/reset", &bad),
        ),
    ] {
        // `prove` itself still accepts `with_inv` (the engine's own tests need it) ...
        let jobs = [Job { claim, net: &net }];
        let e = gen("c", &Limits::default(), &jobs).unwrap_err();
        // ... but a receipt is a different matter: HW10, and no text.
        assert_eq!(e.code(), Some(Code::Hw10), "{name}: {e}");
        assert!(e.to_string().contains("not a row of this receipt"), "{e}");
    }
}

#[test]
fn prove_still_accepts_an_inv_for_the_engines_own_tests() {
    let net = counter();
    let (spec, inv) = (CounterSpec, NotThree);
    let claim = Claim::step("gate/c/counter", "s", &spec).with_inv("i", "r", &inv);
    assert!(prove(&claim, &net, &Limits::default()).is_ok());
}

// ------------------------------------------------------------------ F4 --

fn render_with(f: impl Fn(&mut Row)) -> Result<String, hw_proof::Failure> {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let r = prove(
        &Claim::comb("gate/t/a", "s", &spec),
        &net,
        &Limits::default(),
    )
    .unwrap();
    let mut row = r.rows[0].clone();
    f(&mut row);
    row.render()
}

#[test]
fn identifiers_cannot_forge_fields_or_carry_forbidden_words() {
    assert!(render_with(|_| {}).is_ok());
    for bad in [
        "-",
        "---",
        "a,b",
        "a=b",
        "a+b",
        "a b",
        "verified-x",
        "Proved",
        "x/silicon",
    ] {
        for field in 0..5 {
            let e = render_with(|r| match field {
                0 => r.id = bad.to_string(),
                1 => r.module = bad.to_string(),
                2 => r.env = Some(bad.to_string()),
                3 => r.inv = Some(bad.to_string()),
                _ => r.reset = Some(bad.to_string()),
            })
            .unwrap_err();
            assert_eq!(e.code(), Some(Code::Hw10), "{bad:?} in field {field}");
        }
    }
    // A name with dashes among other characters is fine.
    assert!(render_with(|r| r.env = Some("gate/t/env-1_x.y".to_string())).is_ok());
}

#[test]
fn a_claim_id_with_a_forbidden_word_is_refused_by_gen() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let jobs = [Job {
        claim: Claim::comb("gate/t/proved", "s", &spec),
        net: &net,
    }];
    assert_eq!(
        gen("t", &Limits::default(), &jobs).unwrap_err().code(),
        Some(Code::Hw10)
    );
}

// ------------------------------------------------------------------ F5 --

#[test]
fn a_foreign_aig_edge_is_hw10_not_a_panic() {
    let net = xor2();
    let claim = Claim::from_parts(
        Kind::Comb,
        "gate/t/x",
        "s",
        |_d: &mut Symbolic, _io: &SpecIo<BitVec>| {
            let mut other = Aig::new();
            let mut e = other.input();
            for _ in 0..1000 {
                let x = other.input();
                e = other.and(e, x);
            }
            SpecOut {
                outputs: vec![BitVec { bits: vec![e] }],
                next: None,
            }
        },
        |d: &mut Concrete, io: &SpecIo<Lanes>| SpecOut {
            outputs: vec![d.xor(&io.inputs[0], &io.inputs[1])],
            next: None,
        },
    );
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
}

#[test]
fn a_specification_that_adds_free_variables_is_hw10_not_a_pass() {
    // y = a fresh input: existentially quantified, so the miter would be SAT for free if it
    // were not refused. The count of free variables must be exactly inputs plus state.
    let net = xor2();
    let claim = Claim::from_parts(
        Kind::Comb,
        "gate/t/x",
        "s",
        |d: &mut Symbolic, _io: &SpecIo<BitVec>| {
            let e = d.aig_mut().input();
            SpecOut {
                outputs: vec![BitVec { bits: vec![e] }],
                next: None,
            }
        },
        |d: &mut Concrete, io: &SpecIo<Lanes>| SpecOut {
            outputs: vec![d.xor(&io.inputs[0], &io.inputs[1])],
            next: None,
        },
    );
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("free variables"), "{e}");
}

// ------------------------------------------------------------------ F6 --

#[test]
fn a_restricted_row_reports_the_live_case_count() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let env = CinZero;
    let r = prove(
        &Claim::comb("gate/t/a", "s", &spec).with_env("gate/t/cin0", &env),
        &net,
        &Limits::default(),
    )
    .unwrap();
    // 2^9 patterns, half of which have cin = 1.
    assert_eq!(r.rows[1].cases, Some(256));
    assert_eq!(r.calibration.unwrap().cases, 256);
}

// ----------------------------------------------------- cycle-model replay --

#[test]
fn the_cycle_model_agrees_with_the_aig_evaluator_on_every_pattern() {
    // A test-level cross-check of enumeration's evaluator: `hnl_flat::Machine` shares no code
    // with `hnl-aig`, and every input pattern of both designs must give the same outputs.
    for (net, nin, nstate) in [(adder(3), 7usize, 0usize), (counter(), 1, 2)] {
        let cut = import(&net).unwrap();
        let bits = cut.i.len();
        assert_eq!(bits, nin);
        for p in 0..(1u32 << (bits + nstate)) {
            let i: Vec<bool> = (0..bits).map(|k| (p >> k) & 1 == 1).collect();
            let s: Vec<bool> = (0..nstate).map(|k| (p >> (bits + k)) & 1 == 1).collect();
            let want = impl_outputs(&net, &i, &s);
            let mut m = Machine::new(&net).unwrap();
            m.set_state(&s).unwrap();
            // Input vector in port order; a clock bit (counter) reads 0.
            let mut u = Vec::new();
            let mut k = 0;
            for port in &cut.input_ports {
                for b in 0..port.bits.width() {
                    if port.clock_bit == Some(b) {
                        u.push(false);
                    } else {
                        u.push(i[k]);
                        k += 1;
                    }
                }
            }
            assert_eq!(m.outputs(&u).unwrap(), want, "pattern {p}");
        }
    }
}

// --------------------------------------------------------- HW04 and HW05 --

#[test]
fn a_checker_limit_is_hw04_and_the_check_work_budget_is_hw05() {
    use hw_proof::solve::{judge_checked, solve_cnf, CheckResult, Judged};
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb("gate/t/a", "s", &spec);
    let l = Limits::default();
    let cnf = hw_proof::obligation_cnf(&claim, &net, &l).unwrap();
    let out = solve_cnf(&cnf, l.max_conflicts, true);
    let drat = out.drat.clone().unwrap();
    let judged = |r| judge_checked(&cnf, &out, &drat, &l, r);
    // VER18 6.5: rejected or over the checker's own limit -> HW04.
    assert_eq!(
        judged(CheckResult::OverLimit).unwrap_err().code(),
        Some(Code::Hw04)
    );
    assert_eq!(
        judged(CheckResult::Rejected("x".into()))
            .unwrap_err()
            .code(),
        Some(Code::Hw04)
    );
    // Accepted, but above the `check_work` budget -> HW05.
    let tight = Limits {
        max_check_work: 10,
        ..l
    };
    let e = judge_checked(
        &cnf,
        &out,
        &drat,
        &tight,
        CheckResult::Accepted { work: 11 },
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw05));
    assert!(matches!(
        judged(CheckResult::Accepted { work: 10 }),
        Ok(Judged::Holds(_))
    ));
}
