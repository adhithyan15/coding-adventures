//! VER18 6.7: the CNF encoding, node by node and cell by cell, checked **without the solver**.
//!
//! Every obligation of this crate reaches a clause through one function, `Tseitin::lit`. This
//! file asks the question the DRAT checker cannot: *is the CNF the right CNF?* The answer is
//! found by enumeration, not by search. For each small circuit we write down every variable of
//! its CNF (the auxiliary gate variables included), try every assignment, and look at the ones
//! that satisfy every clause:
//!
//! ```text
//!   circuit ports  x1 .. xn (inputs)   y1 .. ym (outputs)        aux = one variable per gate
//!
//!   completeness   every row of the truth table is the projection of a model        (>= 1)
//!   soundness      no port assignment outside the table is the projection of a model
//!   definitional   every row has EXACTLY ONE model: the aux variables are determined,
//!                  not merely permitted (that is what lets a miter assert Bad as a unit)
//! ```
//!
//! "Exactly one model per row, and its outputs are the table's" is the same as "completeness
//! and soundness" together; the checker asserts the one-model form and reports the counts.
//!
//! The truth tables are written here from VER18 3.3 (cells) and 3.5 (flip-flops), **not** from
//! `hnl-aig/src/cells.rs`, and the word for the result is `exhaustive`: every assignment of every
//! variable of every circuit below was tried. It says nothing about a circuit not listed here;
//! `ingot4-proofs/tests/cnf_composition.rs` is the argument that a bigger circuit is the
//! conjunction of these.
//!
//! The enumeration is cross-checked against a small unit-propagation routine (`propagate`) that
//! the wider-than-enumerable circuits (the bit-vector operations at widths 1 to 4, and the real
//! claim path) use: on every row of every cell the two agree, so the routine is validated on the
//! cases where brute force is the judge before it is trusted on the cases where it is the only
//! judge.

use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::{self, BitVec};
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::{Cnf, Lit};
use hnl_aig::import;
use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort};
use hw_proof::{obligation_aigs, obligation_cnf, BvDomain, Claim, Limits, Spec, SpecIo, SpecOut};
use std::collections::HashMap;

// ------------------------------------------------------------------------------------------
// The tools: a model evaluator, an exhaustive enumerator, a unit-propagation routine.
// ------------------------------------------------------------------------------------------

/// The value of literal `l` under assignment `m`.
fn lit_value(l: Lit, m: &[bool]) -> bool {
    m[l.var().index()] != l.is_negated()
}

/// Does `m` satisfy every clause? (Written here: it does not call `Cnf::is_satisfied_by`.)
fn holds(cnf: &Cnf, m: &[bool]) -> bool {
    cnf.clauses
        .iter()
        .all(|c| c.iter().any(|&l| lit_value(l, m)))
}

/// A circuit's CNF with the literals of its ports.
struct Encoded {
    cnf: Cnf,
    ins: Vec<Lit>,
    outs: Vec<Lit>,
    tseitin: Tseitin,
}

/// Encode the cones of `ins` and then `outs` through the real encoder, into a `Cnf` (the sink
/// the miters use).
fn encode(aig: &Aig, ins: &[Edge], outs: &[Edge]) -> Encoded {
    let mut cnf = Cnf::new(0);
    let mut t = Tseitin::new();
    let ins = ins.iter().map(|&e| t.lit(aig, e, &mut cnf)).collect();
    let outs = outs.iter().map(|&e| t.lit(aig, e, &mut cnf)).collect();
    Encoded {
        cnf,
        ins,
        outs,
        tseitin: t,
    }
}

/// What one exhaustive check tried.
#[derive(Default, Clone, Copy, Debug)]
struct Tally {
    circuits: u64,
    assignments: u64,
    rows: u64,
}

impl Tally {
    fn add(&mut self, o: Tally) {
        self.circuits += o.circuits;
        self.assignments += o.assignments;
        self.rows += o.rows;
    }
}

/// Try EVERY assignment of EVERY variable of the CNF of `outs` over `ins`, and require that the
/// models are exactly one per input row, each with the outputs `expect` says.
fn exhaustive(
    what: &str,
    aig: &Aig,
    ins: &[Edge],
    outs: &[Edge],
    expect: &dyn Fn(&[bool]) -> Vec<bool>,
) -> Tally {
    let e = encode(aig, ins, outs);
    check_models(what, &e, expect).unwrap_or_else(|why| panic!("{why}"))
}

