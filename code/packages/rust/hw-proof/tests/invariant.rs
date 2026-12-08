//! `invariant` (VER18 5.5, 1-induction with conjunct sets) and `bmc(N)`.

mod common;
use common::*;
use hw_proof::{rung_of, Claim, Code, Failure, Limits, Rung};

#[test]
fn the_mod3_counter_pointer_invariant_is_inductive_with_base_and_step_rows() {
    let (rst, p) = (RstInput, NotThree);
    let claim = Claim::invariant("gate/t/inv", "inv spec", &rst).with_predicate(&p);
    let r = prove(&claim, &counter(), &Limits::default()).unwrap();
    let ids: Vec<&str> = r.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["gate/t/inv/base", "gate/t/inv/step"]);
    for row in &r.rows {
        assert_eq!(row.method, hw_proof::receipt::Method::Induction);
        assert_eq!(row.k, Some(1));
        assert_eq!(rung_of(row), Rung::Checked);
        assert_eq!(row.label, hw_proof::labels::LABEL_INDUCTION);
        assert!(row.witness);
        assert_eq!(row.conj_controls, Some((1, 1)));
        let iface = row.iface.as_deref().unwrap();
        assert!(iface.starts_with("K=1,inv="), "{iface}");
        assert!(iface.contains(",rst="), "{iface}");
        assert!(
            row.render()
                .unwrap()
                .ends_with(" kind invariant-base bounded - cites -")
                || row
                    .render()
                    .unwrap()
                    .ends_with(" kind invariant-step bounded - cites -")
        );
    }
    // The controls are netlist edits (VER18 7.2 rule 1): the step row's first kill is the
    // first candidate in the cone that breaks `P` (here the BUF of the carry bit, inverted).
    let step = &r.uncommitted.rows[1];
    assert!(step.control.starts_with("M-"), "{}", step.control);
    // No single edit breaks the base (a flop reset to 01 or 10 still satisfies `!(q1 & q0)`):
    // the control is the whole reset network flipped, a netlist edit as well.
    let base = &r.uncommitted.rows[0];
    assert!(base.control.contains("ResetNetwork"), "{}", base.control);
    assert!(base.survivors.len() >= 5, "{:?}", base.survivors);
}

#[test]
fn the_catalogue_edit_nor_to_or_is_the_sabotage_of_the_worked_example() {
    // VER18 5.5 / 7.3: `M-sibling` on NOR2(q1, q0): NOR2 -> OR2, applied by the engine's own
    // mutation, gives the same failing step as the hand-built `counter_or`.
    let net = counter();
    let cell = net
        .cells
        .iter()
        .position(|c| c.kind == hnl_flat::CellKind::Nor2)
        .expect("the NOR2");
    let mutant = hw_proof::mutate::apply(
        &net,
        &hw_proof::Mutation::Sibling {
            cell,
            to: hnl_flat::CellKind::Or2,
        },
    )
    .unwrap();
    let (rst, p) = (RstInput, NotThree);
    let claim = Claim::invariant("gate/t/inv", "inv spec", &rst).with_predicate(&p);
    let Failure::Counterexample(c) = prove(&claim, &mutant, &Limits::default()).unwrap_err() else {
        panic!("expected a counterexample")
    };
    assert_eq!((c.s, c.i), (vec![true, false], vec![false]));
}

#[test]
fn the_sabotaged_counter_nor_to_or_breaks_the_step_with_a_replayed_counterexample() {
    // VER18 5.5 worked example: OR2 for NOR2 sends state 1 to 3.
    let (rst, p) = (RstInput, NotThree);
    let claim = Claim::invariant("gate/t/inv", "inv spec", &rst).with_predicate(&p);
    let Failure::Counterexample(c) = prove(&claim, &counter_or(), &Limits::default()).unwrap_err()
    else {
        panic!("expected a counterexample")
    };
    // State (q1, q0) = (0, 1), i.e. flop order [q0, q1] = [1, 0]; rst = 0.
    assert_eq!(c.s, vec![true, false]);
    assert_eq!(c.i, vec![false]);
    assert_eq!(c.claim, "gate/t/inv/step");
    assert!(c.groups[0].contains("not preserved"), "{:?}", c.groups);
    // The cycle model agrees: from (q0,q1) = (1,0) the mutant goes to (1,1).
    let net_or = counter_or();
    let mut m = hnl_flat::Machine::new(&net_or).unwrap();
    m.set_state(&[true, false]).unwrap();
    m.step(&[false, false]).unwrap();
    assert_eq!(m.state(), &[true, true]);
    let net_ok = counter();
    let mut ok = hnl_flat::Machine::new(&net_ok).unwrap();
    ok.set_state(&[true, false]).unwrap();
    ok.step(&[false, false]).unwrap();
    assert_eq!(ok.state(), &[false, true]);
}

