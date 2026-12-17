//! # Warrant-evidence projections for unification (logic-core slice 1)
//!
//! Small public shims over [`unify`](crate::unify) that exist so the
//! `logic-core` warrant can pin first-order unification through the evidence
//! harness. A Warrant operation cannot take a `Term` (bindings map Warrant
//! parameters to Rust parameters 1:1, and only scalars/bytes cross), so each
//! shim below selects one scripted `(left, right, substitution)` triple from
//! a `u64` code, runs it through the real [`unify`](crate::unify), and
//! projects the outcome to bytes: a success flag, then the resulting
//! bindings in ascending variable-id order with each bound term encoded by
//! [`term_code`]. Anything outside the closed alphabet projects to the
//! sentinel `NON_TERM`, so an unexpected term fails visibly instead of
//! vanishing.
//!
//! The families have closed-form oracles (ground equalities, single binds,
//! fixed compounds, occurs refusals), which is what makes them warrantable:
//! Warrant models cannot walk substitutions, so slice 1 covers scripted
//! *cases*, not arbitrary terms. Stated gaps (see the warrant document):
//! `Display` policies, [`Number::to_f64_lossy`](crate::Number::to_f64_lossy),
//! general `Exact` values, [`LogicVar::fresh`](crate::LogicVar::fresh) id
//! allocation, terms deeper than the family cap, and the unimplemented
//! LP00 `get`/`reify` API.
//!
//! Construction is always bounded: every case builds a fixed small term
//! pair (depth at most 6, variable ids 0..=2, no `fresh()` calls so the
//! process-global id counter is never touched), and the `u64` code selects
//! by remainder, so every input maps to a defined case. There is no size
//! family and no saturation-to-smaller: identical-spine success is the one
//! outcome whose size-independence a stack overflow could break, so depth
//! lives only in the fixed builders, never in a quantified domain.
//! `unify` itself never panics in-domain (map operations and clones only),
//! and `None` is an in-domain failure carried by the flag byte, so these
//! shims need no `Result` twin and contain no panic path.
//!
//! Three designated shapes sit outside the alphabet on purpose: the
//! functor `q`, `p`/2, and `f`/1. `q` and `f`/1 appear only in failing
//! pairs; `p`/2 also appears in succeeding pairs, but no success binding
//! ever holds a non-alphabet term, so none of the three can ever reach a
//! projection (anything unexpected hits NON_TERM and fails visibly).

use crate::{
    atom, compound, float, int, logic_list, string, unify, LogicVar, Number, Substitution, Term,
};

/// Sentinel for a term outside the closed alphabet (fails visibly).
const NON_TERM: u8 = 0xFF;

/// Closed-alphabet term codes: atoms `a`/`b`/`[]`, ints 0..=4, string
/// `"s"`, vars 0..=2, compounds `p`/1 + `f`/2 + `./2`, floats
/// 1.0/-0.0/+0.0/NaN, and `Exact(1)`.
fn term_code(term: &Term) -> Vec<u8> {
    match term {
        Term::Atom(s) if s == "a" => vec![0x10],
        Term::Atom(s) if s == "b" => vec![0x11],
        Term::Atom(s) if s == "[]" => vec![0x12],
        Term::Num(Number::Int(n)) if (0..=4).contains(n) => vec![0x20 + *n as u8],
        Term::Str(s) if s == "s" => vec![0x30],
        Term::Var(v) if v.id <= 2 => vec![0x40 + v.id as u8],
        Term::Compound { functor, args } if functor == "p" && args.len() == 1 => {
            let mut out = vec![0x50];
            out.extend(term_code(&args[0]));
            out
        }
        Term::Compound { functor, args } if functor == "f" && args.len() == 2 => {
            let mut out = vec![0x60];
            out.extend(term_code(&args[0]));
            out.extend(term_code(&args[1]));
            out
        }
        Term::Compound { functor, args } if functor == "." && args.len() == 2 => {
            let mut out = vec![0x61];
            out.extend(term_code(&args[0]));
            out.extend(term_code(&args[1]));
            out
        }
        Term::Num(Number::Float(x)) if x.is_nan() => vec![0x72],
        Term::Num(Number::Float(x)) if *x == 1.0 => vec![0x70],
        // `==` cannot tell the zeros apart, so the sign bit decides.
        Term::Num(Number::Float(x)) if *x == 0.0 && x.is_sign_negative() => vec![0x71],
        Term::Num(Number::Float(x)) if *x == 0.0 => vec![0x73],
        Term::Num(Number::Exact(d)) if *d == bignum_core::BigDecimal::from_i64(1) => vec![0x78],
        _ => vec![NON_TERM],
    }
}