/// The judge itself, on any CNF (so a test can hand it a broken one and see it refuse).
fn check_models(
    what: &str,
    e: &Encoded,
    expect: &dyn Fn(&[bool]) -> Vec<bool>,
) -> Result<Tally, String> {
    let n = e.cnf.num_vars;
    assert!(n <= 20, "{what}: {n} variables is too many to enumerate");
    let mut by_row: HashMap<Vec<bool>, Vec<Vec<bool>>> = HashMap::new();
    let mut m = vec![false; n];
    for bits in 0..1u64 << n {
        for (k, slot) in m.iter_mut().enumerate() {
            *slot = bits >> k & 1 == 1;
        }
        if holds(&e.cnf, &m) {
            let row: Vec<bool> = e.ins.iter().map(|&l| lit_value(l, &m)).collect();
            let got: Vec<bool> = e.outs.iter().map(|&l| lit_value(l, &m)).collect();
            by_row.entry(row).or_default().push(got);
        }
    }
    // Completeness: every row of the table has a model.
    if by_row.len() != 1 << e.ins.len() {
        return Err(format!("{what}: a row has no model"));
    }
    for (row, models) in &by_row {
        // Definitional: exactly one model per row (the aux variables are forced).
        if models.len() != 1 {
            return Err(format!("{what}: row {row:?} has {} models", models.len()));
        }
        // Soundness: the only model carries the table's outputs.
        if models[0] != expect(row) {
            return Err(format!("{what}: row {row:?} has the wrong outputs"));
        }
    }
    // The propagation routine agrees on every row (it is validated here, where the enumeration
    // is the judge, before it is used where it is the only judge).
    for (row, models) in &by_row {
        let fixed: Vec<(usize, bool)> = e
            .ins
            .iter()
            .zip(row)
            .map(|(l, &v)| (l.var().index(), v != l.is_negated()))
            .collect();
        match propagate(&e.cnf, &fixed) {
            Prop::Total(all) => {
                let got: Vec<bool> = e.outs.iter().map(|&l| lit_value(l, &all)).collect();
                if got != models[0] {
                    return Err(format!("{what}: propagation disagrees on {row:?}"));
                }
            }
            other => return Err(format!("{what}: propagation from {row:?} gave {other:?}")),
        }
    }
    Ok(Tally {
        circuits: 1,
        assignments: 1u64 << n,
        rows: by_row.len() as u64,
    })
}

/// The result of unit propagation from a partial assignment.
#[derive(Debug)]
enum Prop {
    /// Some clause has every literal false: no model extends the fixed values.
    Conflict,
    /// Every variable is forced: the one assignment that extends the fixed values, and it
    /// satisfies every clause.
    Total(Vec<bool>),
    /// Propagation stopped with variable `v` unforced (the clauses do not define it).
    Stuck(usize),
}

/// Unit propagation to a fixpoint, written for this file (no solver).
fn propagate(cnf: &Cnf, fixed: &[(usize, bool)]) -> Prop {
    let mut val: Vec<Option<bool>> = vec![None; cnf.num_vars];
    for &(v, b) in fixed {
        if val[v].is_some_and(|old| old != b) {
            return Prop::Conflict;
        }
        val[v] = Some(b);
    }
    loop {
        let mut changed = false;
        for c in &cnf.clauses {
            let mut free: Option<Lit> = None;
            let mut free_count = 0;
            let mut satisfied = false;
            for &l in c {
                match val[l.var().index()] {
                    Some(b) if b != l.is_negated() => {
                        satisfied = true;
                        break;
                    }
                    Some(_) => {}
                    None => {
                        free = Some(l);
                        free_count += 1;
                    }
                }
            }
            if satisfied {
                continue;
            }
            match (free_count, free) {
                (0, _) => return Prop::Conflict,
                (1, Some(l)) => {
                    val[l.var().index()] = Some(!l.is_negated());
                    changed = true;
                }
                _ => {}
            }
        }
        if !changed {
            break;
        }
    }
    match val.iter().position(|v| v.is_none()) {
        Some(v) => Prop::Stuck(v),
        None => {
            let all: Vec<bool> = val.into_iter().map(|v| v.unwrap()).collect();
            assert!(
                holds(cnf, &all),
                "a total propagation result must satisfy the CNF"
            );
            Prop::Total(all)
        }
    }
}

