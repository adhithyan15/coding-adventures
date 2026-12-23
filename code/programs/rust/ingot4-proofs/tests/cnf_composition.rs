//! VER18 6.7: the CNF of a whole obligation is the conjunction of the clause sets of its gates.
//!
//! `hw-proof/tests/cnf_encoding.rs` shows, without the solver, that each gate form's clauses
//! have exactly the gate's truth table as models. This test is the other half: that the CNF the
//! prover actually solves, for the real Ingot-4 obligations, is *nothing but* those gate clause
//! sets, glued by shared net variables. It is built so that it can fail in each of the four
//! ways a composition can be wrong:
//!
//! ```text
//!   shared variables      one variable per node of the cone, none for a node outside it, and no
//!                         two nodes share one                                       (bijection)
//!   no cross-gate clause  every clause belongs to ONE gate: it mentions that gate's output
//!                         variable and only the variables of its two operand nodes  (ownership)
//!   constants / outputs   the constant node has one unit clause `[-v]`; each asserted root is
//!                         one unit clause on its own literal, and nothing else is a unit
//!   no extra, no missing  the multiset of clauses equals, clause for clause, the union of the
//!                         gate templates below, built here from the node table
//! ```
//!
//! The gate templates are written in this file from VER18 6.7, not read from `tseitin.rs`:
//!
//! ```text
//!   And(a, b) with output variable n and operand literals la, lb:
//!       ( -n   la )      ( -n   lb )      (  n  -la  -lb )
//!   False:  ( -v )           Input: no clause           root e:  ( lit(e) )
//! ```
//!
//! "Modulo naming" is `Tseitin::node_var`, the encoder's own variable of a node, and the test
//! requires it to be a bijection onto `0..num_vars` first, so a renaming cannot hide a clause.
//!
//! It also ties the replay to the committed receipt: the SHA-256 of the DIMACS text of the
//! replayed CNF must equal the `cnf` field of the row with the same id in `receipts/blocks.txt`,
//! so what is analysed here is the CNF the committed rows were solved on, not a look-alike.
//!
//! The rung of all of this is `tested`: a structural check on the obligations listed, on the
//! encoder as it is today.

use bit_blaster::aig::{Aig, Edge, Node};
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::{write_dimacs, Cnf};
use coding_adventures_sha256::sha256_hex;
use hw_proof::obligation_aigs;
use ingot4_proofs::{jobs, limits, Blocks, Specs};
use std::collections::{BTreeMap, BTreeSet};

const COMMITTED: &str = include_str!("../receipts/blocks.txt");

/// Row id -> `cnf` digest, for every committed row that has one.
fn committed_digests() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in COMMITTED.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        if w.first() != Some(&"claim") {
            continue;
        }
        if let Some(k) = w.iter().position(|&t| t == "cnf") {
            if w[k + 1] != "-" {
                out.insert(w[1].to_string(), w[k + 1].to_string());
            }
        }
    }
    out
}

/// The nodes in the cone of `roots`, ascending (which is topological), by our own walk.
fn cone(aig: &Aig, roots: &[Edge]) -> Vec<usize> {
    let mut seen = BTreeSet::new();
    let mut stack: Vec<usize> = roots.iter().map(|e| e.node()).collect();
    while let Some(n) = stack.pop() {
        if !seen.insert(n) {
            continue;
        }
        if let Node::And(a, b) = aig.node(n) {
            stack.push(a.node());
            stack.push(b.node());
        }
    }
    seen.into_iter().collect()
}

/// What one composition check looked at.
#[derive(Default, Debug)]
struct Seen {
    obligations: usize,
    nodes: usize,
    ands: usize,
    clauses: usize,
    vectors: usize,
}

/// A clause as sorted DIMACS integers (variable + 1, negative when negated).
fn dimacs(c: &[cdcl_sat::Lit]) -> Vec<i64> {
    let mut v: Vec<i64> = c.iter().map(|l| l.to_dimacs()).collect();
    v.sort_unstable();
    v
}

/// The replay of the encoder: the roots, in assertion order, each asserted true, into a `Cnf`
/// (the sink the miters use).
fn replay(aig: &Aig, roots: &[Edge]) -> (Cnf, Tseitin) {
    let mut cnf = Cnf::new(0);
    let mut t = Tseitin::new();
    for &r in roots {
        t.assert_true(aig, r, &mut cnf);
    }
    (cnf, t)
}

/// The whole check, replay included. Returns the replayed CNF.
fn check_obligation(id: &str, aig: &Aig, roots: &[Edge], seen: &mut Seen) -> Cnf {
    let (cnf, t) = replay(aig, roots);
    analyse(id, aig, roots, &cnf, &t, seen);
    cnf
}