/// Project a `unify` outcome: `[0x01, count, entries...]` on success with
/// one `(var_id, term_code...)` entry per binding in ascending id order, or
/// `[0x00]` on failure. Families only ever bind ids 0..=2 (unify binds
/// only variables present in its inputs), so the `u8` narrowing below is
/// total over every reachable substitution.
fn project(result: Option<Substitution>) -> Vec<u8> {
    match result {
        None => vec![0x00],
        Some(subst) => {
            let mut out = vec![0x01, u8::try_from(subst.bindings.len()).unwrap_or(NON_TERM)];
            let mut ids: Vec<u64> = subst.bindings.keys().copied().collect();
            ids.sort_unstable();
            for id in ids {
                out.push(u8::try_from(id).unwrap_or(NON_TERM));
                // The id came from the map's own key set, so the lookup
                // cannot miss; the fallback keeps the projection total.
                match subst.bindings.get(&id) {
                    Some(term) => out.extend(term_code(term)),
                    None => out.push(NON_TERM),
                }
            }
            out
        }
    }
}

/// A variable with an explicit id (never `fresh()`: the process-global
/// counter would make outcomes depend on call history).
fn v(id: u64) -> Term {
    Term::Var(LogicVar {
        id,
        display_name: None,
    })
}

/// The one `Exact` term in the alphabet.
fn exact_one() -> Term {
    Term::Num(Number::Exact(bignum_core::BigDecimal::from_i64(1)))
}

/// Ground pairs, no variables: equalities, variant walls, and float edges.
/// Ten cases; the code selects by remainder.
pub fn ground_bytes(code: u64) -> Vec<u8> {
    let (a, b) = match code % 10 {
        0 => (atom("a"), atom("a")),
        1 => (atom("a"), atom("b")),
        2 => (int(1), int(1)),
        3 => (int(1), float(1.0)),
        4 => (float(1.0), float(1.0)),
        5 => (float(f64::NAN), float(f64::NAN)),
        6 => (float(-0.0), float(0.0)),
        7 => (string("s"), atom("a")),
        8 => (exact_one(), int(1)),
        _ => (exact_one(), exact_one()),
    };
    project(unify(&a, &b, &Substitution::empty()))
}

/// Variable-against-ground pairs, including unification under a non-empty
/// substitution. Six cases; the code selects by remainder.
pub fn var_bind_bytes(code: u64) -> Vec<u8> {
    let (a, b, subst) = match code % 6 {
        0 => (v(0), atom("a"), Substitution::empty()),
        1 => (atom("a"), v(1), Substitution::empty()),
        2 => (
            v(0),
            compound("f", vec![v(1), atom("b")]),
            Substitution::empty(),
        ),
        3 => (v(0), atom("a"), Substitution::empty().extend(0, atom("a"))),
        4 => (v(0), atom("b"), Substitution::empty().extend(0, atom("a"))),
        _ => (v(0), v(0), Substitution::empty()),
    };
    project(unify(&a, &b, &subst))
}

/// Variable-against-variable pairs, both argument orders plus chained and
/// pre-bound cases. Four cases; the code selects by remainder.
pub fn var_var_bytes(code: u64) -> Vec<u8> {
    let (a, b, subst) = match code % 4 {
        0 => (v(0), v(1), Substitution::empty()),
        1 => (v(1), v(0), Substitution::empty()),
        2 => (v(0), v(1), Substitution::empty().extend(1, atom("b"))),
        _ => (
            v(0),
            v(1),
            Substitution::empty()
                .extend(0, atom("a"))
                .extend(1, atom("a")),
        ),
    };
    project(unify(&a, &b, &subst))
}