// ------------------------------------------------------------------------------------------
// The judge can say no: three broken encodings of `n = a AND b`, each refused.
// ------------------------------------------------------------------------------------------

/// Variables 0 = a, 1 = b, 2 = n, and the given clauses (as DIMACS-style signed numbers).
fn hand_and(clauses: &[&[i64]]) -> Encoded {
    let mut cnf = Cnf::new(3);
    for c in clauses {
        let lits: Vec<Lit> = c.iter().map(|&v| Lit::from_dimacs(v).unwrap()).collect();
        cnf.add_clause(&lits);
    }
    let lit = |v: i64| Lit::from_dimacs(v).unwrap();
    Encoded {
        cnf,
        ins: vec![lit(1), lit(2)],
        outs: vec![lit(3)],
        tseitin: Tseitin::new(),
    }
}

#[test]
fn the_judge_refuses_a_missing_clause_a_wrong_clause_and_an_extra_clause() {
    let and = |r: &[bool]| vec![r[0] && r[1]];
    // The correct three clauses are accepted (DIMACS: a=1 b=2 n=3).
    let good: &[&[i64]] = &[&[-3, 1], &[-3, 2], &[3, -1, -2]];
    assert!(check_models("good", &hand_and(good), &and).is_ok());
    // Missing (n | -a | -b): for a=b=1 both n=0 and n=1 satisfy: two models, not defined.
    let missing: &[&[i64]] = &[&[-3, 1], &[-3, 2]];
    let why = check_models("missing", &hand_and(missing), &and).unwrap_err();
    assert!(why.contains("2 models"), "{why}");
    // (-n | a) written as (-n | -a): the row a=1 b=1 has no model.
    let wrong: &[&[i64]] = &[&[-3, -1], &[-3, 2], &[3, -1, -2]];
    assert!(check_models("wrong", &hand_and(wrong), &and).is_err());
    // An extra clause (-n): n is never true, so a=b=1 has the wrong output... or no model.
    let extra: &[&[i64]] = &[&[-3, 1], &[-3, 2], &[3, -1, -2], &[-3]];
    assert!(check_models("extra", &hand_and(extra), &and).is_err());
    // Or-instead-of-and: (n | -a), (n | -b) and (-n | a | b) is OR; the table says AND.
    let or: &[&[i64]] = &[&[3, -1], &[3, -2], &[-3, 1, 2]];
    assert!(check_models("or", &hand_and(or), &and).is_err());
    // Propagation reports an undefined variable and a conflict.
    let hole = hand_and(missing);
    assert!(matches!(
        propagate(&hole.cnf, &[(0, true), (1, true)]),
        Prop::Stuck(2)
    ));
    assert!(matches!(
        propagate(&hand_and(good).cnf, &[(0, true), (0, false)]),
        Prop::Conflict
    ));
}

// ------------------------------------------------------------------------------------------
// The node forms: Node::False, Node::Input, Node::And with every inversion pattern.
// ------------------------------------------------------------------------------------------

#[test]
fn the_constant_node_is_pinned_and_both_constant_edges_read_right() {
    let g = Aig::new();
    let t = exhaustive("constants", &g, &[], &[Edge::FALSE, Edge::TRUE], &|_| {
        vec![false, true]
    });
    // One variable (the constant node), two assignments, one of which satisfies `[-v]`.
    assert_eq!((t.assignments, t.rows), (2, 1));
}

#[test]
fn an_input_node_has_no_clause_and_an_inverted_edge_is_the_negative_literal() {
    let mut g = Aig::new();
    let a = g.input();
    let t = exhaustive("input", &g, &[a], &[a, !a], &|r| vec![r[0], !r[0]]);
    assert_eq!((t.assignments, t.rows), (2, 2));
    assert!(
        encode(&g, &[a], &[a]).cnf.clauses.is_empty(),
        "an input costs no clause"
    );
}

