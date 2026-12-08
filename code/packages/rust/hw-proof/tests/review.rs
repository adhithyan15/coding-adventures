//! The review findings of slice 1, each as a test: labels that claim only what was done,
//! citations that are refused until they can be established, identifiers that cannot forge a
//! field, foreign edges, live case counts, the independent cycle-model replay at each of its
//! call sites, and the single reference every control's predicates are compared with.

mod common;
use bit_blaster::aig::Aig;
use bit_blaster::bv::BitVec;
use common::*;
use hnl_aig::import;
use hnl_flat::Machine;
use hw_proof::receipt::Row;
use hw_proof::{
    BvDomain, Claim, Code, Concrete, Job, Kind, Lanes, Limits, Pred, SpecIo, SpecOut, Symbolic,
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

/// One adder job (so the receipt has rows a citation could name) and the counter under `inv`,
/// citing `inv_id` and `reset_id`.
fn receipt_citing<P: Pred>(inv: &P, inv_id: &str, reset_id: &str) -> hw_proof::Failure {
    let (adder_net, adder_spec) = (adder(4), AdderSpec { w: 4, bug: false });
    let (counter_net, counter_spec) = (counter(), CounterSpec);
    let jobs = [
        Job {
            claim: Claim::comb("gate/c/adder", "s", &adder_spec),
            net: &adder_net,
        },
        Job {
            claim: Claim::step("gate/c/counter", "s", &counter_spec)
                .with_inv(inv_id, reset_id, inv),
            net: &counter_net,
        },
    ];
    gen("c", &Limits::default(), &jobs).unwrap_err()
}

#[test]
fn gen_refuses_every_claim_under_an_inv_whatever_it_cites() {
    // Slice 1 has no `invariant` or `reset` claim kind, so no citation can be honoured. The
    // refusal is unconditional: it does not matter what the ids name.
    let cases = [
        // dangling: ids that are no row at all
        (
            "dangling",
            "gate/c/no-such-invariant",
            "gate/c/no-such-reset",
        ),
        // self-citation: the rows the claim itself would produce
        ("self", "gate/c/counter/miter", "gate/c/counter/exhaustive"),
        // unrelated: a real row of the same receipt, about another module
        ("unrelated", "gate/c/adder/miter", "gate/c/adder/miter"),
    ];
    for (name, inv_id, reset_id) in cases {
        // The inductive invariant and a plainly non-inductive one are refused alike.
        for e in [
            receipt_citing(&NotThree, inv_id, reset_id),
            receipt_citing(&IsZero, inv_id, reset_id),
        ] {
            assert_eq!(e.code(), Some(Code::Hw10), "{name}: {e}");
            assert!(
                e.to_string().contains("stated under an invariant"),
                "{name}: {e}"
            );
        }
    }
    // The same adder job alone is a receipt: the refusal is about the citation, nothing else.
    let (adder_net, adder_spec) = (adder(4), AdderSpec { w: 4, bug: false });
    let jobs = [Job {
        claim: Claim::comb("gate/c/adder", "s", &adder_spec),
        net: &adder_net,
    }];
    assert!(gen("c", &Limits::default(), &jobs).is_ok());
}

#[test]
fn a_claim_under_an_inv_is_refused_before_it_is_run() {
    // On a broken counter (NOR2 -> OR2, the control of VER18 7.3) the step claim is false:
    // run, it is a counterexample (HW03). `gen` refuses the citation first and never runs it.
    let net = counter();
    let nor = net
        .cells
        .iter()
        .position(|c| c.kind == hnl_flat::CellKind::Nor2)
        .unwrap();
    let broken = hw_proof::mutate::apply(
        &net,
        &hw_proof::Mutation::Sibling {
            cell: nor,
            to: hnl_flat::CellKind::Or2,
        },
    )
    .unwrap();
    let (spec, inv) = (CounterSpec, NotThree);
    let claim = || Claim::step("gate/c/counter", "s", &spec).with_inv("gate/c/i", "gate/c/r", &inv);
    let run = prove(&claim(), &broken, &Limits::default()).unwrap_err();
    assert_eq!(run.code(), Some(Code::Hw03));
    let jobs = [Job {
        claim: claim(),
        net: &broken,
    }];
    let e = gen("c", &Limits::default(), &jobs).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("stated under an invariant"), "{e}");
}