/// Compound pairs: recursive threading, shared variables, and functor/arity
/// mismatch. Seven cases; the code selects by remainder.
pub fn compound_bytes(code: u64) -> Vec<u8> {
    let (a, b) = match code % 7 {
        0 => (
            compound("f", vec![v(0), int(2)]),
            compound("f", vec![int(1), v(1)]),
        ),
        1 => (
            compound("p", vec![v(0), v(0)]),
            compound("p", vec![atom("a"), atom("a")]),
        ),
        2 => (
            compound("p", vec![v(0), v(0)]),
            compound("p", vec![atom("a"), atom("b")]),
        ),
        3 => (
            compound("p", vec![atom("a")]),
            compound("q", vec![atom("a")]),
        ),
        4 => (
            compound("p", vec![atom("a")]),
            compound("p", vec![atom("a"), atom("b")]),
        ),
        5 => (
            compound("f", vec![atom("a"), atom("b")]),
            compound("f", vec![atom("a"), atom("b")]),
        ),
        _ => (
            compound("f", vec![v(0), v(1)]),
            compound("f", vec![v(1), v(0)]),
        ),
    };
    project(unify(&a, &b, &Substitution::empty()))
}

/// Occurs-check pairs: direct and indirect cyclic refusals plus negative
/// controls that must still bind. Six cases; the code selects by remainder.
pub fn occurs_bytes(code: u64) -> Vec<u8> {
    let (a, b, subst) = match code % 6 {
        0 => (v(0), compound("f", vec![v(0)]), Substitution::empty()),
        1 => (
            v(0),
            compound("p", vec![v(0), atom("a")]),
            Substitution::empty(),
        ),
        2 => (
            v(0),
            compound("f", vec![compound("f", vec![compound("f", vec![v(0)])])]),
            Substitution::empty(),
        ),
        3 => (
            v(1),
            compound("f", vec![v(0)]),
            Substitution::empty().extend(0, v(1)),
        ),
        4 => (
            v(0),
            compound("f", vec![v(1), atom("a")]),
            Substitution::empty(),
        ),
        _ => (
            v(0),
            compound("f", vec![atom("a"), atom("b")]),
            Substitution::empty(),
        ),
    };
    project(unify(&a, &b, &subst))
}