#[test]
fn an_and_gate_in_every_operand_inversion_and_root_inversion() {
    let mut total = Tally::default();
    for ca in [false, true] {
        for cb in [false, true] {
            for root_inverted in [false, true] {
                let mut g = Aig::new();
                let a = g.input();
                let b = g.input();
                let x = if ca { !a } else { a };
                let y = if cb { !b } else { b };
                let n = g.and(x, y);
                let root = if root_inverted { !n } else { n };
                let what = format!("and ca={ca} cb={cb} root_inverted={root_inverted}");
                // Both polarities of the root are read out, so the two literals are compared.
                total.add(exhaustive(&what, &g, &[a, b], &[root, !root], &|r| {
                    let v = ((r[0] != ca) && (r[1] != cb)) != root_inverted;
                    vec![v, !v]
                }));
            }
        }
    }
    // 8 forms, 3 variables (two inputs and the gate) each: 8 assignments, 4 rows.
    assert_eq!((total.circuits, total.assignments, total.rows), (8, 64, 32));
}

#[test]
fn a_gate_shared_by_two_readers_is_one_variable() {
    // n = a & b is read by two further gates; it must be encoded once.
    let mut g = Aig::new();
    let (a, b, c) = (g.input(), g.input(), g.input());
    let n = g.and(a, b);
    let p = g.and(n, c);
    let q = g.and(!n, c);
    let e = encode(&g, &[a, b, c], &[p, q]);
    assert_eq!(
        e.cnf.num_vars,
        3 + 3,
        "3 inputs, n, p, q: n is not duplicated"
    );
    assert_eq!(e.cnf.clauses.len(), 9, "three gates, three clauses each");
    exhaustive("shared", &g, &[a, b, c], &[p, q], &|r| {
        let n = r[0] && r[1];
        vec![n && r[2], !n && r[2]]
    });
}

// ------------------------------------------------------------------------------------------
// Every combinational cell kind that hnl-aig imports, at every pin count 1..=4.
// ------------------------------------------------------------------------------------------

/// VER18 3.3, as a function of the cell name and its pins `A B C D`. Written from the spec.
fn table(name: &str, v: &[bool]) -> bool {
    let ones = v.iter().filter(|&&b| b).count();
    match name {
        "BUF" => v[0],
        "NOT" => !v[0],
        "AND2" | "AND3" | "AND4" => ones == v.len(),
        "OR2" | "OR3" | "OR4" => ones > 0,
        "NAND2" | "NAND3" | "NAND4" => ones != v.len(),
        "NOR2" | "NOR3" | "NOR4" => ones == 0,
        "XOR2" | "XOR3" => ones % 2 == 1,
        "XNOR2" | "XNOR3" => ones % 2 == 0,
        // Pins A B S; Y = S ? B : A.
        "MUX2" => {
            if v[2] {
                v[1]
            } else {
                v[0]
            }
        }
        other => panic!("not an accepted cell: {other}"),
    }
}

/// One input port `x` of `arity` bits, one cell reading its bits in pin order, one output `y`.
fn one_cell(kind: CellKind) -> FlatNetlist {
    let n = kind.arity() as u32;
    FlatNetlist {
        top: "one".into(),
        inputs: vec![InputPort {
            name: "x".into(),
            width: n,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![2 + n],
        }],
        flops: vec![],
        cells: vec![Cell {
            kind,
            ins: (0..n).map(|k| 2 + k).collect(),
        }],
        symbols: vec![],
    }
}

#[test]
fn every_cell_kind_has_exactly_its_truth_table_as_cnf_models() {
    let mut total = Tally::default();
    let mut widths = [0usize; 5];
    for kind in CellKind::ALL {
        let cut = import(&one_cell(kind)).unwrap();
        let n = kind.arity();
        widths[n] += 1;
        assert_eq!(cut.i.len(), n);
        let name = kind.name();
        total.add(exhaustive(name, &cut.aig, &cut.i, &cut.o, &|r| {
            vec![table(name, r)]
        }));
    }
    assert_eq!(total.circuits, 19, "every CellKind::ALL entry");
    assert_eq!(
        widths,
        [0, 2, 6, 7, 4],
        "pins 1: BUF NOT; 2: six; 3: six and MUX2; 4: four"
    );
    println!(
        "cnf-encoding: {} cell kinds (pins 1..=4), {} CNF assignments enumerated (every variable, \
         aux included), {} port rows, one model each, outputs equal the VER18 3.3 table",
        total.circuits, total.assignments, total.rows
    );
}

// ------------------------------------------------------------------------------------------
// The flip-flop cut: the state variable, the next-state variable, and how reset is encoded.
// ------------------------------------------------------------------------------------------

