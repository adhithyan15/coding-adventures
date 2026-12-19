//! Evidence projection shims for SLD enumeration (slice 4).
//!
//! Five total `*_bytes(code: u64) -> Vec<u8>` ops over closed KB families,
//! each selecting its case by remainder (`code % N`), projecting the real
//! [`enumerate_all`] result (or hand-built DAGs for the query family) to
//! bytes. The warrant models pin these byte vectors with full-equality
//! laws; `warrant_negctl` proves the comparison is load-bearing.
//!
//! ## Why the projection normalizes variable ids
//!
//! [`enumerate_all`] renames clause variables with history-dependent fresh
//! ids (`NEXT_VAR_ID` is a process-wide counter shared by every test).
//! Raw ids are therefore meaningless across runs. Every case assigns
//! alpha-slots by FIRST APPEARANCE over a fixed traversal (proofs in
//! order; within a proof, query-var answers in declared order, then
//! steps in order), so the same derivation always projects identically
//! no matter what the counter held. Slot assignment by appearance order
//! (not sorted raw ids) is robust to thread interleaving under parallel
//! test execution: the traversal order is fixed even when the raw ids
//! are not consecutive.
//!
//! ## What is (and is not) observable
//!
//! `Substitution.bindings` is private with no iterator: outside
//! `logic-core` a substitution can only be observed through `walk` /
//! `walk_var`. The projection therefore pins query-var answers (walked),
//! the step skeleton (goals, origins, depths), the via-lists, and the
//! DAG flags — the full observable contract. Intermediate rename traces
//! are unobservable by visibility, not merely out of scope.
//!
//! ## Step goals carry renamed vars (`walk` is shallow)
//!
//! `Substitution::walk` only chases a TOP-level `Var`; compounds pass
//! through unchanged. A body step's goal is therefore the renamed
//! clause literal with fresh variables — NOT the substituted instance
//! (substitution happens inside `unify` during argument descent, after
//! the goal is recorded). The proof stays audit-complete because the
//! bindings resolve every renamed var; the projection pins goals with
//! normalized slots exactly as recorded.
//!
//! ## Closed alphabet and termcodes
//!
//! Atoms `a b c h z`, ints `0..=4`, float `1.0`, str `"s"`, compounds
//! `p/1 q/2 edge/2 path/2 father/2 parent/2 s/1`. Functor codes imply
//! arity. `Var(slot)` is `0x80 | slot`. `0xFF` (`NON_TERM`) marks
//! out-of-alphabet terms; cases never produce it by construction.
//! This table is slice-4-owned (slice 3 is unmerged at the time of
//! writing); each warrant's projection is self-consistent by design.
//!
//! ## Per-case byte layout (sld_* families)
//!
//! ```text
//! [truncated, nproofs, proofs..., has_proof, conclusive]
//! proof = [nsteps, steps..., nanswers, (slot, termcode)..., nvia_f, via_f...,
//!          nvia_r, via_r...]
//! step  = [goal_termcode..., origin, origin_payload..., depth]
//! ```
//!
//! Origin codes: `FromFact = 0x01 + fact_id`, `FromRule = 0x02 + rule_id`,
//! `FromNegation = 0x03` (no payload: the step goal already carries the
//! negated goal — the origin duplicates it by construction).

use std::collections::HashMap;

use logic_core::{atom, compound, float, int, var, LogicVar, Number, Term};

use crate::proof_dag::{collect_ids, DerivationOrigin, Proof, ProofDAG, ProofStep};
use crate::{enumerate_all, BodyLiteral, Fact, FactId, KnowledgeBase, Rule, RuleId};

/// Out-of-alphabet term marker. Unreachable by construction: every case
/// builds its KB and query from the closed alphabet above.
const NON_TERM: u8 = 0xFF;

/// First-appearance alpha-slot assigner for variable ids.
#[derive(Default)]
struct Slots {
    map: HashMap<u64, u8>,
}

impl Slots {
    fn slot(&mut self, id: u64) -> u8 {
        if let Some(&s) = self.map.get(&id) {
            return s;
        }
        let s = self.map.len() as u8;
        self.map.insert(id, s);
        s
    }

    /// Assign slots to every var id in `term`, first-appearance order.
    fn assign_term(&mut self, term: &Term) {
        match term {
            Term::Var(v) => {
                self.slot(v.id);
            }
            Term::Compound { args, .. } => {
                for a in args {
                    self.assign_term(a);
                }
            }
            _ => {}
        }
    }

    fn code_term(&mut self, term: &Term, out: &mut Vec<u8>) {
        match term {
            Term::Atom(s) => match s.as_str() {
                "a" => out.push(0x01),
                "b" => out.push(0x02),
                "c" => out.push(0x03),
                "h" => out.push(0x04),
                "z" => out.push(0x05),
                _ => out.push(NON_TERM),
            },
            Term::Num(Number::Int(i)) => match i {
                0 => out.push(0x10),
                1 => out.push(0x11),
                2 => out.push(0x12),
                3 => out.push(0x13),
                4 => out.push(0x14),
                _ => out.push(NON_TERM),
            },
            Term::Num(Number::Float(x)) => {
                if *x == 1.0 {
                    out.push(0x20);
                } else {
                    out.push(NON_TERM);
                }
            }
            Term::Num(Number::Exact(_)) => out.push(NON_TERM),
            Term::Str(s) => {
                if s == "s" {
                    out.push(0x30);
                } else {
                    out.push(NON_TERM);
                }
            }
            Term::Var(v) => out.push(0x80 | self.slot(v.id)),
            Term::Compound { functor, args } => {
                let code = match (functor.as_str(), args.len()) {
                    ("p", 1) => 0x40,
                    ("q", 2) => 0x41,
                    ("edge", 2) => 0x42,
                    ("path", 2) => 0x43,
                    ("father", 2) => 0x44,
                    ("parent", 2) => 0x45,
                    ("s", 1) => 0x46,
                    _ => NON_TERM,
                };
                out.push(code);
                if code != NON_TERM {
                    for a in args {
                        self.code_term(a, out);
                    }
                }
            }
        }
    }
}

