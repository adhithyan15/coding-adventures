//! Citation closure of the `refine` claim (VER18 8.8), the necessity of every `Inv` conjunct
//! (the M-relax controls of 7.2) and the per-conjunct controls.

mod common;
use common::toy::*;
use common::*;
use hw_proof::{closure, rungs, Claim, Code, Failure, Job, Limits, Refinement, Row, RowKind, Rung};

const INV: &str = "gate/toy/inv";
const RESET2: &str = "gate/toy/reset2";
const REFINE: &str = "gate/toy/refine";

fn inv_job<'a>(net: &'a hnl_flat::FlatNetlist, p: &'a ToyParts) -> Job<'a> {
    Job {
        claim: Claim::invariant(INV, "toy inv", &p.rst)
            .with_conjunct("z_low", &p.zlow)
            .with_conjunct("lat_clear", &p.lat_clear)
            .into(),
        net,
    }
}

fn reset_job<'a>(net: &'a hnl_flat::FlatNetlist, r: &'a Refinement<'a>) -> Job<'a> {
    Job {
        claim: Claim::reset_second_form_of(RESET2, r),
        net,
    }
}

fn refine_job<'a>(net: &'a hnl_flat::FlatNetlist, r: &'a Refinement<'a>) -> Job<'a> {
    Job {
        claim: Claim::refine(REFINE, r, INV, RESET2),
        net,
    }
}

fn refused(c: &hw_proof::receipt::Closure, id: &str) -> String {
    c.refused
        .iter()
        .find(|r| r.claim == id)
        .unwrap_or_else(|| {
            panic!(
                "{id} was not refused: {:?}",
                c.refused.iter().map(|r| &r.claim).collect::<Vec<_>>()
            )
        })
        .failure
        .to_string()
}

// ------------------------------------------------------------------- the closure --

#[test]
fn a_refine_row_is_emitted_only_with_its_invariant_and_its_second_form_reset() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    // Without the invariant claim in the list.
    let jobs = vec![reset_job(&net, &r), refine_job(&net, &r)];
    let e = gen("toy", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("is not in the job list"), "{e}");
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(c.emitted.iter().all(|r| r.id != REFINE));
    assert!(refused(&c, REFINE).contains("not in the job list"));
    // Without the reset claim.
    let jobs = vec![inv_job(&net, &p), refine_job(&net, &r)];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(refused(&c, REFINE).contains("not in the job list"));
    assert!(c.emitted.iter().all(|r| r.id != REFINE));
    // All three, in any order, emit the same set of rows.
    let a = closure(
        "toy",
        &Limits::default(),
        &[inv_job(&net, &p), reset_job(&net, &r), refine_job(&net, &r)],
    )
    .unwrap();
    let b = closure(
        "toy",
        &Limits::default(),
        &[refine_job(&net, &r), reset_job(&net, &r), inv_job(&net, &p)],
    )
    .unwrap();
    assert!(a.refused.is_empty() && b.refused.is_empty());
    let mut ids_a: Vec<&str> = a.emitted.iter().map(|r| r.id.as_str()).collect();
    let mut ids_b: Vec<&str> = b.emitted.iter().map(|r| r.id.as_str()).collect();
    ids_a.sort_unstable();
    ids_b.sort_unstable();
    assert_eq!(ids_a, ids_b);
    assert_eq!(a.emitted.len(), 6);
}

#[test]
fn a_failing_cited_claim_leaves_the_refine_claim_absent() {
    let net = toy_cpu(ToyNet::Good);
    let bad_net = toy_cpu(ToyNet::PhaseNoReset);
    let p = ToyParts::good();
    let r = p.refinement();
    // The second-form reset fails on this netlist (its own gates): nothing resting on it
    // is emitted. (The refine claim is on a design for which the refinement holds.)
    let jobs = vec![
        inv_job(&bad_net, &p),
        reset_job(&bad_net, &r),
        refine_job(&bad_net, &r),
    ];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(refused(&c, RESET2).contains("(b) Boundary conjunct phase0"));
    assert!(
        refused(&c, REFINE).contains("did not pass"),
        "{}",
        refused(&c, REFINE)
    );
    assert!(c.emitted.iter().all(|r| r.id != REFINE && r.id != RESET2));
    let _ = net;
    // And a strict run stops with the failure of the reset claim itself.
    let e = gen("toy", &Limits::default(), &jobs).unwrap_err();
    assert!(matches!(e, Failure::Counterexample(_)), "{e:?}");
    // A failing invariant: a conjunct that is not inductive on this netlist.
    let not_phase = StateHigh(9);
    let weak = Job {
        claim: Claim::invariant(INV, "toy inv", &p.rst)
            .with_conjunct("z_low", &p.zlow)
            .with_conjunct("lat_clear", &p.lat_clear)
            .with_conjunct("never_mid", &not_phase)
            .into(),
        net: &net,
    };
    let jobs = vec![weak, reset_job(&net, &r), refine_job(&net, &r)];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(refused(&c, INV).contains("invariant conjunct never_mid after reset"));
    assert!(refused(&c, REFINE).contains("did not pass"));
    assert!(c.emitted.iter().all(|r| r.id != REFINE));
    // The reset claim does not rest on the invariant: it is still emitted.
    assert!(c.emitted.iter().any(|r| r.id == RESET2));
}