/// Ports `clk d r s` (ids 2..=5), one flop of `kind` (id 6) reading `d`, and the output `q`.
fn one_flop(kind: FlopKind) -> FlatNetlist {
    let pin = |name: &str| InputPort {
        name: name.into(),
        width: 1,
    };
    FlatNetlist {
        top: "ff".into(),
        inputs: vec![pin("clk"), pin("d"), pin("r"), pin("s")],
        outputs: vec![OutputPort {
            name: "q".into(),
            bits: vec![6],
        }],
        flops: vec![Flop {
            kind,
            d: 3,
            clk: 2,
            r: kind.has_r().then_some(4),
            s: kind.has_s().then_some(5),
        }],
        cells: vec![],
        symbols: vec![],
    }
}

/// VER18 3.5, as rows: what the flop reads this cycle (`x` = the stored `Q`) and what it loads
/// (`x` = the `D` pin), given the pins. `R` has priority over `S`, `S` over the data.
fn controlled_row(kind: FlopKind, x: bool, r: bool, s: bool) -> bool {
    match kind {
        FlopKind::Dff => x,
        FlopKind::DffR => !r && x,
        FlopKind::DffS => s || x,
        FlopKind::DffRs => {
            if r {
                false
            } else if s {
                true
            } else {
                x
            }
        }
    }
}

#[test]
fn every_flop_kind_has_its_state_and_next_state_rows_as_cnf_models() {
    let mut total = Tally::default();
    for kind in FlopKind::ALL {
        let cut = import(&one_flop(kind)).unwrap();
        assert_eq!(cut.flops.len(), 1);
        // The ports: d, r, s (the clock is not an AIG input), then the state bit `q`.
        assert_eq!(cut.i.len(), 3);
        assert_eq!(cut.s.len(), 1);
        let mut ins = cut.i.clone();
        ins.push(cut.s[0]);
        let f = cut.flops[0];
        // Outputs: what the logic reads (q_eff, which is the output port `q`) and the next
        // state (what the flop loads).
        assert_eq!(cut.o, vec![f.q_eff]);
        assert_eq!(cut.d, vec![f.next]);
        let outs = [f.q_eff, f.next];
        let what = format!("flop {}", kind.name());
        total.add(exhaustive(&what, &cut.aig, &ins, &outs, &|row| {
            let (d, r, s, q) = (row[0], row[1], row[2], row[3]);
            vec![controlled_row(kind, q, r, s), controlled_row(kind, d, r, s)]
        }));

        // The state variable and the next-state variable are different CNF variables, and the
        // state variable is a free input: nothing in the CNF ties `q` to `d_f`. (A
        // register is one clock apart; the CNF is one clock's logic.)
        let e = encode(&cut.aig, &ins, &outs);
        let q_var = e.ins[3].var();
        assert_ne!(
            q_var,
            e.outs[1].var(),
            "{what}: q and next are one variable"
        );
        let t = &e.tseitin;
        assert_eq!(t.node_var(cut.s[0].node()), Some(q_var));
    }
    assert_eq!(total.circuits, 4);
    println!(
        "cnf-encoding: {} flop kinds (DFF DFF_R DFF_S DFF_RS), {} CNF assignments enumerated, \
         {} rows (d r s q) one model each: q_eff and the next state equal the VER18 3.5 table, \
         reset has priority",
        total.circuits, total.assignments, total.rows
    );
}

#[test]
fn reset_is_in_the_function_not_in_a_clause() {
    // For DFF_R with R tied to a primary input: the CNF has no clause that mentions `R` and
    // the state variable alone; reset acts through the next-state gate. Concretely: asserting
    // `R` as a unit leaves `q_eff` forced false and `next` forced false for every `d` and `q`.
    let cut = import(&one_flop(FlopKind::DffR)).unwrap();
    let f = cut.flops[0];
    let mut cnf = Cnf::new(0);
    let mut t = Tseitin::new();
    let r_lit = t.lit(&cut.aig, f.r.unwrap(), &mut cnf);
    let q_eff = t.lit(&cut.aig, f.q_eff, &mut cnf);
    let next = t.lit(&cut.aig, f.next, &mut cnf);
    cnf.add_clause(&[r_lit]);
    for forced_true in [q_eff, next] {
        let mut with = cnf.clone();
        with.add_clause(&[forced_true]);
        // No model of "R and (q_eff or next)": propagation alone refutes it, from the unit R,
        // whatever the data and the state are.
        match propagate(&with, &[]) {
            Prop::Conflict => {}
            other => panic!("reset must force the flop to 0, got {other:?}"),
        }
    }
}

