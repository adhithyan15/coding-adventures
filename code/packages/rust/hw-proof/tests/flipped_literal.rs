//! VER04y section 14: a certificate with one flipped literal is refused.
//!
//! The certificate is a real one: `cdcl-sat` refutes a pigeonhole formula (four pigeons, three
//! holes), which takes conflicts and so learns clauses, and `solve::judge` accepts it. Then one
//! literal of its DRAT text is negated, as a corrupted file or a faulty solver would, and
//! `judge` is asked again about the same formula.
//!
//! ```text
//!   cnf --solve_cnf--> (DRAT, LRAT) --judge--> Holds
//!                        |
//!                        `-- one DRAT literal negated --judge--> HW04
//! ```

use cdcl_sat::{Cnf, Lit};
use hw_proof::solve::{judge, solve_cnf, Judged, SolveOut};
use hw_proof::{Code, Failure, Limits};

/// Pigeon `p` sits in hole `h`.
fn pigeonhole(pigeons: u32, holes: u32) -> Cnf {
    // DIMACS numbering: variable `p * holes + h`, from 1.
    let var = |p: u32, h: u32| i64::from(p * holes + h + 1);
    let lit = |v: i64| Lit::from_dimacs(v).expect("a variable is not 0");
    let mut cnf = Cnf::new((pigeons * holes) as usize);
    for p in 0..pigeons {
        let somewhere: Vec<Lit> = (0..holes).map(|h| lit(var(p, h))).collect();
        cnf.add_clause(&somewhere);
    }
    for h in 0..holes {
        for p in 0..pigeons {
            for q in p + 1..pigeons {
                cnf.add_clause(&[lit(-var(p, h)), lit(-var(q, h))]);
            }
        }
    }
    cnf
}

/// The DRAT text with its `n`th literal negated (deletion lines are left alone), if it has
/// that many.
fn flipped(drat: &str, n: usize) -> Option<String> {
    let mut at = 0;
    let mut done = false;
    let lines: Vec<String> = drat
        .lines()
        .map(|line| {
            if line.starts_with('d') {
                return line.to_string();
            }
            let words: Vec<String> = line
                .split_whitespace()
                .map(|w| {
                    if w == "0" {
                        return w.to_string();
                    }
                    at += 1;
                    if at - 1 != n {
                        return w.to_string();
                    }
                    done = true;
                    w.strip_prefix('-')
                        .map_or_else(|| format!("-{w}"), str::to_string)
                })
                .collect();
            words.join(" ")
        })
        .collect();
    done.then(|| lines.join("\n") + "\n")
}

#[test]
fn one_flipped_drat_literal_in_a_real_certificate_is_hw04() {
    let cnf = pigeonhole(4, 3);
    let limits = Limits::default();
    let out = solve_cnf(&cnf, limits.max_conflicts, true);
    assert!(matches!(judge(&cnf, &out, &limits), Ok(Judged::Holds(_))));
    let drat = out.drat.clone().expect("a proof");

    let mut refused = 0;
    let mut n = 0;
    while let Some(text) = flipped(&drat, n) {
        n += 1;
        assert_ne!(text, drat);
        let altered = SolveOut {
            drat: Some(text),
            ..out.clone()
        };
        // A flip can leave a proof that is still valid (the clause stays derivable); what it
        // can never do is produce any verdict but "checked" or `HW04`.
        match judge(&cnf, &altered, &limits) {
            Ok(Judged::Holds(_)) => {}
            Err(Failure::Finding { code, .. }) => {
                assert_eq!(code, Code::Hw04, "literal {n}");
                refused += 1;
            }
            other => panic!("literal {n}: {other:?}"),
        }
    }
    assert!(n > 0, "the proof has literals to flip");
    assert!(refused > 0, "no flip of {n} literals was refused");
}