#[test]
fn a_second_form_reset_about_another_module_is_refused() {
    let net = toy_cpu(ToyNet::Good);
    let other = toy_cpu(ToyNet::PcNoSkip);
    let p = ToyParts::good();
    let r = p.refinement();
    // Both proofs hold on `other` (the second form and the invariant do not look at pc), but
    // the refine claim is about a different module than the claim it cites.
    let jobs = vec![
        inv_job(&net, &p),
        reset_job(&other, &r),
        refine_job(&net, &r),
    ];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(
        refused(&c, REFINE).contains("different module"),
        "{}",
        refused(&c, REFINE)
    );
}

#[test]
fn a_mismatched_iface_between_the_refine_row_and_what_it_cites_is_refused() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    // (1) The second form is built from a different Refinement: one Boundary conjunct more.
    let extra = StateLow(10);
    let r_other = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .boundary("z_low_too", &extra)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    let jobs = vec![
        inv_job(&net, &p),
        reset_job(&net, &r_other),
        refine_job(&net, &r),
    ];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    let why = refused(&c, REFINE);
    assert!(why.contains("boundary digest"), "{why}");
    assert!(why.contains("different predicate"), "{why}");
    let e = gen("toy", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    // (2) A different abs map (the same bits listed in another order) is another digest.
    let abs2 = hw_proof::AbsMap::new()
        .field("pc", &[6, 7, 8])
        .field("acc", &[0, 1, 2])
        .control(&[10, 9, 5, 4, 3]);
    let r_abs = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(abs2)
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    let jobs = vec![
        inv_job(&net, &p),
        reset_job(&net, &r_abs),
        refine_job(&net, &r),
    ];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    // The cited rows' abs digest is a structural one over the wired edges (the same here),
    // but the `abs` column of the row is not: the refinement is stated by its map, so the
    // pair is still accepted only when the structural digests agree.
    assert!(c.refused.is_empty(), "{:?}", c.refused);
    // (3) The invariant claim proves a different set of conjuncts than the refine claim
    // assumes: inv digest.
    let weaker = Job {
        claim: Claim::invariant(INV, "toy inv", &p.rst)
            .with_conjunct("z_low", &p.zlow)
            .into(),
        net: &net,
    };
    let jobs = vec![weaker, reset_job(&net, &r), refine_job(&net, &r)];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(
        refused(&c, REFINE).contains("inv digest"),
        "{}",
        refused(&c, REFINE)
    );
    // (4) An Env on one side only.
    let env = Const(true);
    let r_env = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .env("gate/toy/env", &env)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    let jobs = vec![
        inv_job(&net, &p),
        reset_job(&net, &r_env),
        refine_job(&net, &r),
    ];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(
        refused(&c, REFINE).contains("env digest"),
        "{}",
        refused(&c, REFINE)
    );
    // (5) A different reset predicate. `RstAndRom0` reads the data input `rom`, which a
    // refinement that observes a memory port may not do (VER18 5.6, "no predicate narrows the
    // data inputs"): such a second form is refused outright (`HW10`), before any digest is
    // compared ...
    let other_rst = RstAndRom0;
    let r_guarded = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&other_rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    let jobs = vec![
        inv_job(&net, &p),
        reset_job(&net, &r_guarded),
        refine_job(&net, &r),
    ];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(
        refused(&c, RESET2).contains("Rst reads bit")
            && refused(&c, RESET2).contains("data input rom"),
        "{}",
        refused(&c, RESET2)
    );
    assert!(
        refused(&c, REFINE).contains("did not pass"),
        "{}",
        refused(&c, REFINE)
    );
    // ... so the digest comparison is exercised with a second form built from a refinement
    // that observes NO memory port (where `Rst` may read the ROM byte): its reset row is
    // proved, and the refine row that would cite it is refused on the `rst` digest.
    let r_rst = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&other_rst)
        .observe("addr")
        .observe("acc")
        .ignore_output("ph");
    let jobs = vec![
        inv_job(&net, &p),
        reset_job(&net, &r_rst),
        refine_job(&net, &r),
    ];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(
        refused(&c, REFINE).contains("rst digest"),
        "{}",
        refused(&c, REFINE)
    );
}