// ------------------------------------------------------------------------------------------
// Bit-vector operations at widths 1..=4 (the specification side of every miter).
// ------------------------------------------------------------------------------------------

/// A binary operation of `bit_blaster::bv` together with its integer meaning at width `w`.
struct BvOp {
    name: &'static str,
    build: fn(&mut Aig, &BitVec, &BitVec) -> Vec<Edge>,
    meaning: fn(w: usize, a: u64, b: u64) -> Vec<bool>,
}

fn bits_of(v: u64, w: usize) -> Vec<bool> {
    (0..w).map(|k| v >> k & 1 == 1).collect()
}

fn bv_ops() -> Vec<BvOp> {
    vec![
        BvOp {
            name: "and",
            build: |g, a, b| bv::and(g, a, b).bits,
            meaning: |w, a, b| bits_of(a & b, w),
        },
        BvOp {
            name: "or",
            build: |g, a, b| bv::or(g, a, b).bits,
            meaning: |w, a, b| bits_of(a | b, w),
        },
        BvOp {
            name: "xor",
            build: |g, a, b| bv::xor(g, a, b).bits,
            meaning: |w, a, b| bits_of(a ^ b, w),
        },
        BvOp {
            name: "add",
            build: |g, a, b| bv::add(g, a, b).bits,
            meaning: |w, a, b| bits_of(a.wrapping_add(b), w),
        },
        BvOp {
            name: "sub",
            build: |g, a, b| bv::sub(g, a, b).bits,
            meaning: |w, a, b| bits_of(a.wrapping_sub(b), w),
        },
        BvOp {
            name: "eq",
            build: |g, a, b| vec![bv::eq(g, a, b)],
            meaning: |_, a, b| vec![a == b],
        },
        BvOp {
            name: "ult",
            build: |g, a, b| vec![bv::ult(g, a, b)],
            meaning: |_, a, b| vec![a < b],
        },
    ]
}

/// Propagate from an input row and return the outputs, requiring a total assignment.
fn propagate_outputs(e: &Encoded, row: &[bool]) -> Option<Vec<bool>> {
    let fixed: Vec<(usize, bool)> = e
        .ins
        .iter()
        .zip(row)
        .map(|(l, &v)| (l.var().index(), v != l.is_negated()))
        .collect();
    match propagate(&e.cnf, &fixed) {
        Prop::Total(all) => Some(e.outs.iter().map(|&l| lit_value(l, &all)).collect()),
        Prop::Conflict => None,
        Prop::Stuck(v) => panic!("variable {v} is not defined by the inputs"),
    }
}

#[test]
fn bit_vector_operations_at_widths_one_to_four_are_defined_and_correct() {
    let mut rows = 0u64;
    let mut circuits = 0u64;
    for op in bv_ops() {
        for w in 1..=4usize {
            let mut g = Aig::new();
            let a = BitVec::input(&mut g, w);
            let b = BitVec::input(&mut g, w);
            let outs = (op.build)(&mut g, &a, &b);
            let ins: Vec<Edge> = a.bits.iter().chain(&b.bits).copied().collect();
            let e = encode(&g, &ins, &outs);
            circuits += 1;
            for av in 0..1u64 << w {
                for bvv in 0..1u64 << w {
                    let mut row = bits_of(av, w);
                    row.extend(bits_of(bvv, w));
                    let got = propagate_outputs(&e, &row)
                        .unwrap_or_else(|| panic!("{} w={w}: the definitions conflict", op.name));
                    assert_eq!(
                        got,
                        (op.meaning)(w, av, bvv),
                        "{} w={w} a={av} b={bvv}",
                        op.name
                    );
                    rows += 1;
                }
            }
        }
    }
    // The multiplexer: c ? t : e.
    for w in 1..=4usize {
        let mut g = Aig::new();
        let c = g.input();
        let t = BitVec::input(&mut g, w);
        let f = BitVec::input(&mut g, w);
        let m = bv::ite(&mut g, c, &t, &f);
        let ins: Vec<Edge> = std::iter::once(c)
            .chain(t.bits.iter().copied())
            .chain(f.bits.iter().copied())
            .collect();
        let e = encode(&g, &ins, &m.bits);
        circuits += 1;
        for bits in 0..1u64 << (1 + 2 * w) {
            let row = bits_of(bits, 1 + 2 * w);
            let (tv, fv) = (bits >> 1 & ((1 << w) - 1), bits >> (1 + w));
            let want = bits_of(if row[0] { tv } else { fv }, w);
            assert_eq!(
                propagate_outputs(&e, &row).unwrap(),
                want,
                "ite w={w} {row:?}"
            );
            rows += 1;
        }
    }
    assert_eq!(circuits, 7 * 4 + 4);
    println!(
        "cnf-encoding: {circuits} bit-vector circuits (and or xor add sub eq ult, plus ite; \
         widths 1..=4), {rows} input rows, each defined by the clauses alone and equal to the \
         integer meaning"
    );
}