#[test]
fn a_wrong_invariant_fails_closed_with_no_row() {
    // `not state 1` holds after reset but 0 -> 1: base is UNSAT, step is SAT.
    let (rst, p) = (RstInput, NotOne);
    let claim = Claim::invariant("gate/t/inv", "wrong", &rst).with_predicate(&p);
    let e = prove(&claim, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw03), "{e}");
    assert!(e.to_string().contains("counterexample to induction"), "{e}");
}

// ------------------------------------------------------------- conjunct sets --

fn digest_of(row: &hw_proof::Row, part: &str) -> String {
    let iface = row.iface.as_deref().unwrap();
    iface
        .split(',')
        .find_map(|p| p.strip_prefix(part).and_then(|r| r.strip_prefix('=')))
        .unwrap()
        .to_string()
}

#[test]
fn a_conjunct_that_is_not_inductive_alone_is_proved_with_its_strengthening() {
    let (rst, nx, ny) = (RstInput, StateLow(0), StateLow(1));
    // `!x` alone: true after reset, but (x, y) = (0, 1) steps to (1, 0): a counterexample to
    // induction, no row.
    let alone = Claim::invariant("gate/t/inv", "p1 alone", &rst).with_conjunct("p1", &nx);
    let e = prove(&alone, &shift_zero(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw03), "{e}");
    assert!(e.to_string().contains("gate/t/inv/p1/step"), "{e}");
    // With `!y` as a second conjunct every step row has the WHOLE conjunction as premise, so
    // (0, 1) is excluded and `!x` is preserved.
    let both = Claim::invariant("gate/t/inv", "p1 p2", &rst)
        .with_conjunct("p1", &nx)
        .with_conjunct("p2", &ny);
    let r = prove(&both, &shift_zero(), &Limits::default()).unwrap();
    let ids: Vec<&str> = r.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "gate/t/inv/p1/base",
            "gate/t/inv/p1/step",
            "gate/t/inv/p2/base",
            "gate/t/inv/p2/step"
        ]
    );
    // All four rows carry the digest of the one conjunct set.
    let set = digest_of(&r.rows[0], "inv");
    assert!(r.rows.iter().all(|row| digest_of(row, "inv") == set));
    // ... and removing a conjunct changes it, and so the identity of every row.
    let only2 = Claim::invariant("gate/t/inv", "p2", &rst).with_conjunct("p2", &ny);
    let r2 = prove(&only2, &shift_zero(), &Limits::default()).unwrap();
    assert_ne!(digest_of(&r2.rows[0], "inv"), set);
    assert_ne!(
        r2.rows[1].cnf, r.rows[3].cnf,
        "p2/step: the premise differs, so the CNF does"
    );
}

#[test]
fn the_conjunct_order_does_not_change_the_set_digest() {
    let (rst, nx, ny) = (RstInput, StateLow(0), StateLow(1));
    let a = Claim::invariant("gate/t/inv", "s", &rst)
        .with_conjunct("p1", &nx)
        .with_conjunct("p2", &ny);
    let b = Claim::invariant("gate/t/inv", "s", &rst)
        .with_conjunct("p2", &ny)
        .with_conjunct("p1", &nx);
    let (ra, rb) = (
        prove(&a, &shift_zero(), &Limits::default()).unwrap(),
        prove(&b, &shift_zero(), &Limits::default()).unwrap(),
    );
    assert_eq!(digest_of(&ra.rows[0], "inv"), digest_of(&rb.rows[0], "inv"));
}

#[test]
fn a_row_cannot_assume_a_conjunct_on_the_next_state() {
    // `x' = !x`, `y' = !x`: from `!x and !y` the next state is (1, 1), violating both
    // conjuncts. Each is "implied by the other on d(s,i)" (x' = y'), so a circular proof would
    // pass both rows; the engine's rows assume nothing on d, and refuse.
    let (rst, nx, ny) = (RstInput, StateLow(0), StateLow(1));
    let claim = Claim::invariant("gate/t/inv", "circular", &rst)
        .with_conjunct("p1", &nx)
        .with_conjunct("p2", &ny);
    let e = prove(&claim, &circular(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw03), "{e}");
}