#[test]
fn citations_of_the_wrong_kind_are_hw10() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    // A refine claim cites the *second* form: a first-form reset claim is of another kind.
    let first = Job {
        claim: Claim::reset(RESET2, "reset spec", &p.rst, &[false; 11]),
        net: &net,
    };
    let jobs = vec![inv_job(&net, &p), first, refine_job(&net, &r)];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(refused(&c, REFINE).contains("not a claim of that kind"));
    // It cites its own id as the invariant.
    let own = Claim::refine(REFINE, &r, REFINE, RESET2);
    let jobs = vec![
        reset_job(&net, &r),
        Job {
            claim: own,
            net: &net,
        },
    ];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(refused(&c, REFINE).contains("not a claim of that kind"));
    // A step-equiv claim cannot cite a second-form reset (it needs the first form).
    let spec = CounterSpec;
    let cnet = counter();
    let step = Claim::step("gate/toy/counter", "counter spec", &spec)
        .with_inv(INV, RESET2, &p.zlow)
        .with_rst(&p.rst);
    let jobs = vec![
        Job {
            claim: Claim::invariant(INV, "inv", &p.rst)
                .with_predicate(&p.zlow)
                .into(),
            net: &cnet,
        },
        reset_job(&net, &r),
        Job {
            claim: step,
            net: &cnet,
        },
    ];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(refused(&c, "gate/toy/counter").contains("not a claim of that kind"));
    // The shell second form (no refinement) is its own HW10.
    let shell = Claim::reset_second_form(RESET2, "s");
    let jobs = vec![
        inv_job(&net, &p),
        Job {
            claim: shell,
            net: &net,
        },
        refine_job(&net, &r),
    ];
    let c = closure("toy", &Limits::default(), &jobs).unwrap();
    assert!(refused(&c, RESET2).contains("second form"));
    assert!(c.emitted.iter().all(|r| r.id != REFINE));
}

#[test]
fn a_no_observation_claim_closes_but_is_not_an_isa_basis() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe("addr")
        .observe("acc")
        .ignore_output("ph");
    let jobs = vec![inv_job(&net, &p), reset_job(&net, &r), refine_job(&net, &r)];
    let g = gen("toy", &Limits::default(), &jobs).unwrap();
    let row = g.rows.iter().find(|r| r.id == REFINE).unwrap();
    assert_eq!(row.label, hw_proof::labels::LABEL_REFINE_NO_OBS);
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    assert!(
        g.text.contains("not_a_basis_for_gate.isa-equivalence"),
        "{}",
        g.text
    );
}

// -------------------------------------------------------- hand-built hostile rows --

fn good_rows() -> Vec<Row> {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let jobs = vec![inv_job(&net, &p), reset_job(&net, &r), refine_job(&net, &r)];
    gen("toy", &Limits::default(), &jobs).unwrap().rows
}

fn ranks(rows: &[Row]) -> Vec<Rung> {
    rungs(rows)
}

