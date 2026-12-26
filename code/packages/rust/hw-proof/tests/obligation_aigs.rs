//! `obligation_aigs` (VER18 6.7, 6.8): the AIG of every SAT obligation, before Tseitin.
//!
//! What a consumer (the composition test, the ABC vote) relies on is that the graph and roots
//! handed out are the ones whose CNF the prover solved. This file checks exactly that, kind by
//! kind: the SHA-256 of the DIMACS of the replayed CNF is the `cnf` field of the row the
//! prover wrote, and the row ids are the rows' ids.

mod common;
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::{write_dimacs, Cnf};
use coding_adventures_sha256::sha256_hex;
use common::toy::{ToyNet, ToyParts};
use common::*;
use hw_proof::{obligation_aigs, Claim, Code, Limits};

/// The digest of the CNF of one obligation, replayed: each root asserted true, in order.
fn replayed_digest(ob: &hw_proof::ObligationAig) -> String {
    let mut cnf = Cnf::new(0);
    let mut t = Tseitin::new();
    for &r in &ob.roots {
        t.assert_true(&ob.aig, r, &mut cnf);
    }
    sha256_hex(write_dimacs(&cnf).as_bytes())
}

/// The obligations and the rows `prove` writes agree id for id and digest for digest.
fn agree(claim: &Claim<'_>, net: &hnl_flat::FlatNetlist) {
    let lim = Limits::default();
    let report = prove(claim, net, &lim).unwrap();
    let obs = obligation_aigs(claim, net, &lim).unwrap();
    let sat_rows: Vec<_> = report.rows.iter().filter(|r| r.cnf.is_some()).collect();
    assert_eq!(obs.len(), sat_rows.len(), "one obligation per SAT row");
    for (ob, row) in obs.iter().zip(sat_rows) {
        assert_eq!(ob.id, row.id);
        assert_eq!(Some(replayed_digest(ob)), row.cnf, "{}", ob.id);
    }
}

#[test]
fn a_comb_claim_is_one_miter_whose_cnf_is_the_rows() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb("gate/t/adder", "adder spec v1", &spec);
    agree(&claim, &net);
    let obs = obligation_aigs(&claim, &net, &Limits::default()).unwrap();
    assert_eq!(obs[0].id, "gate/t/adder/miter");
    assert_eq!(obs[0].roots.len(), 1, "no constraints: only Bad");
}

#[test]
fn a_reset_claim_is_one_obligation() {
    let rst = RstInput;
    for net in [sticky(true), counter()] {
        let init = vec![false; net.flops.len()];
        let claim = Claim::reset("gate/t/reset", "reset spec", &rst, &init);
        agree(&claim, &net);
    }
}

#[test]
fn an_invariant_claim_is_a_base_and_a_step_per_conjunct() {
    let net = shift_zero();
    let (rst, x, y) = (RstInput, StateLow(0), StateLow(1));
    let claim: Claim<'_> = Claim::invariant("gate/t/inv", "inv spec", &rst)
        .with_conjunct("x_low", &x)
        .with_conjunct("y_low", &y)
        .into();
    agree(&claim, &net);
    let obs = obligation_aigs(&claim, &net, &Limits::default()).unwrap();
    let ids: Vec<&str> = obs.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "gate/t/inv/x_low/base",
            "gate/t/inv/x_low/step",
            "gate/t/inv/y_low/base",
            "gate/t/inv/y_low/step"
        ]
    );
}

#[test]
fn a_bmc_claim_is_one_obligation_over_the_unrolled_graph() {
    let (rst, p) = (RstInput, NotThree);
    let claim = Claim::bmc("gate/t/bmc", "up4 to 3", &rst, 3).with_predicate(&p);
    agree(&claim, &up4());
}

#[test]
fn a_step_claim_under_an_invariant_has_its_constraints_as_roots() {
    // Env and Inv roots come first, Bad last: the order the CNF asserts them in.
    let net = counter();
    let spec = CounterSpec;
    let claim = Claim::step("gate/t/counter", "counter spec", &spec).with_inv(
        "gate/t/inv",
        "gate/t/reset",
        &NotThreeMux,
    );
    agree(&claim, &net);
    let obs = obligation_aigs(&claim, &net, &Limits::default()).unwrap();
    assert_eq!(obs.len(), 1);
    assert_eq!(obs[0].id, "gate/t/counter/miter");
    assert_eq!(obs[0].roots.len(), 2, "Inv, then Bad");
}

#[test]
fn refine_claims_and_bad_limits_are_refused() {
    let parts = ToyParts::good();
    let r = parts.refinement();
    let net = common::toy::toy_cpu(ToyNet::Good);
    let second = Claim::reset_second_form_of("gate/toy/reset2", &r);
    let e = match obligation_aigs(&second, &net, &Limits::default()) {
        Err(e) => e,
        Ok(_) => panic!("a refine obligation has no single AIG"),
    };
    assert_eq!(e.code(), Some(Code::Hw10));
    let refine = Claim::refine("gate/toy/refine", &r, "gate/toy/inv", "gate/toy/reset2");
    assert_eq!(
        obligation_aigs(&refine, &net, &Limits::default())
            .err()
            .and_then(|e| e.code()),
        Some(Code::Hw10)
    );
    // A claim over a netlist that cannot be imported is HW01, as for the prover.
    let mut broken = adder(2);
    broken.cells[0].ins = vec![9999, 9999];
    let spec = AdderSpec { w: 2, bug: false };
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    assert_eq!(
        obligation_aigs(&claim, &broken, &Limits::default())
            .err()
            .and_then(|e| e.code()),
        Some(Code::Hw01)
    );
    let rst = RstInput;
    let reset = Claim::reset("gate/t/reset", "s", &rst, &[false]);
    let mut broken = sticky(true);
    broken.flops[0].clk = 0;
    assert_eq!(
        obligation_aigs(&reset, &broken, &Limits::default())
            .err()
            .and_then(|e| e.code()),
        Some(Code::Hw01)
    );
    // A limit that does not validate is refused up front.
    let bad = Limits {
        max_ands: 0,
        ..Limits::default()
    };
    assert!(obligation_aigs(&claim, &adder(2), &bad).is_err());
}