/// Project one [`ProofDAG`] plus the walked answers for `query_vars`
/// (in declared order) to bytes. Slots restart per proof: renamed
/// clause vars are proof-local (fresh per attempt), while query vars
/// take the same leading slots in every proof because each proof's
/// traversal starts with its answers in declared order. Per-proof
/// slots keep each proof's bytes independent of its siblings, which
/// keeps the warrant models compositional.
fn project_dag(dag: &ProofDAG, query_vars: &[LogicVar]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(u8::from(dag.truncated));
    out.push(dag.proofs.len() as u8);
    for proof in &dag.proofs {
        let mut slots = Slots::default();
        // Pass 1: assign slots in traversal order — answers first,
        // then steps.
        let mut row = Vec::new();
        for v in query_vars {
            let walked = proof.bindings.walk_var(v);
            slots.assign_term(&walked);
            row.push(walked);
        }
        for step in &proof.steps {
            slots.assign_term(&step.goal);
        }
        // Pass 2: emit.
        out.push(proof.steps.len() as u8);
        for step in &proof.steps {
            slots.code_term(&step.goal, &mut out);
            match &step.origin {
                DerivationOrigin::FromFact(f) => {
                    out.push(0x01);
                    out.push(f.0 as u8);
                }
                DerivationOrigin::FromRule(r) => {
                    out.push(0x02);
                    out.push(r.0 as u8);
                }
                DerivationOrigin::FromNegation { .. } => {
                    out.push(0x03);
                }
                // SLD enumeration never emits LR origins; a closed family
                // reaching one would be a soundness bug in the engine.
                // 0xFE keeps the projection total while distinct from
                // every real origin code.
                _ => out.push(0xFE),
            }
            out.push(step.depth as u8);
        }
        out.push(row.len() as u8);
        for (v, walked) in query_vars.iter().zip(row.iter()) {
            // The slot must already exist (pass 1 walked every answer),
            // but a var that walked to a ground term never got one:
            // assign on demand so every answer carries its var's slot.
            let s = slots.slot(v.id);
            out.push(s);
            slots.code_term(walked, &mut out);
        }
        out.push(proof.via_facts.len() as u8);
        for f in &proof.via_facts {
            out.push(f.0 as u8);
        }
        out.push(proof.via_rules.len() as u8);
        for r in &proof.via_rules {
            out.push(r.0 as u8);
        }
    }
    out.push(u8::from(dag.has_proof()));
    out.push(u8::from(dag.is_conclusively_empty()));
    out
}

fn kb_fact(kb: &mut KnowledgeBase, term: Term) {
    kb.add_fact(Fact::certain(term));
}

fn kb_rule(kb: &mut KnowledgeBase, head: Term, body: Vec<BodyLiteral>) {
    kb.add_rule(Rule::certain(head, body));
}

/// Peano numeral `s^n(z)` for depth-boundary cases.
fn peano(n: usize) -> Term {
    let mut t = atom("z");
    for _ in 0..n {
        t = compound("s", vec![t]);
    }
    t
}

fn run(query: &Term, kb: &KnowledgeBase, vars: &[LogicVar]) -> Vec<u8> {
    project_dag(&enumerate_all(query, kb), vars)
}

/// Summary projection for the limit family: boundary cases pin
/// (truncated, proof/step counts, answers, via-sets), not full step
/// goals — full step serialization is pinned by the sld_* families,
/// and a 1024-step goal dump would bloat the warrant models without
/// adding boundary information.
///
/// ```text
/// [truncated, nproofs, proofs..., has_proof, conclusive]
/// proof = [nsteps_hi, nsteps_lo, nanswers, (slot, termcode)...,
///          nvia_f, via_f..., nvia_r, via_r...]
/// ```
fn project_summary(dag: &ProofDAG, query_vars: &[LogicVar]) -> Vec<u8> {
    let mut slots = Slots::default();
    let mut answers: Vec<Vec<Term>> = Vec::new();
    for proof in &dag.proofs {
        let mut row = Vec::new();
        for v in query_vars {
            let walked = proof.bindings.walk_var(v);
            slots.assign_term(&walked);
            row.push(walked);
        }
        answers.push(row);
    }
    let mut out = Vec::new();
    out.push(u8::from(dag.truncated));
    out.push(dag.proofs.len() as u8);
    for (proof, row) in dag.proofs.iter().zip(answers.iter()) {
        let nsteps = proof.steps.len() as u16;
        out.push((nsteps >> 8) as u8);
        out.push((nsteps & 0xFF) as u8);
        out.push(row.len() as u8);
        for (v, walked) in query_vars.iter().zip(row.iter()) {
            out.push(slots.slot(v.id));
            slots.code_term(walked, &mut out);
        }
        out.push(proof.via_facts.len() as u8);
        for f in &proof.via_facts {
            out.push(f.0 as u8);
        }
        out.push(proof.via_rules.len() as u8);
        for r in &proof.via_rules {
            out.push(r.0 as u8);
        }
    }
    out.push(u8::from(dag.has_proof()));
    out.push(u8::from(dag.is_conclusively_empty()));
    out
}