#[test]
fn conjunct_set_shape_is_checked() {
    let (rst, nx) = (RstInput, StateLow(0));
    let none = Claim::invariant("gate/t/inv", "s", &rst);
    assert_eq!(
        prove(&none, &shift_zero(), &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw10)
    );
    let dup = Claim::invariant("gate/t/inv", "s", &rst)
        .with_conjunct("p", &nx)
        .with_conjunct("p", &nx);
    let e = prove(&dup, &shift_zero(), &Limits::default()).unwrap_err();
    assert!(e.to_string().contains("same name"), "{e}");
    let mixed = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&nx)
        .with_conjunct("p", &nx);
    assert_eq!(
        prove(&mixed, &shift_zero(), &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw10)
    );
    let two_unnamed = Claim::invariant("gate/t/inv", "s", &rst)
        .with_predicate(&nx)
        .with_predicate(&nx);
    assert_eq!(
        prove(&two_unnamed, &shift_zero(), &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw10)
    );
    let bad_name = Claim::invariant("gate/t/inv", "s", &rst).with_conjunct("a b", &nx);
    assert_eq!(
        prove(&bad_name, &shift_zero(), &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw10)
    );
    let tight = Limits {
        max_conjuncts: 1,
        ..Limits::default()
    };
    let two = Claim::invariant("gate/t/inv", "s", &rst)
        .with_conjunct("a", &nx)
        .with_conjunct("b", &nx);
    assert_eq!(
        prove(&two, &shift_zero(), &tight).unwrap_err().code(),
        Some(Code::Hw01)
    );
}

// -------------------------------------------------------------- environment --

#[test]
fn an_invariant_that_needs_the_environment_lists_it() {
    // `x' = x | in`: `!x` is inductive only if `in` is held low.
    let (rst, p, env) = (RstInput, StateLow(0), InputLow(2));
    let bare = Claim::invariant("gate/t/inv", "latch", &rst).with_predicate(&p);
    let e = prove(&bare, &latch(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw03), "{e}");
    let claim = Claim::invariant("gate/t/inv", "latch", &rst)
        .with_predicate(&p)
        .with_env("gate/t/env-in-low", &env);
    let r = prove(&claim, &latch(), &Limits::default()).unwrap();
    for row in &r.rows {
        assert_eq!(row.env.as_deref(), Some("gate/t/env-in-low"));
        assert!(row.iface.as_deref().unwrap().contains(",env="));
    }
}

// ------------------------------------------------------------------- bmc --

#[test]
fn bmc_proves_a_bound_that_induction_cannot_and_is_labelled_bounded() {
    let (rst, p) = (RstInput, NotThree);
    // Not inductive: state 2 steps to 3.
    let ind = Claim::invariant("gate/t/inv", "up4", &rst).with_predicate(&p);
    assert_eq!(
        prove(&ind, &up4(), &Limits::default()).unwrap_err().code(),
        Some(Code::Hw03)
    );
    // The first three states after reset (0, then at most 1, then at most 2) satisfy it.
    let bmc = Claim::bmc("gate/t/bmc", "up4 to 3", &rst, 3).with_predicate(&p);
    let r = prove(&bmc, &up4(), &Limits::default()).unwrap();
    assert_eq!(r.rows.len(), 1);
    let row = &r.rows[0];
    assert_eq!(row.id, "gate/t/bmc");
    assert_eq!(row.bounded, Some(3));
    assert_eq!(row.k, Some(3));
    assert_eq!(row.label, hw_proof::labels::label_bmc(3));
    assert_eq!(rung_of(row), Rung::Bounded(3));
    assert!(rung_of(row) < Rung::Exhaustive && rung_of(row) < Rung::Checked);
    assert!(Rung::Tested < Rung::Bounded(1) && Rung::Bounded(2) < Rung::Bounded(3));
    assert!(row.iface.as_deref().unwrap().starts_with("K=3,inv="));
    assert_eq!(row.conj_controls, Some((3, 3)), "one control per clock");
    let line = row.render().unwrap();
    assert!(line.ends_with(" kind bmc bounded 3 cites -"), "{line}");
    assert!(line.contains(" method sat-drat k 3 "), "{line}");
    assert!(!line.contains("induction"), "{line}");
    // One clock further it is false: s_3 = 3, reached by reset then three free clocks.
    let bmc4 = Claim::bmc("gate/t/bmc", "up4 to 4", &rst, 4).with_predicate(&p);
    let Failure::Counterexample(c) = prove(&bmc4, &up4(), &Limits::default()).unwrap_err() else {
        panic!("expected a counterexample")
    };
    assert_eq!(c.i, vec![true, false, false, false], "rst at clock 0 only");
    assert!(
        c.groups.iter().any(|g| g.contains("clock 3")),
        "{:?}",
        c.groups
    );
}