#[test]
fn prove_accepts_an_inv_but_its_rows_are_never_checked_and_never_rendered() {
    // `prove` still runs a claim under an `Inv` (the engine's own tests need the path) ...
    let net = counter();
    let (spec, inv) = (CounterSpec, NotThree);
    let claim = Claim::step("gate/c/counter", "s", &spec).with_inv("gate/c/i", "gate/c/r", &inv);
    let report = prove(&claim, &net, &Limits::default()).unwrap();
    assert_eq!(report.rows.len(), 2);
    for row in &report.rows {
        // ... but no row of it reaches `checked`, and none can be written as a receipt line.
        assert_eq!(hw_proof::rung_of(row), hw_proof::Rung::Tested, "{}", row.id);
        let e = row.render().unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    }
    // A row citing only one of the two is refused too.
    for strip_inv in [true, false] {
        let mut row = report.rows[0].clone();
        if strip_inv {
            row.inv = None;
        } else {
            row.reset = None;
        }
        assert_eq!(hw_proof::rung_of(&row), hw_proof::Rung::Tested);
        assert_eq!(row.render().unwrap_err().code(), Some(Code::Hw10));
    }
    // With neither, the same row is an ordinary `checked` row.
    let mut row = report.rows[0].clone();
    (row.inv, row.reset, row.iface, row.kind) = (None, None, None, None);
    assert_eq!(hw_proof::rung_of(&row), hw_proof::Rung::Checked);
    assert!(row.render().is_ok());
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
fn a_forbidden_word_in_an_identifier_is_matched_on_whole_tokens() {
    use hw_proof::labels::{forbidden_word_in_id, FORBIDDEN_WORDS};
    // An identifier splits on `_ . / -`. A word of the list is refused when it is a token (or,
    // for a phrase, consecutive tokens), however the tokens are separated and in any case.
    for (id, word) in [
        ("proved", "proved"),
        ("gate/x/Proved", "proved"),
        ("verified-x", "verified"),
        ("x/silicon", "silicon"),
        ("a.SHIPPED_b", "shipped"),
        ("m/fabricated.v2", "fabricated"),
        ("top.certified-correct", "certified-correct"),
        ("top/certified_correct", "certified-correct"),
        ("a/proof_of.correctness", "proof of correctness"),
        ("proof-of-correctness", "proof of correctness"),
    ] {
        assert_eq!(forbidden_word_in_id(id), Some(word), "{id}");
        for field in 0..3 {
            let e = render_with(|r| match field {
                0 => r.id = id.to_string(),
                1 => r.module = id.to_string(),
                _ => r.env = Some(id.to_string()),
            })
            .unwrap_err();
            assert_eq!(e.code(), Some(Code::Hw10), "{id:?} in field {field}");
            // The message does not echo the word it refuses.
            assert!(e.to_string().contains("never contains"), "{e}");
            assert_eq!(hw_proof::labels::forbidden_word_in(&e.to_string()), None);
        }
    }
    // Every word of the list is refused as an identifier of its own.
    for w in FORBIDDEN_WORDS {
        assert_eq!(forbidden_word_in_id(&w.replace(' ', "_")), Some(w), "{w}");
    }
    // A name that merely contains the letters is a different token, and an ordinary name.
    for id in [
        "gate/x/improved-adder",
        "approved",
        "unverified_path",
        "reshipped",
        "gate/t/proof",
        "certified",
        "correct-certified",
        "proof_of_work",
        "of.correctness",
    ] {
        assert_eq!(forbidden_word_in_id(id), None, "{id}");
        assert!(render_with(|r| r.id = id.to_string()).is_ok(), "{id}");
        assert!(
            render_with(|r| r.env = Some(id.to_string())).is_ok(),
            "{id}"
        );
    }
    // The documented price of the token rule: a word glued to other letters passes.
    assert_eq!(forbidden_word_in_id("isproved"), None);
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

/// A chain of 1000 ANDs in an `Aig` that is not the miter's: its last edge names node 2001.
fn foreign_edge() -> bit_blaster::aig::Edge {
    let mut other = Aig::new();
    let mut e = other.input();
    for _ in 0..1000 {
        let x = other.input();
        e = other.and(e, x);
    }
    e
}

#[test]
fn a_foreign_edge_returned_as_the_environment_is_hw10_not_a_panic() {
    // The environment's own edge is checked like the specification's: walking the cone of an
    // edge that is not a node of the graph would index past the node table.
    let net = xor2();
    let spec = XorMux;
    let claim = Claim::comb("gate/t/x", "s", &spec).with_env_parts(
        "gate/t/env",
        |_d: &mut Symbolic, _io: &SpecIo<BitVec>| BitVec {
            bits: vec![foreign_edge()],
        },
        |d: &mut Concrete, _io: &SpecIo<Lanes>| d.constant(1, 1),
    );
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(
        e.to_string().contains("not a node of the miter's graph"),
        "{e}"
    );
}

#[test]
fn a_foreign_edge_used_as_an_operand_is_hw10_not_a_panic() {
    // The returned edge is a node of the miter's own graph, but it was built by handing a
    // foreign edge to a `BvDomain` operation: the new node's child is past the node table.
    // Checking only the returned edges would let this through to the encoder (a panic).
    let net = xor2();
    let via_and = Claim::from_parts(
        Kind::Comb,
        "gate/t/x",
        "s",
        |d: &mut Symbolic, io: &SpecIo<BitVec>| {
            let f = BitVec {
                bits: vec![foreign_edge()],
            };
            SpecOut {
                outputs: vec![d.and(&io.inputs[0], &f)],
                next: None,
            }
        },
        |d: &mut Concrete, io: &SpecIo<Lanes>| SpecOut {
            outputs: vec![d.xor(&io.inputs[0], &io.inputs[1])],
            next: None,
        },
    );
    let e = prove(&via_and, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(
        e.to_string().contains("not a node of the miter's graph"),
        "{e}"
    );

    // The same through a predicate: the environment's own cone holds the dangling child.
    let spec = XorMux;
    let via_env = Claim::comb("gate/t/x", "s", &spec).with_env_parts(
        "gate/t/e",
        |d: &mut Symbolic, io: &SpecIo<BitVec>| {
            let f = BitVec {
                bits: vec![foreign_edge()],
            };
            d.or(&io.inputs[0], &f)
        },
        |d: &mut Concrete, _: &SpecIo<Lanes>| d.constant(1, 1),
    );
    let e = prove(&via_env, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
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

// ------------------------------------- an honest predicate that shares a node --

/// `y = (x0 & x1) ^ x2` over a four-bit input bus (`x3` is read only by the environment).
fn shared_node_net() -> hnl_flat::FlatNetlist {
    let mut b = hnl_builder::NetlistBuilder::new("shared");
    let x = b.input("x", 4);
    let both = b.and(x[0], x[1]);
    let y = b.xor(both, x[2]);
    b.output_sig("y", y);
    flat(b.finish().expect("builds"))
}

/// The same function written as a multiplexer, so the miter does not fold.
struct SharedSpec;
impl hw_proof::Spec for SharedSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let (x0, x1) = (d.bit(&io.inputs[0], 0), d.bit(&io.inputs[0], 1));
        let x2 = d.bit(&io.inputs[0], 2);
        let both = d.and(&x0, &x1);
        let n = d.not(&both);
        let y = d.mux(&x2, &n, &both);
        SpecOut {
            outputs: vec![y],
            next: None,
        }
    }
}

/// `Env = (x2 & x3) | (x0 & x1)`: it builds `x2 & x3` first, and it *shares* `x0 & x1` with
/// the netlist. When a mutation removes that AND cell from the netlist, the shared node is
/// created later (by the predicate itself), so its index moves past `x2 & x3`.
struct SharedEnv;
impl Pred for SharedEnv {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let (x0, x1) = (d.bit(&io.inputs[0], 0), d.bit(&io.inputs[0], 1));
        let (x2, x3) = (d.bit(&io.inputs[0], 2), d.bit(&io.inputs[0], 3));
        let hi = d.and(&x2, &x3);
        let lo = d.and(&x0, &x1);
        d.or(&hi, &lo)
    }
}

#[test]
fn an_honest_predicate_sharing_a_node_with_a_mutated_cell_is_not_reported_as_changed() {
    // A digest that depended on node indices called this predicate "changed" (HW10) as soon as
    // the control mutated the shared AND cell. The digest is a function of the cone's shape
    // alone, so every control build agrees with the proof build.
    let net = shared_node_net();
    let (spec, env) = (SharedSpec, SharedEnv);
    let claim = Claim::comb("gate/t/shared", "s", &spec).with_env("gate/t/env", &env);
    let l = Limits::default();
    let r = prove(&claim, &net, &l).unwrap();
    assert!(r.rows[0].iface.as_deref().unwrap().contains("env="));
    // Every candidate on its own, the AND cell's mutations included: killed or a survivor,
    // never "the predicate changed".
    let cut = import(&net).unwrap();
    let all = hw_proof::mutate::catalogue(&net, 256);
    assert!(all.len() > 4);
    let mut killed = 0;
    for m in all {
        match first_kill(&claim, &net, &cut, std::slice::from_ref(&m), &l) {
            Ok(_) => killed += 1,
            Err(e) => assert_eq!(e.code(), Some(Code::Hw06), "{}: {e}", m.id()),
        }
    }
    assert!(killed > 0);
}

// ----------------------------------------- one reference for every control --

#[test]
fn a_control_built_under_other_predicates_than_the_reference_is_hw10() {
    // The controls compare the predicates of *their own* build with the reference they are
    // handed (in `prove`: the digests of the miter that was solved). Hand them the reference
    // of a different environment: each control refuses, whichever kind it is.
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let (env, other) = (CinZero, BothOneBit);
    let claim = Claim::comb("gate/t/a", "s", &spec).with_env("gate/t/env", &env);
    let elsewhere = Claim::comb("gate/t/a", "s", &spec).with_env("gate/t/env", &other);
    let cut = import(&net).unwrap();
    let l = Limits::default();
    let right = reference(&claim, &cut);
    let wrong = reference(&elsewhere, &cut);
    assert_ne!(right, wrong);
    let cands = hw_proof::mutate::catalogue(&net, 256);
    let e = clean(hw_proof::control::first_kill(
        &claim, &net, &cut, &cands, &wrong, &l,
    ))
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("changed between two builds"), "{e}");
    let e = clean(hw_proof::control::conj_controls(
        &claim, &net, &cut, &wrong, &l,
    ))
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("changed between two builds"), "{e}");
    // With the right reference both run.
    assert!(clean(hw_proof::control::first_kill(
        &claim, &net, &cut, &cands, &right, &l
    ))
    .is_ok());
    assert!(clean(hw_proof::control::conj_controls(
        &claim, &net, &cut, &right, &l
    ))
    .is_ok());
    // A claim with no predicate has the empty reference, and a claim with one does not.
    let bare = reference(&Claim::comb("gate/t/a", "s", &spec), &cut);
    assert_ne!(bare, right);

    // The invariant is compared as well as the environment: the counter under "not three"
    // against the reference of the counter under "always zero".
    let net = counter();
    let cut = import(&net).unwrap();
    let (spec, not_three, zero) = (CounterSpec, NotThree, IsZero);
    let claim = Claim::step("gate/t/c", "s", &spec).with_inv("gate/t/i", "gate/t/r", &not_three);
    let elsewhere = Claim::step("gate/t/c", "s", &spec).with_inv("gate/t/i", "gate/t/r", &zero);
    let (right, wrong) = (reference(&claim, &cut), reference(&elsewhere, &cut));
    assert_ne!(right, wrong);
    let cands = hw_proof::mutate::catalogue(&net, 256);
    for (r, refused) in [(&wrong, true), (&right, false)] {
        let kill = clean(hw_proof::control::first_kill(
            &claim, &net, &cut, &cands, r, &l,
        ));
        let conj = clean(hw_proof::control::conj_controls(&claim, &net, &cut, r, &l));
        assert_eq!(kill.is_err(), refused);
        assert_eq!(conj.is_err(), refused);
        for e in kill.err().into_iter().chain(conj.err()) {
            assert_eq!(e.code(), Some(Code::Hw10));
            assert!(e.to_string().contains("changed between two builds"), "{e}");
        }
    }
}