// ------------------------------------------------------------------------------------------
// The real claim path: hw_proof::obligation_cnf on a one-cell netlist.
// ------------------------------------------------------------------------------------------

/// A specification that is a truth table, as a sum of minterms over the single input port `x`.
/// With `invert` the table is complemented, so every row disagrees with the netlist.
struct TableSpec {
    arity: usize,
    table: u32,
    invert: bool,
}

impl Spec for TableSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let x = io.inputs[0].clone();
        let mut y = d.constant(1, 0);
        for row in 0..1u32 << self.arity {
            if (self.table >> row & 1 == 1) != self.invert {
                let r = d.constant(self.arity, u128::from(row));
                let hit = d.eq(&x, &r);
                y = d.or(&y, &hit);
            }
        }
        SpecOut {
            outputs: vec![y],
            next: None,
        }
    }
}

/// The truth table of `kind` as a bit mask over rows, from the VER18 3.3 table.
fn mask(kind: CellKind) -> u32 {
    let n = kind.arity();
    (0..1u32 << n).fold(0, |m, r| {
        let v: Vec<bool> = (0..n).map(|k| r >> k & 1 == 1).collect();
        m | (u32::from(table(kind.name(), &v)) << r)
    })
}

#[test]
fn the_claim_path_cnf_has_no_model_for_the_table_and_one_per_row_for_its_complement() {
    let lim = Limits::default();
    let mut refuted = 0;
    let mut models = 0u64;
    for kind in CellKind::ALL {
        let net = one_cell(kind);
        let n = kind.arity();
        for invert in [false, true] {
            let spec = TableSpec {
                arity: n,
                table: mask(kind),
                invert,
            };
            let claim = Claim::comb("gate/t/cell", "table spec", &spec);
            let obs = obligation_aigs(&claim, &net, &lim).unwrap();
            assert_eq!(obs.len(), 1);
            let ob = &obs[0];
            assert_eq!(ob.id, "gate/t/cell/miter");

            // Replay the miter's encoding (roots in assertion order, each asserted true) and
            // require the very CNF the claim path hands out.
            let mut cnf = Cnf::new(0);
            let mut t = Tseitin::new();
            for &r in &ob.roots {
                t.assert_true(&ob.aig, r, &mut cnf);
            }
            assert_eq!(
                cnf,
                obligation_cnf(&claim, &net, &lim).unwrap(),
                "{}",
                kind.name()
            );

            // Fix every encoded input, propagate. An input outside every cone has no variable
            // (the miter collapsed to a constant) and is free.
            let mut sat_rows = 0u64;
            for row in 0..1u32 << n {
                let fixed: Vec<(usize, bool)> = (0..n)
                    .filter_map(|k| {
                        let node = ob.aig.input_edge(k).unwrap().node();
                        t.node_var(node).map(|v| (v.index(), row >> k & 1 == 1))
                    })
                    .collect();
                match propagate(&cnf, &fixed) {
                    Prop::Conflict => {}
                    Prop::Total(_) => sat_rows += 1,
                    Prop::Stuck(v) => panic!("{}: variable {v} not defined", kind.name()),
                }
            }
            if invert {
                // Every row disagrees, each row has exactly one model (Total, not Stuck).
                assert_eq!(sat_rows, 1 << n, "{} complemented", kind.name());
                models += sat_rows;
            } else {
                assert_eq!(sat_rows, 0, "{}: a model of Bad", kind.name());
                refuted += 1;
            }
        }
    }
    assert_eq!(refuted, 19);
    println!(
        "cnf-encoding: claim path (obligation_aigs + obligation_cnf): 19 cells refuted for the \
         table (no model), {models} models for the complemented tables (one per row)"
    );
}