fn run_summary(query: &Term, kb: &KnowledgeBase, vars: &[LogicVar]) -> Vec<u8> {
    project_summary(&enumerate_all(query, kb), vars)
}

/// Fact-only KBs: matches, order, and the miss walls. 8 cases.
pub fn sld_facts_bytes(code: u64) -> Vec<u8> {
    let x = var("X");
    let mut kb = KnowledgeBase::new();
    match code as usize % 8 {
        // 0: empty KB fails conclusively.
        0 => run(&compound("q", vec![atom("a"), atom("b")]), &kb, &[]),
        // 1: one ground match.
        1 => {
            kb_fact(&mut kb, compound("q", vec![atom("a"), atom("b")]));
            run(&compound("q", vec![atom("a"), atom("b")]), &kb, &[])
        }
        // 2: one answer binding.
        2 => {
            kb_fact(&mut kb, compound("q", vec![atom("a"), atom("b")]));
            run(
                &compound("q", vec![atom("a"), Term::Var(x.clone())]),
                &kb,
                &[x],
            )
        }
        // 3: three matches enumerate in insertion order.
        3 => {
            for i in 0i64..3 {
                kb_fact(&mut kb, compound("q", vec![atom("a"), int(i)]));
            }
            run(
                &compound("q", vec![atom("a"), Term::Var(x.clone())]),
                &kb,
                &[x],
            )
        }
        // 4: functor miss.
        4 => {
            kb_fact(&mut kb, compound("q", vec![atom("a"), atom("b")]));
            run(&compound("p", vec![atom("a")]), &kb, &[])
        }
        // 5: arity wall — q/2 facts never match a q/1 goal.
        5 => {
            kb_fact(&mut kb, compound("q", vec![atom("a"), atom("b")]));
            run(&compound("q", vec![atom("a")]), &kb, &[])
        }
        // 6: numeric-variant wall — Int(1) ≠ Float(1.0).
        6 => {
            kb_fact(&mut kb, compound("q", vec![float(1.0)]));
            run(&compound("q", vec![int(1)]), &kb, &[])
        }
        // 7: unindexable clauses consume ids but never fire — the Var
        // fact takes id 0, so the firing fact projects id 1.
        _ => {
            kb_fact(&mut kb, Term::Var(var("Ghost")));
            kb_fact(&mut kb, compound("q", vec![atom("a"), atom("b")]));
            run(&compound("q", vec![atom("a"), atom("b")]), &kb, &[])
        }
    }
}

