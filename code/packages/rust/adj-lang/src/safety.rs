//! # safety — two static checks on the rules of a lowered program
//!
//! The engine evaluates a `rule` by SLD resolution and reads `not` as
//! negation-as-failure. Two shapes of rule make that reading meaningless, and
//! both are visible without running anything, so lowering rejects them.
//!
//! ## 1. Range restriction (safety)
//!
//! Every variable in a rule **head** must appear in some positive body
//! literal, and every variable in a **negated** literal must appear in a
//! positive literal written **before** it: the engine proves a body left to
//! right, so a later binder comes too late.
//!
//! ```text
//!   h($X) :- a, not b($X).     unsafe: nothing gives $X a value
//!   h($X) :- c($X), not b($X). safe: c($X) binds $X
//!   h($X) :- not b($X), c($X). unsafe: $X is still free under `not`
//! ```
//!
//! An unbound variable under `not` asks "is there NO b at all?" rather than
//! "is b false of this X?", and an unbound head variable yields an answer such
//! as `Y = X`, which names nothing.
//!
//! ## 2. Stratification
//!
//! Draw one node per predicate (name and arity) and an edge from a rule's head
//! to each predicate in its body, marked when the literal is negated. A cycle
//! that passes through a marked edge means a predicate depends on its own
//! absence:
//!
//! ```text
//!   p :- not q.        p ──not──▶ q
//!   q :- not p.        q ──not──▶ p
//! ```
//!
//! Here neither `p` nor `q` has a meaning that does not depend on which one is
//! asked first. Positive recursion (`ancestor :- parent, ancestor`) is fine.
//!
//! A marked edge `h -> b` lies on a cycle exactly when `h` and `b` are in the
//! same strongly connected component, so one linear SCC pass decides it. The
//! pass keeps its own stack: a long chain of rules must not overflow ours.

use std::collections::{BTreeMap, HashSet};

use logic_core::Term;
use logic_engine::BodyLiteral;

use crate::lower::LowerError;

/// A rule as the checks see it: its head and its body.
pub(crate) type RuleShape = (Term, Vec<BodyLiteral>);

/// Run both checks over every rule. Safety is checked first, rule by rule in
/// source order, so the diagnostic is deterministic.
pub(crate) fn check_rules(rules: &[RuleShape]) -> Result<(), LowerError> {
    for (head, body) in rules {
        check_range_restriction(head, body)?;
    }
    check_stratified(rules)
}

/// Append every variable occurring in `term`, left to right.
fn variables<'a>(term: &'a Term, out: &mut Vec<&'a Term>) {
    match term {
        Term::Var(_) => out.push(term),
        Term::Compound { args, .. } => args.iter().for_each(|arg| variables(arg, out)),
        Term::Atom(_) | Term::Num(_) | Term::Str(_) => {}
    }
}

fn check_range_restriction(head: &Term, body: &[BodyLiteral]) -> Result<(), LowerError> {
    let unsafe_variable = |term: &Term, bound: &HashSet<u64>, position: &'static str| {
        let mut used = Vec::new();
        variables(term, &mut used);
        used.into_iter()
            .find(|v| !matches!(v, Term::Var(var) if bound.contains(&var.id)))
            .map(|free| LowerError::UnsafeVariable {
                variable: free.to_string(),
                position,
                rule_head: head.to_string(),
            })
    };
    // Walk the body in proof order, so `bound` is what is known at each `not`.
    let mut bound = HashSet::new();
    for literal in body {
        match literal {
            BodyLiteral::Pos(term) => {
                let mut found = Vec::new();
                variables(term, &mut found);
                bound.extend(found.into_iter().filter_map(|v| match v {
                    Term::Var(var) => Some(var.id),
                    _ => None,
                }));
            }
            BodyLiteral::Neg(term) => {
                if let Some(error) = unsafe_variable(term, &bound, "negated literal") {
                    return Err(error);
                }
            }
        }
    }
    unsafe_variable(head, &bound, "head").map_or(Ok(()), Err)
}

/// The predicate a term belongs to: its name and arity. A term that is not an
/// atom or compound (a bare variable, say) names no predicate.
fn predicate(term: &Term) -> Option<(&str, usize)> {
    match term {
        Term::Atom(name) => Some((name, 0)),
        Term::Compound { functor, args } => Some((functor, args.len())),
        Term::Var(_) | Term::Num(_) | Term::Str(_) => None,
    }
}

fn check_stratified(rules: &[RuleShape]) -> Result<(), LowerError> {
    // Number the predicates as they are met, and collect the edges.
    let mut ids: BTreeMap<(&str, usize), usize> = BTreeMap::new();
    let mut names: Vec<String> = Vec::new();
    let mut intern = |key| {
        let next = ids.len();
        let id = *ids.entry(key).or_insert(next);
        if id == names.len() {
            let (name, arity): (&str, usize) = key;
            names.push(format!("{name}/{arity}"));
        }
        id
    };
    let mut edges: Vec<(usize, usize, bool)> = Vec::new();
    for (head, body) in rules {
        let Some(head_key) = predicate(head) else {
            continue;
        };
        let from = intern(head_key);
        for literal in body {
            let (term, negated) = match literal {
                BodyLiteral::Pos(term) => (term, false),
                BodyLiteral::Neg(term) => (term, true),
            };
            if let Some(key) = predicate(term) {
                edges.push((from, intern(key), negated));
            }
        }
    }

    let component = strongly_connected_components(names.len(), &edges);
    match edges
        .iter()
        .find(|(from, to, negated)| *negated && component[*from] == component[*to])
    {
        Some((from, to, _)) => Err(LowerError::NegationCycle {
            predicate: names[*from].clone(),
            negated: names[*to].clone(),
        }),
        None => Ok(()),
    }
}

/// Kosaraju's algorithm with explicit stacks. Returns, for each node, the
/// number of the strongly connected component it belongs to.
fn strongly_connected_components(nodes: usize, edges: &[(usize, usize, bool)]) -> Vec<usize> {
    let mut forward = vec![Vec::new(); nodes];
    let mut backward = vec![Vec::new(); nodes];
    for &(from, to, _) in edges {
        forward[from].push(to);
        backward[to].push(from);
    }

    // Pass 1: record nodes in order of DFS completion.
    let mut seen = vec![false; nodes];
    let mut finished = Vec::with_capacity(nodes);
    for root in 0..nodes {
        if seen[root] {
            continue;
        }
        seen[root] = true;
        let mut stack = vec![(root, 0usize)];
        while let Some((node, next)) = stack.pop() {
            match forward[node].get(next) {
                Some(&child) => {
                    stack.push((node, next + 1));
                    if !seen[child] {
                        seen[child] = true;
                        stack.push((child, 0));
                    }
                }
                None => finished.push(node),
            }
        }
    }

    // Pass 2: flood the reversed graph in reverse completion order.
    let mut component = vec![usize::MAX; nodes];
    for (label, &root) in finished.iter().rev().enumerate() {
        if component[root] != usize::MAX {
            continue;
        }
        component[root] = label;
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            for &previous in &backward[node] {
                if component[previous] == usize::MAX {
                    component[previous] = label;
                    stack.push(previous);
                }
            }
        }
    }
    component
}