/// `Env = a[0]`: any environment other than `CinZero`.
struct BothOneBit;
impl Pred for BothOneBit {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        d.bit(&io.inputs[0], 0)
    }
}

#[test]
fn a_predicate_restrictive_only_on_the_first_and_one_later_build_never_passes() {
    // The bypass of a "first build against last build" comparison: restrictive when the proof
    // is built and again on the final rebuild, permissive for every control in between. There
    // is no final rebuild any more: every control build is compared with the proof build, so
    // the first permissive build is HW10, whichever later build is the restrictive one.
    use std::cell::Cell;
    /// `!cin` on the symbolic builds numbered 0 and `last`, the constant true on every other
    /// symbolic build; the concrete form is fixed. (One form written once, so the claim has
    /// no separately written forms and is not subject to the enumeration rule.)
    struct Builds {
        n: Cell<u32>,
        last: u32,
        concrete_restrictive: bool,
    }
    impl Pred for Builds {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
            if std::any::type_name::<D>().ends_with("Symbolic") {
                let n = self.n.get();
                self.n.set(n + 1);
                if n == 0 || n == self.last {
                    d.not(&io.inputs[2])
                } else {
                    d.constant(1, 1)
                }
            } else if self.concrete_restrictive {
                d.not(&io.inputs[2])
            } else {
                d.constant(1, 1)
            }
        }
    }
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    for last in 0..24u32 {
        for concrete_restrictive in [false, true] {
            let p = Builds {
                n: Cell::new(0),
                last,
                concrete_restrictive,
            };
            let claim = Claim::comb("gate/t/p9", "s", &spec).with_env("gate/t/env", &p);
            let l = Limits {
                enum_bits: 0,
                ..Limits::default()
            };
            let e = prove(&claim, &net, &l).expect_err("a drifting predicate passed");
            assert_eq!(e.code(), Some(Code::Hw10), "last {last}: {e}");
            assert!(e.to_string().contains("changed between two builds"), "{e}");
            assert!(p.n.get() >= 2, "a control build was reached");
        }
    }
}