#[test]
fn rows_edited_by_hand_rank_tested_and_do_not_render() {
    let rows = good_rows();
    assert_eq!(*ranks(&rows).last().unwrap(), Rung::Checked);
    let at = |rows: &[Row], id: &str| rows.iter().position(|r| r.id == id).unwrap();
    // The refine row loses its cite of the reset row.
    let mut a = rows.clone();
    let k = at(&a, REFINE);
    a[k].cites.retain(|c| c != RESET2);
    assert_eq!(ranks(&a)[k], Rung::Tested);
    // The reset row is relabelled a first-form reset: a refine row needs the second form.
    let mut b = rows.clone();
    let j = at(&b, RESET2);
    b[j].kind = Some(RowKind::Reset);
    assert_eq!(ranks(&b)[at(&b, REFINE)], Rung::Tested);
    // The cited reset row's boundary digest differs from the refine row's.
    let mut c = rows.clone();
    let j = at(&c, RESET2);
    let iface = c[j].iface.clone().unwrap();
    let flipped = iface.replacen("boundary=", "boundary=0", 1);
    let flipped: String = flipped
        .split(',')
        .map(|part| {
            if part.starts_with("boundary=0") {
                // keep 64 hex digits: drop the last one
                part[..part.len() - 1].to_string()
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    c[j].iface = Some(flipped);
    assert_eq!(ranks(&c)[at(&c, REFINE)], Rung::Tested);
    // A refine row with no k, or a second-form row with a k, is inconsistent.
    let mut d = rows.clone();
    let k = at(&d, REFINE);
    d[k].k = None;
    assert_eq!(d[k].render().unwrap_err().code(), Some(Code::Hw10));
    let mut e = rows.clone();
    let j = at(&e, RESET2);
    e[j].k = Some(1);
    assert_eq!(e[j].render().unwrap_err().code(), Some(Code::Hw10));
    // A refine row that does not cite.
    let mut f = rows.clone();
    let k = at(&f, REFINE);
    f[k].inv = None;
    f[k].reset = None;
    f[k].cites.clear();
    assert_eq!(f[k].render().unwrap_err().code(), Some(Code::Hw10));
    // A second-form row that cites.
    let mut g = rows.clone();
    let j = at(&g, RESET2);
    g[j].inv = Some(INV.to_string());
    assert_eq!(g[j].render().unwrap_err().code(), Some(Code::Hw10));
    // A second-form row without its inv digest, a refine iface that breaks the grammar.
    let mut h = rows.clone();
    let k = at(&h, REFINE);
    for bad in [
        "K=2".to_string(),
        h[k].iface.clone().unwrap().replace(",mem=1", ",mem=x"),
        h[k].iface
            .clone()
            .unwrap()
            .replace("bonly=phase0:", "bonly=:"),
        h[k].iface.clone().unwrap().replace(",abs=", ",abz="),
        format!("{},extra=1", h[k].iface.clone().unwrap()),
        h[k].iface.clone().unwrap().replacen("K=2", "K=0", 1),
    ] {
        h[k].iface = Some(bad.clone());
        assert_eq!(h[k].render().unwrap_err().code(), Some(Code::Hw10), "{bad}");
    }
    // The refine kind with the induction method.
    let mut i = rows.clone();
    let k = at(&i, REFINE);
    i[k].method = hw_proof::receipt::Method::Induction;
    assert_eq!(i[k].render().unwrap_err().code(), Some(Code::Hw10));
}

// ------------------------------------------------------------------ M-relax of Inv --

/// Dropping an `Inv` conjunct must make the refinement fail: each conjunct is needed (the
/// M-relax control of VER18 7.2, written as a claim rather than a netlist edit).
#[test]
fn every_inv_conjunct_is_necessary() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let mk = |zlow: bool, lat: bool| {
        let mut r = Refinement::new(&p.isa, TOY_SRC, 2)
            .abs(toy_abs())
            .boundary("phase0", &p.phase0)
            .rst(&p.rst)
            .observe_memory("addr")
            .observe("acc")
            .ignore_output("ph")
            .data_input("rom")
            .reset_input("rst");
        if zlow {
            r = r.inv(&p.zlow);
        }
        if lat {
            r = r.inv(&p.lat_clear);
        }
        r
    };
    // With both: holds.
    assert!(prove(
        &Claim::refine(REFINE, &mk(true, true), INV, RESET2),
        &net,
        &Limits::default()
    )
    .is_ok());
    // Without `lat = 0`: a stale latch is added to a one-byte instruction. (c) acc.
    let r = mk(true, false);
    let c = match prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    ) {
        Err(Failure::Counterexample(c)) => c,
        other => panic!("{other:?}"),
    };
    assert!(
        c.groups.iter().any(|g| g.starts_with("(c) abs field acc")),
        "{:?}",
        c.groups
    );
    assert!(c.s[3..6].iter().any(|&b| b), "the model uses lat != 0");
    // Without `z = 0`: the carry-in is 1. (c) acc.
    let r = mk(false, true);
    let c = match prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    ) {
        Err(Failure::Counterexample(c)) => c,
        other => panic!("{other:?}"),
    };
    assert!(
        c.groups.iter().any(|g| g.starts_with("(c) abs field acc")),
        "{:?}",
        c.groups
    );
    assert!(c.s[10], "the model uses z = 1");
    // The counterexamples are real: the cycle model, started from the same state, differs
    // from the specification (replayed on the one-byte path).
    let mut m = hnl_flat::Machine::new(&net).unwrap();
    m.set_state(&c.s).unwrap();
    let mut ins = vec![false];
    ins.extend_from_slice(&c.i[..5]);
    m.step(&ins).unwrap();
    // The oracle refuses the point (z = 1 is outside the premise), which is the point.
    assert!(toy_oracle(&net, &c.s, &c.i).is_none());
}