/// Judge `cnf` as the encoding of `roots` over `aig`, with `t` the encoder that made it.
fn analyse(id: &str, aig: &Aig, roots: &[Edge], cnf: &Cnf, t: &Tseitin, seen: &mut Seen) {
    // ---- shared variables: a bijection from the cone onto the variables ----
    let nodes = cone(aig, roots);
    let mut var_of: BTreeMap<usize, i64> = BTreeMap::new();
    for n in 0..aig.num_nodes() {
        match (t.node_var(n), nodes.binary_search(&n).is_ok()) {
            (Some(v), true) => {
                var_of.insert(n, v.index() as i64 + 1);
            }
            (None, false) => {}
            (got, in_cone) => panic!("{id}: node {n} in cone {in_cone} but variable {got:?}"),
        }
    }
    let vars: BTreeSet<i64> = var_of.values().copied().collect();
    assert_eq!(vars.len(), nodes.len(), "{id}: two nodes share a variable");
    assert_eq!(
        cnf.num_vars,
        nodes.len(),
        "{id}: a variable names no node of the cone"
    );
    assert_eq!(
        vars,
        (1..=cnf.num_vars as i64).collect::<BTreeSet<_>>(),
        "{id}: variables are not exactly 1..=n"
    );

    // ---- the expected clause multiset, built gate by gate from the node table ----
    let lit = |e: Edge| -> i64 {
        let v = var_of[&e.node()];
        if e.is_complemented() {
            -v
        } else {
            v
        }
    };
    // (owner, clause); owner = the node of the gate, or `usize::MAX - k` for the k-th root unit.
    let mut expected: Vec<(usize, Vec<i64>)> = Vec::new();
    let mut ands = 0;
    for &n in &nodes {
        let v = var_of[&n];
        match aig.node(n) {
            Node::False => expected.push((n, vec![-v])),
            Node::Input(_) => {}
            Node::And(a, b) => {
                ands += 1;
                let (la, lb) = (lit(a), lit(b));
                for mut c in [vec![-v, la], vec![-v, lb], vec![v, -la, -lb]] {
                    c.sort_unstable();
                    expected.push((n, c));
                }
            }
        }
    }
    for (k, &r) in roots.iter().enumerate() {
        expected.push((usize::MAX - k, vec![lit(r)]));
    }
    let mut want: Vec<Vec<i64>> = expected.iter().map(|(_, c)| c.clone()).collect();
    let mut got: Vec<Vec<i64>> = cnf.clauses.iter().map(|c| dimacs(c)).collect();
    want.sort();
    got.sort();
    assert_eq!(got.len(), want.len(), "{id}: clause count");
    assert_eq!(
        got, want,
        "{id}: the CNF is not the union of the gate clause sets"
    );

    // ---- ownership: no clause spans two gates except through shared net variables ----
    let node_of: BTreeMap<i64, usize> = var_of.iter().map(|(&n, &v)| (v, n)).collect();
    let mut per_owner: BTreeMap<usize, usize> = BTreeMap::new();
    for c in &cnf.clauses {
        let ns: BTreeSet<usize> = c
            .iter()
            .map(|l| node_of[&(l.var().index() as i64 + 1)])
            .collect();
        // The owner is the topologically last node the clause mentions (operands come first).
        let owner = *ns.iter().next_back().unwrap();
        match aig.node(owner) {
            Node::And(a, b) => {
                // Every other node it mentions is one of the gate's two operand nodes.
                for &m in ns.iter().filter(|&&m| m != owner) {
                    assert!(
                        m == a.node() || m == b.node(),
                        "{id}: a clause of node {owner} reads node {m}"
                    );
                }
                *per_owner.entry(owner).or_default() += 1;
            }
            // A clause whose last node is not an AND is a unit (a root or the constant pin).
            _ => assert_eq!(c.len(), 1, "{id}: a non-unit clause owned by a leaf"),
        }
    }
    for &n in &nodes {
        if matches!(aig.node(n), Node::And(..)) {
            // Three gate clauses, plus any root unit that happens to be on this gate's variable.
            let units = roots.iter().filter(|r| r.node() == n).count();
            assert_eq!(per_owner[&n], 3 + units, "{id}: node {n}");
        }
    }
    // Units: the constant pin (if the constant is in the cone) and one per root, nothing else.
    let units = cnf.clauses.iter().filter(|c| c.len() == 1).count();
    let const_pin = usize::from(nodes.first() == Some(&0));
    assert_eq!(units, const_pin + roots.len(), "{id}: unit clauses");

    // ---- the semantics, sampled: the circuit's own values satisfy every gate clause ----
    // Lift `Aig::simulate` (64 inputs vectors at a time) to node variables. Every clause that
    // is not a root unit must hold on every lane, for any input: the soundness direction of the
    // per-gate statement, on the whole netlist.
    let mut state = 0x9E37_79B9_7F4A_7C15u64 ^ aig.num_nodes() as u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..4 {
        let inputs: Vec<u64> = (0..aig.num_inputs()).map(|_| next()).collect();
        let values = aig.simulate(&inputs);
        for (owner, c) in &expected {
            if *owner > aig.num_nodes() {
                continue; // a root unit: true only where the obligation has a model
            }
            for lane in 0..64 {
                let sat = c.iter().any(|&l| {
                    let bit = values[node_of[&l.abs()]] >> lane & 1 == 1;
                    bit == (l > 0)
                });
                assert!(
                    sat,
                    "{id}: gate clause {c:?} of node {owner} is violated by the circuit itself"
                );
            }
        }
        seen.vectors += 64;
    }

    seen.obligations += 1;
    seen.nodes += nodes.len();
    seen.ands += ands;
    seen.clauses += cnf.clauses.len();
}