/// Rule KBs: chaining, threading, order, and combination. 7 cases.
pub fn sld_rules_bytes(code: u64) -> Vec<u8> {
    let x = var("X");
    let y = var("Y");
    let mut kb = KnowledgeBase::new();
    match code as usize % 7 {
        // 0: one-rule chain, one answer.
        0 => {
            let rx = var("RX");
            let ry = var("RY");
            kb_rule(
                &mut kb,
                compound("parent", vec![Term::Var(rx.clone()), Term::Var(ry.clone())]),
                vec![BodyLiteral::Pos(compound(
                    "father",
                    vec![Term::Var(rx), Term::Var(ry)],
                ))],
            );
            kb_fact(&mut kb, compound("father", vec![atom("a"), atom("b")]));
            let w = var("W");
            run(
                &compound("parent", vec![atom("a"), Term::Var(w.clone())]),
                &kb,
                &[w],
            )
        }
        // 1: shared-variable threading across two body literals.
        1 => {
            kb_fact(&mut kb, compound("edge", vec![atom("a"), atom("b")]));
            kb_fact(&mut kb, compound("edge", vec![atom("b"), atom("c")]));
            let ex = var("EX");
            let ey = var("EY");
            let ez = var("EZ");
            kb_rule(
                &mut kb,
                compound("path", vec![Term::Var(ex.clone()), Term::Var(ey.clone())]),
                vec![
                    BodyLiteral::Pos(compound("edge", vec![Term::Var(ex), Term::Var(ez.clone())])),
                    BodyLiteral::Pos(compound("edge", vec![Term::Var(ez), Term::Var(ey)])),
                ],
            );
            run(&compound("path", vec![atom("a"), atom("c")]), &kb, &[])
        }
        // 2: facts enumerate before rules for the same goal. The
        // rule-body proof leaves X unbound (V aliases X but nothing
        // grounds it), pinning unbound propagation as a self-slot.
        2 => {
            kb_fact(&mut kb, compound("q", vec![atom("a"), atom("b")]));
            kb_fact(&mut kb, compound("s", vec![atom("a")]));
            let ux = var("UX");
            let uy = var("UY");
            kb_rule(
                &mut kb,
                compound("q", vec![Term::Var(ux.clone()), Term::Var(uy.clone())]),
                vec![BodyLiteral::Pos(compound("s", vec![Term::Var(ux)]))],
            );
            run(
                &compound("q", vec![atom("a"), Term::Var(x.clone())]),
                &kb,
                &[x],
            )
        }
        // 3: two rules enumerate in insertion order.
        3 => {
            kb_fact(&mut kb, compound("p", vec![atom("a")]));
            kb_fact(&mut kb, compound("p", vec![atom("b")]));
            let ax = var("AX");
            let ay = var("AY");
            kb_rule(
                &mut kb,
                compound("q", vec![Term::Var(ax.clone()), Term::Var(ay.clone())]),
                vec![BodyLiteral::Pos(compound("p", vec![Term::Var(ax)]))],
            );
            let bx = var("BX");
            let by = var("BY");
            kb_rule(
                &mut kb,
                compound("q", vec![Term::Var(bx.clone()), Term::Var(by.clone())]),
                vec![BodyLiteral::Pos(compound("p", vec![Term::Var(by)]))],
            );
            run(&compound("q", vec![atom("a"), atom("b")]), &kb, &[])
        }
        // 4: rule with an unprovable body fails conclusively.
        4 => {
            let rx = var("RX");
            kb_rule(
                &mut kb,
                compound("p", vec![Term::Var(rx.clone())]),
                vec![BodyLiteral::Pos(compound(
                    "q",
                    vec![Term::Var(rx.clone()), Term::Var(rx)],
                ))],
            );
            run(&compound("p", vec![atom("a")]), &kb, &[])
        }
        // 5: independent body literals combine cartesianly (2x2 = 4),
        // first-literal-major order.
        5 => {
            kb_fact(&mut kb, compound("p", vec![atom("a")]));
            kb_fact(&mut kb, compound("p", vec![atom("b")]));
            let rx = var("RX");
            let ry = var("RY");
            kb_rule(
                &mut kb,
                compound("q", vec![Term::Var(rx.clone()), Term::Var(ry.clone())]),
                vec![
                    BodyLiteral::Pos(compound("p", vec![Term::Var(rx)])),
                    BodyLiteral::Pos(compound("p", vec![Term::Var(ry)])),
                ],
            );
            run(
                &compound("q", vec![Term::Var(x.clone()), Term::Var(y.clone())]),
                &kb,
                &[x, y],
            )
        }
        // 6: path(a, c) — direct edge plus via-b.
        _ => {
            kb_fact(&mut kb, compound("edge", vec![atom("a"), atom("b")]));
            kb_fact(&mut kb, compound("edge", vec![atom("b"), atom("c")]));
            kb_fact(&mut kb, compound("edge", vec![atom("a"), atom("c")]));
            let ax = var("AX");
            let ay = var("AY");
            kb_rule(
                &mut kb,
                compound("path", vec![Term::Var(ax.clone()), Term::Var(ay.clone())]),
                vec![BodyLiteral::Pos(compound(
                    "edge",
                    vec![Term::Var(ax), Term::Var(ay)],
                ))],
            );
            let bx = var("BX");
            let by = var("BY");
            let bz = var("BZ");
            kb_rule(
                &mut kb,
                compound("path", vec![Term::Var(bx.clone()), Term::Var(by.clone())]),
                vec![
                    BodyLiteral::Pos(compound("edge", vec![Term::Var(bx), Term::Var(bz.clone())])),
                    BodyLiteral::Pos(compound("path", vec![Term::Var(bz), Term::Var(by)])),
                ],
            );
            run(&compound("path", vec![atom("a"), atom("c")]), &kb, &[])
        }
    }
}