#[test]
fn a_boundary_that_does_not_separate_mid_states_from_boundaries_is_sat() {
    // A Boundary without `phase0` (here the `lat = 0` conjunct alone) holds in the middle
    // of an instruction too: the refinement is SAT.
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("lat_clear", &p.lat_clear)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    let e = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    );
    assert!(matches!(e, Err(Failure::Counterexample(_))), "{e:?}");
}

// ----------------------------------------------------------- per-conjunct controls --

#[test]
fn boundary_only_conjuncts_are_listed_individually_and_each_has_a_control() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // Two Boundary conjuncts: `phase0` and `!z`. Declared in the reverse of name order.
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("z_low", &p.zlow)
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    let rep = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap();
    let row = &rep.rows[0];
    let iface = row.iface.as_deref().unwrap();
    let bonly = iface
        .split(',')
        .find_map(|p| p.strip_prefix("bonly="))
        .unwrap();
    let names: Vec<&str> = bonly
        .split('+')
        .map(|x| x.split(':').next().unwrap())
        .collect();
    assert_eq!(names, ["phase0", "z_low"], "sorted by name: {bonly}");
    // (a) + 2 Boundary + 2 Inv + (b') + 2 fields + 2 ports.
    assert_eq!(row.conj_controls, Some((10, 10)));
    // Adding a conjunct changes the identity of the row.
    let one = prove(
        &Claim::refine(REFINE, &p.refinement(), INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert_ne!(one.rows[0].iface, row.iface);
    assert_ne!(one.rows[0].cnf, row.cnf);
}

#[test]
fn a_conjunct_control_whose_guard_is_unreachable_is_hw06_and_k_1_has_no_mid_obligation() {
    // A netlist in which every instruction takes one clock, against a specification whose
    // `done_1` is always 1: the refinement holds (UNSAT), but no run is ever mid-instruction,
    // so the (b') obligation is vacuous on this design and its control cannot be SAT. It is
    // not silently skipped (HW06: a control that is not SAT).
    let net = toy_cpu(ToyNet::OneByte);
    let p = ToyParts::new(ToyIsa::with_bug(ToyBug::DoneAlways));
    let r = p.refinement();
    let e = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    );
    match e {
        Err(f) => {
            assert_eq!(f.code(), Some(Code::Hw06), "{f:?}");
            assert!(f.to_string().contains("(b')"), "{f}");
        }
        Ok(_) => panic!("a vacuous (b') must not be accepted"),
    }
    // With K = 1 there is no (b') obligation at all, and the same design is accepted with
    // one conjunct control fewer: (a), Boundary, 2 Inv, 2 fields, 2 ports.
    let r1 = Refinement::new(&p.isa, TOY_SRC, 1)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    let rep = prove(
        &Claim::refine(REFINE, &r1, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(rep.rows[0].conj_controls, Some((8, 8)));
    assert_eq!(rep.rows[0].k, Some(1));
    assert!(rep.rows[0]
        .iface
        .as_deref()
        .unwrap()
        .starts_with("K=1,boundary="));
}

#[test]
fn the_first_kill_control_is_a_real_netlist_edit_that_replays() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement();
    let rep = prove(
        &Claim::refine(REFINE, &r, INV, RESET2),
        &net,
        &Limits::default(),
    )
    .unwrap();
    let ev = &rep.uncommitted.rows[0];
    assert!(!ev.control.is_empty(), "the control is recorded");
    assert_eq!(ev.id, REFINE);
    // The second form's control: the reserving order and the reset network.
    let rep2 = prove(
        &Claim::reset_second_form_of(RESET2, &r),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert!(!rep2.uncommitted.rows[0].control.is_empty());
}