#[test]
fn every_committed_obligation_is_the_conjunction_of_its_gate_clause_sets() {
    let blocks = Blocks::build().unwrap();
    let specs = Specs::default();
    let digests = committed_digests();
    let lim = limits();
    let mut seen = Seen::default();
    let mut tied = 0;
    let mut with_roots = [0usize; 5];
    for job in jobs(&blocks, &specs) {
        let obs = obligation_aigs(&job.claim, job.net, &lim)
            .unwrap_or_else(|e| panic!("{}: {e}", job.claim.id()));
        for ob in &obs {
            let cnf = check_obligation(&ob.id, &ob.aig, &ob.roots, &mut seen);
            with_roots[ob.roots.len().min(4)] += 1;
            // The tie to the committed receipt: the CNF analysed is the CNF that was solved.
            let want = digests
                .get(&ob.id)
                .unwrap_or_else(|| panic!("{}: no committed row with a cnf digest", ob.id));
            assert_eq!(
                &sha256_hex(write_dimacs(&cnf).as_bytes()),
                want,
                "{}: the replayed CNF is not the committed one",
                ob.id
            );
            tied += 1;
        }
    }
    println!(
        "cnf-composition: {} real obligations (roots: {} with one, {} with two, {} with three), {} cone \
         nodes, {} AND gates, {} clauses: each the exact union of its gate clause sets, every clause \
         owned by one gate; {} random circuit vectors satisfy every gate clause; {tied} CNF digests \
         equal the committed receipt's",
        seen.obligations, with_roots[1], with_roots[2], with_roots[3], seen.nodes, seen.ands,
        seen.clauses, seen.vectors
    );
    // Counts derived from what is committed, not floors.
    assert_eq!(seen.obligations, 28, "the job list changed: {seen:?}");
    assert_eq!(
        tied,
        digests.len(),
        "every committed cnf digest is tied to one obligation"
    );
    assert_eq!(
        seen.obligations, tied,
        "an obligation without a committed digest"
    );
    assert!(
        with_roots[2] + with_roots[3] > 0,
        "no obligation with constraint roots: the Env/Inv path is untested ({with_roots:?})"
    );
}

/// Does `analyse` accept this CNF for this obligation? (It panics on a refusal.)
fn accepts(aig: &Aig, roots: &[Edge], cnf: &Cnf, t: &Tseitin) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        analyse("toy", aig, roots, cnf, t, &mut Seen::default());
    }))
    .is_ok()
}

#[test]
fn the_composition_check_refuses_a_missing_a_foreign_and_a_cross_gate_clause() {
    let mut g = Aig::new();
    let (a, b, c) = (g.input(), g.input(), g.input());
    let ab = g.and(a, b);
    let bad = g.and(ab, !c);
    let roots = [bad];
    let (cnf, t) = replay(&g, &roots);
    assert_eq!(
        cnf.clauses.len(),
        7,
        "two gates, six clauses, one root unit"
    );
    assert!(
        accepts(&g, &roots, &cnf, &t),
        "the real encoding is accepted"
    );

    // Missing: the root unit, then a gate clause.
    for k in [cnf.clauses.len() - 1, 0] {
        let mut damaged = cnf.clone();
        damaged.clauses.remove(k);
        assert!(!accepts(&g, &roots, &damaged, &t), "missing clause {k}");
    }
    // Extra: a duplicate of a gate clause (a multiset difference), and a clause that spans the
    // two gates through the first gate's operand variable, which belongs to neither.
    let mut dup = cnf.clone();
    dup.add_clause(&cnf.clauses[1].clone());
    assert!(!accepts(&g, &roots, &dup, &t), "duplicate clause");
    let mut cross = cnf.clone();
    let (va, vc) = (t.node_var(a.node()).unwrap(), t.node_var(c.node()).unwrap());
    let vn = t.node_var(ab.node()).unwrap();
    cross.add_clause(&[va.positive(), vc.positive(), vn.negative()]);
    assert!(
        !accepts(&g, &roots, &cross, &t),
        "a clause over a, c and the gate"
    );
    // A wrong polarity inside a gate clause.
    let mut wrong = cnf.clone();
    let l = wrong.clauses[2][0];
    wrong.clauses[2][0] = !l;
    assert!(!accepts(&g, &roots, &wrong, &t), "flipped literal");
}