/// Negation-as-failure: firing, blocking, order, and sharing. 5 cases.
pub fn sld_negation_bytes(code: u64) -> Vec<u8> {
    let mut kb = KnowledgeBase::new();
    match code as usize % 5 {
        // 0: unprovable guard fires; the absence is recorded as a
        // FromNegation step and contributes no clause ids.
        0 => {
            let rx = var("RX");
            let ry = var("RY");
            kb_rule(
                &mut kb,
                compound("q", vec![Term::Var(rx.clone()), Term::Var(ry.clone())]),
                vec![BodyLiteral::Neg(compound("p", vec![Term::Var(rx)]))],
            );
            run(&compound("q", vec![atom("a"), atom("b")]), &kb, &[])
        }
        // 1: provable guard blocks the rule.
        1 => {
            kb_fact(&mut kb, compound("p", vec![atom("a")]));
            let rx = var("RX");
            let ry = var("RY");
            kb_rule(
                &mut kb,
                compound("q", vec![Term::Var(rx.clone()), Term::Var(ry.clone())]),
                vec![BodyLiteral::Neg(compound("p", vec![Term::Var(rx)]))],
            );
            run(&compound("q", vec![atom("a"), atom("b")]), &kb, &[])
        }
        // 2: NAF binds nothing and its step precedes the rest.
        2 => {
            kb_fact(&mut kb, compound("p", vec![atom("b")]));
            let rx = var("RX");
            let ry = var("RY");
            kb_rule(
                &mut kb,
                compound("q", vec![Term::Var(rx.clone()), Term::Var(ry.clone())]),
                vec![
                    BodyLiteral::Neg(compound("p", vec![Term::Var(rx)])),
                    BodyLiteral::Pos(compound("p", vec![Term::Var(ry)])),
                ],
            );
            let y = var("Y");
            run(
                &compound("q", vec![atom("a"), Term::Var(y.clone())]),
                &kb,
                &[y],
            )
        }
        // 3: shared variable — the guard sees the outer binding.
        3 => {
            kb_fact(&mut kb, compound("father", vec![atom("a"), atom("b")]));
            kb_fact(&mut kb, compound("father", vec![atom("a"), atom("c")]));
            kb_fact(&mut kb, compound("q", vec![atom("a"), atom("b")]));
            let rx = var("RX");
            let ry = var("RY");
            kb_rule(
                &mut kb,
                compound("parent", vec![Term::Var(rx.clone()), Term::Var(ry.clone())]),
                vec![
                    BodyLiteral::Pos(compound(
                        "father",
                        vec![Term::Var(rx.clone()), Term::Var(ry.clone())],
                    )),
                    BodyLiteral::Neg(compound("q", vec![Term::Var(rx), Term::Var(ry)])),
                ],
            );
            let y = var("Y");
            run(
                &compound("parent", vec![atom("a"), Term::Var(y.clone())]),
                &kb,
                &[y],
            )
        }
        // 4: negation sees rule-derived proofs, not just facts.
        _ => {
            kb_fact(&mut kb, compound("s", vec![atom("a")]));
            let ax = var("AX");
            kb_rule(
                &mut kb,
                compound("p", vec![Term::Var(ax.clone())]),
                vec![BodyLiteral::Pos(compound("s", vec![Term::Var(ax)]))],
            );
            let rx = var("RX");
            let ry = var("RY");
            kb_rule(
                &mut kb,
                compound("q", vec![Term::Var(rx.clone()), Term::Var(ry.clone())]),
                vec![BodyLiteral::Neg(compound("p", vec![Term::Var(rx)]))],
            );
            run(&compound("q", vec![atom("a"), atom("b")]), &kb, &[])
        }
    }
}

/// Resolution limits: abstention is honest — truncated with zero
/// proofs, never a partial list. 6 cases, one per guard plus the
/// success sides of the two exact boundaries.
///
/// Guard arithmetic (verified by running): each body literal costs one
/// frame level, so literal 255 enters `solve` at frames = 256 and the
/// 255-body truncates while the 254-body succeeds (255 steps). Each
/// rule nesting costs one depth and ~two frames, so peano-128 enters
/// level 128 with depth = frames/2 = 128 and the depth guard fires
/// first, while peano-127 (depth 127, frames 254) succeeds.
pub fn sld_limits_bytes(code: u64) -> Vec<u8> {
    let mut kb = KnowledgeBase::new();
    match code as usize % 6 {
        // 0: self-recursion with no base case abstains.
        0 => {
            let rx = var("RX");
            kb_rule(
                &mut kb,
                compound("p", vec![Term::Var(rx.clone())]),
                vec![BodyLiteral::Pos(compound("p", vec![Term::Var(rx)]))],
            );
            run_summary(&compound("p", vec![atom("a")]), &kb, &[])
        }
        // 1: 1025 conjuncts exceed MAX_BODY_CONJUNCTS (length guard).
        1 => {
            kb_rule(
                &mut kb,
                compound("q", vec![atom("a"), atom("b")]),
                wide_body(1025),
            );
            run_summary(&compound("q", vec![atom("a"), atom("b")]), &kb, &[])
        }
        // 2: 254 conjuncts succeed (255 steps).
        2 => {
            kb_fact(&mut kb, compound("p", vec![atom("a")]));
            kb_rule(
                &mut kb,
                compound("q", vec![atom("a"), atom("b")]),
                wide_body(254),
            );
            run_summary(&compound("q", vec![atom("a"), atom("b")]), &kb, &[])
        }
        // 3: 255 conjuncts exceed MAX_RESOLVER_FRAMES (frames guard).
        3 => {
            kb_fact(&mut kb, compound("p", vec![atom("a")]));
            kb_rule(
                &mut kb,
                compound("q", vec![atom("a"), atom("b")]),
                wide_body(255),
            );
            run_summary(&compound("q", vec![atom("a"), atom("b")]), &kb, &[])
        }
        // 4: peano-128 nesting hits MAX_SLD_DEPTH (depth guard).
        4 => {
            kb_fact(&mut kb, compound("p", vec![atom("z")]));
            let rx = var("RX");
            kb_rule(
                &mut kb,
                compound("p", vec![compound("s", vec![Term::Var(rx.clone())])]),
                vec![BodyLiteral::Pos(compound("p", vec![Term::Var(rx)]))],
            );
            run_summary(&compound("p", vec![peano(128)]), &kb, &[])
        }
        // 5: peano-127 nesting succeeds (128 steps).
        _ => {
            kb_fact(&mut kb, compound("p", vec![atom("z")]));
            let rx = var("RX");
            kb_rule(
                &mut kb,
                compound("p", vec![compound("s", vec![Term::Var(rx.clone())])]),
                vec![BodyLiteral::Pos(compound("p", vec![Term::Var(rx)]))],
            );
            run_summary(&compound("p", vec![peano(127)]), &kb, &[])
        }
    }
}