// ------------------------------- the cycle-model replay at each call site --

#[test]
fn each_control_replay_is_checked_against_the_cycle_model_of_its_own_netlist() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb("gate/t/a", "s", &spec);
    let l = Limits::default();
    let cut = import(&net).unwrap();
    let all = hw_proof::mutate::catalogue(&net, 256);

    // (d) the unmutated side. Hand `first_kill` the mutant's own cut as "the original" while
    // the netlist is the real one: at the control's model the two differ (the mutant disagrees
    // with the specification there, the real netlist does not), and the cycle model of the
    // netlist says so before rule 4(d) is even looked at.
    let m = all[0].clone();
    let mutant_cut = import(&hw_proof::mutate::apply(&net, &m).unwrap()).unwrap();
    let e = first_kill(&claim, &net, &mutant_cut, std::slice::from_ref(&m), &l).unwrap_err();
    assert_eq!(e.code(), None, "{e}");
    assert!(
        e.to_string()
            .contains("cycle-model replay of the control's model on the unmutated netlist"),
        "{e}"
    );

    // (b) the sabotaged side. Hand `conj_controls` a netlist that is not the one the cut was
    // imported from. Where the two differ at a control's model the replay refuses: on the
    // sabotaged side when the difference changes the flipped group's pattern, and otherwise on
    // the unmutated side (a multi-bit group is "bad" on both engines when the flip inverts it).
    let mut refused = 0;
    for m in &all {
        let other = hw_proof::mutate::apply(&net, m).unwrap();
        if let Err(e) = conj_controls(&claim, &other, &cut, &l) {
            let msg = e.to_string();
            assert_eq!(e.code(), None, "{msg}");
            assert!(
                msg.contains("cycle-model replay of the control's model on"),
                "{msg}"
            );
            if msg.contains("on the sabotaged side") {
                refused += 1;
            }
        }
    }
    assert!(refused > 0);
}