/// Cons-list pairs through [`logic_list`]: element binding, length mismatch,
/// and nesting. Six cases; the code selects by remainder.
pub fn list_bytes(code: u64) -> Vec<u8> {
    let (a, b) = match code % 6 {
        0 => (
            logic_list(vec![atom("a"), atom("b")]),
            logic_list(vec![atom("a"), atom("b")]),
        ),
        1 => (logic_list(vec![v(0)]), logic_list(vec![atom("a")])),
        2 => (
            logic_list(vec![atom("a")]),
            logic_list(vec![atom("a"), atom("b")]),
        ),
        3 => (
            logic_list(vec![v(0), v(1)]),
            logic_list(vec![atom("a"), atom("b")]),
        ),
        4 => (logic_list(vec![]), logic_list(vec![])),
        _ => (
            logic_list(vec![compound("f", vec![v(0)])]),
            logic_list(vec![compound("f", vec![atom("a")])]),
        ),
    };
    project(unify(&a, &b, &Substitution::empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_pairs_pin_equalities_walls_and_float_edges() {
        let expected: [&[u8]; 10] = [
            &[0x01, 0x00],
            &[0x00],
            &[0x01, 0x00],
            &[0x00],
            &[0x01, 0x00],
            &[0x00],
            &[0x01, 0x00],
            &[0x00],
            &[0x00],
            &[0x01, 0x00],
        ];
        for (code, want) in expected.iter().enumerate() {
            assert_eq!(ground_bytes(code as u64), want.to_vec(), "case {code}");
        }
    }

    #[test]
    fn var_binds_pin_single_binds_and_prior_bindings() {
        let expected: [&[u8]; 6] = [
            &[0x01, 0x01, 0x00, 0x10],
            &[0x01, 0x01, 0x01, 0x10],
            &[0x01, 0x01, 0x00, 0x60, 0x41, 0x11],
            &[0x01, 0x01, 0x00, 0x10],
            &[0x00],
            &[0x01, 0x00],
        ];
        for (code, want) in expected.iter().enumerate() {
            assert_eq!(var_bind_bytes(code as u64), want.to_vec(), "case {code}");
        }
    }

    #[test]
    fn var_var_pairs_pin_left_binds_right_in_both_orders() {
        // The left variable binds to the right one regardless of ids (the
        // rustdoc "lower id" line is wrong; see the crate docs fix).
        let expected: [&[u8]; 4] = [
            &[0x01, 0x01, 0x00, 0x41],
            &[0x01, 0x01, 0x01, 0x40],
            &[0x01, 0x02, 0x00, 0x11, 0x01, 0x11],
            &[0x01, 0x02, 0x00, 0x10, 0x01, 0x10],
        ];
        for (code, want) in expected.iter().enumerate() {
            assert_eq!(var_var_bytes(code as u64), want.to_vec(), "case {code}");
        }
    }

    #[test]
    fn compound_pairs_pin_threading_and_mismatches() {
        let expected: [&[u8]; 7] = [
            &[0x01, 0x02, 0x00, 0x21, 0x01, 0x22],
            &[0x01, 0x01, 0x00, 0x10],
            &[0x00],
            &[0x00],
            &[0x00],
            &[0x01, 0x00],
            &[0x01, 0x01, 0x00, 0x41],
        ];
        for (code, want) in expected.iter().enumerate() {
            assert_eq!(compound_bytes(code as u64), want.to_vec(), "case {code}");
        }
    }

    #[test]
    fn occurs_pairs_pin_direct_indirect_and_negative_controls() {
        let expected: [&[u8]; 6] = [
            &[0x00],
            &[0x00],
            &[0x00],
            &[0x00],
            &[0x01, 0x01, 0x00, 0x60, 0x41, 0x10],
            &[0x01, 0x01, 0x00, 0x60, 0x10, 0x11],
        ];
        for (code, want) in expected.iter().enumerate() {
            assert_eq!(occurs_bytes(code as u64), want.to_vec(), "case {code}");
        }
    }

    #[test]
    fn list_pairs_pin_element_binding_and_length_laws() {
        let expected: [&[u8]; 6] = [
            &[0x01, 0x00],
            &[0x01, 0x01, 0x00, 0x10],
            &[0x00],
            &[0x01, 0x02, 0x00, 0x10, 0x01, 0x11],
            &[0x01, 0x00],
            &[0x01, 0x01, 0x00, 0x10],
        ];
        for (code, want) in expected.iter().enumerate() {
            assert_eq!(list_bytes(code as u64), want.to_vec(), "case {code}");
        }
    }

    #[test]
    fn huge_codes_select_by_remainder() {
        assert_eq!(ground_bytes(u64::MAX), ground_bytes(u64::MAX % 10));
        assert_eq!(var_bind_bytes(u64::MAX), var_bind_bytes(u64::MAX % 6));
        assert_eq!(var_var_bytes(u64::MAX), var_var_bytes(u64::MAX % 4));
        assert_eq!(compound_bytes(u64::MAX), compound_bytes(u64::MAX % 7));
        assert_eq!(occurs_bytes(u64::MAX), occurs_bytes(u64::MAX % 6));
        assert_eq!(list_bytes(u64::MAX), list_bytes(u64::MAX % 6));
        // u64::MAX ends in ...615, so ground selects case 5 (NaN vs NaN).
        assert_eq!(ground_bytes(u64::MAX), vec![0x00]);
    }

    #[test]
    fn out_of_alphabet_terms_project_to_the_sentinel() {
        let subst = Substitution::empty()
            .extend(0, atom("zzz"))
            .extend(1, int(99))
            .extend(2, v(99));
        assert_eq!(
            project(Some(subst)),
            vec![0x01, 0x03, 0x00, NON_TERM, 0x01, NON_TERM, 0x02, NON_TERM]
        );
        assert_eq!(project(None), vec![0x00]);
    }
}