/// A body of `n` identical `p(a)` conjuncts for the width boundaries.
fn wide_body(n: usize) -> Vec<BodyLiteral> {
    [BodyLiteral::Pos(compound("p", vec![atom("a")]))]
        .iter()
        .cloned()
        .cycle()
        .take(n)
        .collect()
}

/// DAG query ops over hand-built DAGs: flags, id sets, and the
/// `collect_ids` arms (including the LR variants and the
/// negation-contributes-nothing law). 5 cases.
pub fn dag_queries_bytes(code: u64) -> Vec<u8> {
    match code as usize % 5 {
        // 0: empty, complete.
        0 => {
            let dag = ProofDAG {
                root_query: atom("q"),
                proofs: vec![],
                truncated: false,
            };
            query_bytes(&dag)
        }
        // 1: empty, truncated — NOT conclusively empty.
        1 => {
            let dag = ProofDAG {
                root_query: atom("q"),
                proofs: vec![],
                truncated: true,
            };
            query_bytes(&dag)
        }
        // 2: id sets sort and dedup across proofs.
        2 => {
            let dag = ProofDAG {
                root_query: atom("q"),
                proofs: vec![
                    bare_proof(vec![FactId(2)], vec![RuleId(1)]),
                    bare_proof(vec![FactId(0), FactId(2)], vec![RuleId(1), RuleId(0)]),
                ],
                truncated: false,
            };
            query_bytes(&dag)
        }
        // 3: collect_ids takes facts/rules, skips negation.
        3 => {
            let steps = vec![
                ProofStep {
                    goal: atom("a"),
                    origin: DerivationOrigin::FromFact(FactId(4)),
                    depth: 0,
                },
                ProofStep {
                    goal: atom("b"),
                    origin: DerivationOrigin::FromNegation { goal: atom("b") },
                    depth: 1,
                },
                ProofStep {
                    goal: atom("c"),
                    origin: DerivationOrigin::FromRule(RuleId(7)),
                    depth: 1,
                },
            ];
            let (facts, rules) = collect_ids(&steps);
            let mut out = vec![facts.len() as u8];
            for f in &facts {
                out.push(f.0 as u8);
            }
            out.push(rules.len() as u8);
            for r in &rules {
                out.push(r.0 as u8);
            }
            out
        }
        // 4: collect_ids LR arms — prior adds nothing, contribution
        // unions inline ids with its nested proof's, predicate-gated
        // contributes only its observation id.
        _ => {
            let nested = bare_proof(vec![FactId(7)], vec![RuleId(9)]);
            let steps = vec![
                ProofStep {
                    goal: atom("a"),
                    origin: DerivationOrigin::FromPrior {
                        clause_id: crate::PriorClauseId(0),
                        prior_logit: 0.0,
                    },
                    depth: 0,
                },
                ProofStep {
                    goal: atom("b"),
                    origin: DerivationOrigin::FromContribution {
                        clause_id: crate::ContributionClauseId(0),
                        evidence_fact_ids: vec![FactId(5)],
                        evidence_proof: Some(Box::new(nested)),
                        logit_delta: 0.0,
                    },
                    depth: 0,
                },
                ProofStep {
                    goal: atom("c"),
                    origin: DerivationOrigin::FromPredicateContribution {
                        clause_id: crate::PredicateContributionClauseId(0),
                        slot: "slot".to_string(),
                        observation_fact_id: Some(FactId(11)),
                        op: crate::lr_aggregate::CmpOp::Ge,
                        threshold: 0.0,
                        threshold_exact: None,
                        observed: 0.0,
                        observed_exact: None,
                        logit_delta: 0.0,
                    },
                    depth: 0,
                },
            ];
            let (facts, rules) = collect_ids(&steps);
            let mut out = vec![facts.len() as u8];
            for f in &facts {
                out.push(f.0 as u8);
            }
            out.push(rules.len() as u8);
            for r in &rules {
                out.push(r.0 as u8);
            }
            out
        }
    }
}

fn bare_proof(via_facts: Vec<FactId>, via_rules: Vec<RuleId>) -> Proof {
    Proof {
        bindings: logic_core::Substitution::empty(),
        steps: vec![],
        via_facts,
        via_rules,
        posterior_logit: None,
        posterior_probability: None,
    }
}