#[test]
fn bmc_depth_is_bounded_and_one_clock_is_the_base_case() {
    let (rst, p) = (RstInput, NotThree);
    let zero = Claim::bmc("gate/t/bmc", "s", &rst, 0).with_predicate(&p);
    assert_eq!(
        prove(&zero, &up4(), &Limits::default()).unwrap_err().code(),
        Some(Code::Hw10)
    );
    let deep = Claim::bmc("gate/t/bmc", "s", &rst, 33).with_predicate(&p);
    assert_eq!(
        prove(&deep, &up4(), &Limits::default()).unwrap_err().code(),
        Some(Code::Hw01)
    );
    // The unrolled graph is refused before it is built if it would pass the AND budget.
    let tiny = Limits {
        max_ands: 12,
        ..Limits::default()
    };
    let eight = Claim::bmc("gate/t/bmc", "s", &rst, 8).with_predicate(&p);
    let e = prove(&eight, &up4(), &tiny).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw01), "{e}");
    // bmc(1) is the base case: reset reaches 0, which satisfies P.
    let one = Claim::bmc("gate/t/bmc", "s", &rst, 1).with_predicate(&p);
    assert!(prove(&one, &up4(), &Limits::default()).is_ok());
}

#[test]
fn a_bmc_under_an_environment_constrains_every_clock() {
    // x' = x | in; `!x` for 3 clocks holds only if `in` is low at every clock.
    let (rst, p, env) = (RstInput, StateLow(0), InputLow(2));
    let free = Claim::bmc("gate/t/bmc", "s", &rst, 3).with_predicate(&p);
    assert_eq!(
        prove(&free, &latch(), &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw03)
    );
    let held = Claim::bmc("gate/t/bmc", "s", &rst, 3)
        .with_predicate(&p)
        .with_env("gate/t/env-in-low", &env);
    assert!(prove(&held, &latch(), &Limits::default()).is_ok());
}

/// A chain of `n` reset flops with `d_k = q_k | q_{k-1}` (and `d_0 = q_0`): from reset it stays
/// all-zero. `!q_k` for every `k` is 1-inductive **only as a set** (`step_k` needs `!q_{k-1}`).
fn chain(n: usize) -> hnl_flat::FlatNetlist {
    let mut b = hnl_builder::NetlistBuilder::new("chain");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let q: Vec<_> = (0..n).map(|k| b.wire(&format!("q{k}"))).collect();
    for k in 0..n {
        let d = if k == 0 { q[0] } else { b.or(q[k], q[k - 1]) };
        b.dff_r_into(d, clk, rst, q[k]);
    }
    b.output_bus("q", &q);
    flat(b.finish().expect("chain builds"))
}

#[test]
fn a_conjunct_set_is_inductive_only_as_a_set() {
    let net = chain(4);
    let lows: Vec<StateLow> = (0..4).map(StateLow).collect();
    let mut set = Claim::invariant("gate/t/chain", "s", &RstInput);
    for (k, p) in lows.iter().enumerate() {
        set = set.with_conjunct(&format!("q{k}"), p);
    }
    prove(&set, &net, &Limits::default()).expect("the whole set is inductive");
    // Alone, `!q3` is not: its step needs `!q2` as a premise.
    let alone = Claim::invariant("gate/t/chain", "s", &RstInput).with_predicate(&lows[3]);
    let e = prove(&alone, &net, &Limits::default()).unwrap_err();
    assert!(matches!(e, Failure::Counterexample(_)), "{e}");
}

/// The realistic-size run of the README's worst-case table: 32 flops, 32 conjuncts (64 rows),
/// then `bmc(32)` over the same design. Run with `--ignored --nocapture` in release.
#[test]
#[ignore = "timing and memory measurement: run in release with --ignored --nocapture"]
fn a_thirty_two_flop_chain_stays_inside_the_budget() {
    let net = chain(32);
    let lows: Vec<StateLow> = (0..32).map(StateLow).collect();
    let mut set = Claim::invariant("gate/t/chain", "s", &RstInput);
    for (k, p) in lows.iter().enumerate() {
        set = set.with_conjunct(&format!("q{k}"), p);
    }
    let t0 = std::time::Instant::now();
    let r = prove(&set, &net, &Limits::default()).expect("inductive");
    let t_inv = t0.elapsed();
    let bmc = Claim::bmc("gate/t/chain-bmc", "s", &RstInput, 32).with_predicate(&lows[31]);
    let t1 = std::time::Instant::now();
    let rb = prove(&bmc, &net, &Limits::default()).expect("bmc holds");
    let t_bmc = t1.elapsed();
    let hwm = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM"))
                .map(str::to_string)
        })
        .unwrap_or_default();
    println!(
        "chain32: invariant {} rows in {t_inv:?}; bmc(32) {} rows in {t_bmc:?}; {hwm}",
        r.rows.len(),
        rb.rows.len()
    );
}
