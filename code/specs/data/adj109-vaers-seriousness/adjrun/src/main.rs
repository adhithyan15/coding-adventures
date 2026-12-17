//! # adjrun -- every answer to every query of an Adj-Lang program
//!
//! ADJ109 writes its seriousness rulebook twice (README 5.3): once in Python
//! (`rulebook/seriousness.py`) and once in Adj-Lang (`rulebook/seriousness.adj`).
//! This small program is the Adj-Lang half of the equivalence test. It
//!
//! 1. reads one whole program from standard input (the rulebook text followed by a
//!    batch of cases: `relate case(..)`, `relate fact(..)`, optional `relate
//!    gate_off(..)`, and the `?` queries);
//! 2. compiles it with `adj_lang::compile` (lex, parse, lower to a knowledge base);
//! 3. for each `?` query, enumerates every proof with `logic_engine::enumerate_all`;
//! 4. prints each answer as the query term with its variables bound, one per line:
//!
//! ```text
//! met(c3, death, f0)
//! rejected(c3, f1, negation)
//! serious(c3)
//! ```
//!
//! The same answer can have more than one proof (two routes to `serious(c3)`), so
//! answers are de-duplicated and sorted: the output is a set, printed in a fixed
//! order, so two runs give the same bytes.
//!
//! Fail closed. A search that hit the engine's depth or frame limit is recorded on the
//! proof DAG as `truncated`; an empty answer set from a truncated search is *not* "no",
//! so the program prints an error and exits non-zero rather than let a missing answer
//! read as a negative. A compile error does the same.
//!
//! Host services. The only ambient authority used is standard input and output, at
//! this program's boundary. No files are opened: the caller composes the program text.

use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::process::ExitCode;

use adj_lang::compile;
use logic_core::{Substitution, Term};
use logic_engine::enumerate_all;

/// Replace every variable in `t` by its binding, all the way down, so a proof's
/// answer prints as a ground term. `Substitution::walk` resolves one level (a
/// variable to what it is bound to); compound arguments need the recursion.
fn resolve(t: &Term, s: &Substitution) -> Term {
    match s.walk(t) {
        Term::Compound { functor, args } => Term::Compound {
            functor,
            args: args.iter().map(|a| resolve(a, s)).collect(),
        },
        other => other,
    }
}

/// Run every query of `src`; return the sorted answer lines, or an error message.
fn answers(src: &str) -> Result<Vec<String>, String> {
    let lowered = compile(src).map_err(|e| format!("compile error: {e:?}"))?;
    let mut out = BTreeSet::new();
    for q in &lowered.queries {
        let dag = enumerate_all(q, &lowered.kb);
        if dag.truncated {
            return Err(format!(
                "search truncated for query {q}: refusing to report a partial answer set"
            ));
        }
        for p in &dag.proofs {
            out.insert(resolve(q, &p.bindings).to_string());
        }
    }
    Ok(out.into_iter().collect())
}

fn main() -> ExitCode {
    let mut src = String::new();
    if let Err(e) = io::stdin().read_to_string(&mut src) {
        eprintln!("adjrun: reading stdin: {e}");
        return ExitCode::from(2);
    }
    match answers(&src) {
        Ok(lines) => {
            let mut w = io::BufWriter::new(io::stdout().lock());
            for l in lines {
                if writeln!(w, "{l}").is_err() {
                    return ExitCode::from(2);
                }
            }
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("adjrun: {msg}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULEBOOK: &str = include_str!("../../rulebook/seriousness.adj");

    fn run(cases: &str) -> Vec<String> {
        let q = "? met($C, $K, $F)\n? rejected($C, $F, $G)\n? serious($C)\n? insufficient($C)\n? not_serious($C)\n";
        answers(&format!("{RULEBOOK}\n{cases}\n{q}")).expect("program runs")
    }

    #[test]
    fn affirmed_patient_death_is_serious() {
        let a = run("relate case(c1)\nrelate fact(c1, f0, death, affirmed, patient, after_vaccination, none)");
        assert_eq!(a, vec!["met(c1, death, f0)", "serious(c1)"]);
    }

    #[test]
    fn first_failed_gate_is_the_reason_and_er_admission_is_rejected() {
        let a = run(concat!(
            "relate case(c1)\n",
            "relate fact(c1, f0, death, negated, other, before_vaccination, none)\n",
            "relate fact(c1, f1, hospitalised, affirmed, patient, unknown, er)\n",
            "relate fact(c1, f2, er_visit, affirmed, patient, unknown, none)",
        ));
        assert_eq!(
            a,
            vec![
                "not_serious(c1)",
                "rejected(c1, f0, negation)",
                "rejected(c1, f1, setting)",
                "rejected(c1, f2, non_criterion)",
            ]
        );
    }

    #[test]
    fn uncertainty_alone_abstains_and_ablation_lets_it_through() {
        let c =
            "relate case(c1)\nrelate fact(c1, f0, disability, uncertain, patient, unknown, none)";
        assert_eq!(
            run(c),
            vec!["insufficient(c1)", "rejected(c1, f0, uncertainty)"]
        );
        let off = run(&format!("{c}\nrelate gate_off(uncertainty)"));
        assert_eq!(off, vec!["met(c1, disability, f0)", "serious(c1)"]);
    }

    #[test]
    fn a_case_with_no_facts_is_not_serious() {
        assert_eq!(run("relate case(c1)"), vec!["not_serious(c1)"]);
    }

    #[test]
    fn a_compile_error_is_reported_not_swallowed() {
        assert!(answers("rule { head: oops(").is_err());
    }
}