fn query_bytes(dag: &ProofDAG) -> Vec<u8> {
    let mut out = vec![
        u8::from(dag.has_proof()),
        u8::from(dag.is_conclusively_empty()),
    ];
    let facts = dag.all_fact_ids();
    out.push(facts.len() as u8);
    for f in &facts {
        out.push(f.0 as u8);
    }
    let rules = dag.all_rule_ids();
    out.push(rules.len() as u8);
    for r in &rules {
        out.push(r.0 as u8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_vectors() {
        // 0: empty KB fails conclusively.
        assert_eq!(sld_facts_bytes(0), vec![0, 0, 0, 1]);
        // 1: one ground match: 1 step, goal q(a,b), FromFact(0) at
        // depth 0, no answers, via_f=[0].
        assert_eq!(
            sld_facts_bytes(1),
            vec![0, 1, 1, 0x41, 0x01, 0x02, 0x01, 0x00, 0x00, 0, 1, 0, 0, 1, 0]
        );
        // 2: answer X->b in slot 0; the step goal still carries the
        // pre-unification query var (0x80).
        assert_eq!(
            sld_facts_bytes(2),
            vec![0, 1, 1, 0x41, 0x01, 0x80, 0x01, 0x00, 0x00, 1, 0, 0x02, 1, 0, 0, 1, 0]
        );
        // 3: three matches in insertion order, shared slot 0.
        let p = |k: u8| vec![1, 0x41, 0x01, 0x80, 0x01, k, 0x00, 1, 0, 0x10 + k, 1, k, 0];
        let mut v3 = vec![0, 3];
        v3.extend(p(0));
        v3.extend(p(1));
        v3.extend(p(2));
        v3.extend([1, 0]);
        assert_eq!(sld_facts_bytes(3), v3);
        // 4/5/6: functor miss, arity wall, variant wall.
        assert_eq!(sld_facts_bytes(4), vec![0, 0, 0, 1]);
        assert_eq!(sld_facts_bytes(5), vec![0, 0, 0, 1]);
        assert_eq!(sld_facts_bytes(6), vec![0, 0, 0, 1]);
        // 7: the Var fact consumes id 0 without firing; q(a,b) is id 1.
        assert_eq!(
            sld_facts_bytes(7),
            vec![0, 1, 1, 0x41, 0x01, 0x02, 0x01, 0x01, 0x00, 0, 1, 1, 0, 1, 0]
        );
        // Remainder selection: 8 ≡ 0, 1000000 ≡ 0 (mod 8).
        assert_eq!(sld_facts_bytes(8), sld_facts_bytes(0));
        assert_eq!(sld_facts_bytes(1_000_000), sld_facts_bytes(0));
    }

    #[test]
    fn dag_vectors() {
        // 0: empty + complete. 1: empty + truncated is NOT conclusive.
        assert_eq!(dag_queries_bytes(0), vec![0, 1, 0, 0]);
        assert_eq!(dag_queries_bytes(1), vec![0, 0, 0, 0]);
        // 2: id sets sort and dedup across proofs.
        assert_eq!(dag_queries_bytes(2), vec![1, 0, 2, 0, 2, 2, 0, 1]);
        // 3: negation contributes no ids.
        assert_eq!(dag_queries_bytes(3), vec![1, 4, 1, 7]);
        // 4: LR arms — prior nothing, contribution unions inline +
        // nested, predicate-gated only its observation.
        assert_eq!(dag_queries_bytes(4), vec![3, 5, 7, 11, 1, 9]);
        // Remainder selection: 5 ≡ 0, 1000000 ≡ 0 (mod 5).
        assert_eq!(dag_queries_bytes(5), dag_queries_bytes(0));
        assert_eq!(dag_queries_bytes(1_000_000), dag_queries_bytes(0));
    }

    #[test]
    fn rules_vectors() {
        // Body goals carry renamed vars (walk is shallow): the rule
        // step shows the caller goal, body steps show fresh slots.
        // 0: chain — answer W->b; body goal father(s1, s2).
        assert_eq!(
            sld_rules_bytes(0),
            vec![
                0, 1, 2, 0x45, 0x01, 0x80, 0x02, 0x00, 0x00, 0x44, 0x81, 0x82, 0x01, 0x00, 0x01, 1,
                0, 0x02, 1, 0, 1, 0, 1, 0
            ]
        );
        // 1: threading — middle goal edge(s0, s1), last edge(s1, s2):
        // the shared EZ renames once, seen in both literals.
        assert_eq!(
            sld_rules_bytes(1),
            vec![
                0, 1, 3, 0x43, 0x01, 0x03, 0x02, 0x00, 0x00, 0x42, 0x80, 0x81, 0x01, 0x00, 0x01,
                0x42, 0x81, 0x82, 0x01, 0x01, 0x01, 0, 2, 0, 1, 1, 0, 1, 0
            ]
        );
        // 2: fact-proof first, then the rule proof. The rule proof's
        // answer is (1, 0x80): var-var unification binds LEFT to RIGHT
        // (X->UY'), so walking X yields the rule var UY' (slot 0, seen
        // first in the answer), while X itself is slot 1.
        assert_eq!(
            sld_rules_bytes(2),
            vec![
                0, 2, 1, 0x41, 0x01, 0x80, 0x01, 0x00, 0x00, 1, 0, 0x02, 1, 0, 0, 2, 0x41, 0x01,
                0x81, 0x02, 0x00, 0x00, 0x46, 0x82, 0x01, 0x01, 0x01, 1, 1, 0x80, 1, 1, 1, 0, 1, 0
            ]
        );
        // 3: two rules in insertion order; body goals are both p(s0)
        // (per-proof slots), distinguished by via ids.
        assert_eq!(
            sld_rules_bytes(3),
            vec![
                0, 2, 2, 0x41, 0x01, 0x02, 0x02, 0x00, 0x00, 0x40, 0x80, 0x01, 0x00, 0x01, 0, 1, 0,
                1, 0, 2, 0x41, 0x01, 0x02, 0x02, 0x01, 0x00, 0x40, 0x80, 0x01, 0x01, 0x01, 0, 1, 1,
                1, 1, 1, 0
            ]
        );
        // 4: unprovable body fails conclusively.
        assert_eq!(sld_rules_bytes(4), vec![0, 0, 0, 1]);
        // 5: cartesian 2x2, first-literal-major: (a,a),(a,b),(b,a),(b,b).
        // Body goals are p(s2), p(s3) in every proof; answers vary.
        let p = |tx: u8, ty: u8, fx: u8, fy: u8| {
            let mut v = vec![3, 0x41, 0x80, 0x81, 0x02, 0x00, 0x00];
            v.extend([0x40, 0x82, 0x01, fx, 0x01]);
            v.extend([0x40, 0x83, 0x01, fy, 0x01]);
            v.extend([2, 0, tx, 1, ty]);
            let mut f = vec![fx, fy];
            f.sort();
            f.dedup();
            v.push(f.len() as u8);
            v.extend(f);
            v.extend([1, 0]);
            v
        };
        let mut v5 = vec![0, 4];
        v5.extend(p(0x01, 0x01, 0, 0));
        v5.extend(p(0x01, 0x02, 0, 1));
        v5.extend(p(0x02, 0x01, 1, 0));
        v5.extend(p(0x02, 0x02, 1, 1));
        v5.extend([1, 0]);
        assert_eq!(sld_rules_bytes(5), v5);
        // 6: direct edge plus via-b; per-proof slots restart.
        assert_eq!(
            sld_rules_bytes(6),
            vec![
                0, 2, 2, 0x43, 0x01, 0x03, 0x02, 0x00, 0x00, 0x42, 0x80, 0x81, 0x01, 0x02, 0x01, 0,
                1, 2, 1, 0, 4, 0x43, 0x01, 0x03, 0x02, 0x01, 0x00, 0x42, 0x80, 0x81, 0x01, 0x00,
                0x01, 0x43, 0x81, 0x82, 0x02, 0x00, 0x01, 0x42, 0x83, 0x84, 0x01, 0x01, 0x02, 0, 2,
                0, 1, 2, 0, 1, 1, 0
            ]
        );
        // Remainder selection: 7 ≡ 0, 1000000 ≡ 1 (mod 7).
        assert_eq!(sld_rules_bytes(7), sld_rules_bytes(0));
        assert_eq!(sld_rules_bytes(1_000_000), sld_rules_bytes(1));
    }

    #[test]
    fn negation_vectors() {
        // 0: guard fires; neg goal p(s0), no clause ids.
        assert_eq!(
            sld_negation_bytes(0),
            vec![
                0, 1, 2, 0x41, 0x01, 0x02, 0x02, 0x00, 0x00, 0x40, 0x80, 0x03, 0x01, 0, 0, 1, 0, 1,
                0
            ]
        );
        // 1: provable guard blocks.
        assert_eq!(sld_negation_bytes(1), vec![0, 0, 0, 1]);
        // 2: NAF binds nothing; neg step precedes the rest; Y->b.
        assert_eq!(
            sld_negation_bytes(2),
            vec![
                0, 1, 3, 0x41, 0x01, 0x80, 0x02, 0x00, 0x00, 0x40, 0x81, 0x03, 0x01, 0x40, 0x82,
                0x01, 0x00, 0x01, 1, 0, 0x02, 1, 0, 1, 0, 1, 0
            ]
        );
        // 3: shared var — Y->b dies in the guard, Y->c survives.
        assert_eq!(
            sld_negation_bytes(3),
            vec![
                0, 1, 3, 0x45, 0x01, 0x80, 0x02, 0x00, 0x00, 0x44, 0x81, 0x82, 0x01, 0x01, 0x01,
                0x41, 0x81, 0x82, 0x03, 0x01, 1, 0, 0x03, 1, 1, 1, 0, 1, 0
            ]
        );
        // 4: negation sees rule-derived proofs.
        assert_eq!(sld_negation_bytes(4), vec![0, 0, 0, 1]);
        // Remainder selection: 5 ≡ 0, 1000000 ≡ 0 (mod 5).
        assert_eq!(sld_negation_bytes(5), sld_negation_bytes(0));
        assert_eq!(sld_negation_bytes(1_000_000), sld_negation_bytes(0));
    }

    #[test]
    fn limits_vectors() {
        // 0: self-recursion abstains (depth). 1: 1025 conjuncts
        // abstain (length guard).
        assert_eq!(sld_limits_bytes(0), vec![1, 0, 0, 0]);
        assert_eq!(sld_limits_bytes(1), vec![1, 0, 0, 0]);
        // 2: 254 conjuncts — 255 steps. 3: 255 conjuncts abstain
        // (frames guard).
        assert_eq!(
            sld_limits_bytes(2),
            vec![0, 1, 0x00, 0xFF, 0, 1, 0, 1, 0, 1, 0]
        );
        assert_eq!(sld_limits_bytes(3), vec![1, 0, 0, 0]);
        // 4: peano-128 hits MAX_SLD_DEPTH. 5: peano-127 — 128 steps.
        assert_eq!(sld_limits_bytes(4), vec![1, 0, 0, 0]);
        assert_eq!(
            sld_limits_bytes(5),
            vec![0, 1, 0x00, 0x80, 0, 1, 0, 1, 0, 1, 0]
        );
        // Remainder selection: 6 ≡ 0, 1000000 ≡ 4 (mod 6).
        assert_eq!(sld_limits_bytes(6), sld_limits_bytes(0));
        assert_eq!(sld_limits_bytes(1_000_000), sld_limits_bytes(4));
    }
}
