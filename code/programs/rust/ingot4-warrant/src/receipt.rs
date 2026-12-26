//! # `receipt`: the rows, the sabotage controls and their text
//!
//! `gen` writes the text this module renders; `check` renders it again from nothing and
//! compares bytes. Nothing is read back from the committed file and trusted.
//!
//! ```text
//!   ingot4-warrant-receipt v1
//!   document-sha256 <hex>            the .warrant text the rows are about
//!   width 12
//!   trusted <what the rows assume>
//!   trusted-third-party <crates> via=warrant-grammar/grammar-tools pending=#22231
//!   not-covered init,inv=tested-only netlist=not-bound
//!   row step/ADD rung=checked vars=.. clauses=.. conflicts=.. check-work=.. certificate=<hex>
//!   control add-ignores-carry result=sat replayed=evaluator+rust differs=acc,cy
//!   end rows=24 controls=6
//! ```
//!
//! A **control** is the same question asked of a deliberately wrong document. It must be SAT,
//! and the assignment the solver returns must make the Warrant evaluator and the Rust model
//! disagree. A control that comes back UNSAT fails the run: the miter could not see that bug.

use crate::doc::{edit, with_doc, SOURCE};
use crate::miter::{classes, Miter, Outcome, WIDTH};
use crate::replay::{case_of, differences, rust, warrant};
use crate::{Error, THIRD_PARTY_LINKED};
use coding_adventures_sha256::sha256_hex;
use hw_proof::Limits;
use std::fmt::Write;

/// One sabotage: a name, the text to find (exactly once) and what to put there.
pub struct Sabotage {
    /// The control's name in the receipt.
    pub name: &'static str,
    /// Text of the healthy document.
    pub find: &'static str,
    /// The wrong text.
    pub replace: &'static str,
}

/// Six wrong machines: rules, a guard and one wiring mistake in `isa_step`.
pub const SABOTAGE: [Sabotage; 6] = [
    Sabotage {
        name: "add-ignores-carry",
        find: "zext<5>(acc) + zext<5>(rn) + (if cy then bits<5>(1) else bits<5>(0)))",
        replace: "zext<5>(acc) + zext<5>(rn))",
    },
    Sabotage {
        name: "jms-pushes-pc-plus-1",
        find: "then pc + bits<12>(2) else old",
        replace: "then pc + bits<12>(1) else old",
    },
    Sabotage {
        name: "jcn-page-of-current",
        find: "concat(extract<11,8>(pc + bits<12>(2)), b2)",
        replace: "concat(extract<11,8>(pc), b2)",
    },
    Sabotage {
        name: "hlt-not-sticky",
        find: "halted or is_hlt(b1)",
        replace: "is_hlt(b1)",
    },
    Sabotage {
        name: "halted-acc-not-gated",
        find: "    if halted then acc\n",
        replace: "    if false then acc\n",
    },
    Sabotage {
        name: "stack-wiring-swapped",
        find: "s.stack0, bits<2>(0)),",
        replace: "s.stack1, bits<2>(0)),",
    },
];

/// Run one control: the mutant must be separated from the Rust model, and the separation must
/// replay. Returns the names of the differing outputs.
pub fn control(source: &str, sabotage: &Sabotage, limits: &Limits) -> Result<Vec<String>, Error> {
    let mutant = edit(source, sabotage.find, sabotage.replace)?;
    let all = &classes()[0];
    let outcome = with_doc(&mutant, |file, checked| {
        Miter::build(file, checked, None)?.solve(all, limits)
    })?;
    let Outcome::Differ(values) = outcome else {
        return Err(Error::Refuted(format!(
            "control {}: the sabotage was not seen",
            sabotage.name
        )));
    };
    let case = case_of(&values)?;
    let got = warrant(&mutant, &[case])?;
    let differs = differences(&got[0], &rust(&case, None)?);
    if differs.is_empty() {
        return Err(Error::Refuted(format!(
            "control {}: the model does not replay",
            sabotage.name
        )));
    }
    Ok(differs)
}

/// Render the receipt of `source`: every class row, then every control.
pub fn render(source: &str, sabotage: &[Sabotage], limits: &Limits) -> Result<String, Error> {
    let mut text = String::from("ingot4-warrant-receipt v1\n");
    // `writeln!` to a String cannot fail.
    let _ = writeln!(text, "document-sha256 {}", sha256_hex(source.as_bytes()));
    let _ = writeln!(text, "width {WIDTH}");
    let _ = writeln!(
        text,
        "trusted warrant-parser-checker,warrant-lowering,wiring-reader,rust-model-encoding,tseitin,drat-check,lrat-check"
    );
    let _ = writeln!(
        text,
        "trusted-third-party {} via=warrant-grammar/grammar-tools pending=#22231",
        THIRD_PARTY_LINKED.join(",")
    );
    let _ = writeln!(text, "not-covered init,inv=tested-only netlist=not-bound");
    let rows = classes();
    with_doc(source, |file, checked| {
        for class in &rows {
            // A fresh graph per row, so a row's certificate does not depend on row order.
            let mut miter = Miter::build(file, checked, None)?;
            match miter.solve(class, limits)? {
                Outcome::Same(e) => {
                    let _ = writeln!(
                        text,
                        "row step/{} rung=checked vars={} clauses={} conflicts={} check-work={} certificate={}",
                        class.name, e.vars, e.clauses, e.conflicts, e.check_work, e.certificate
                    );
                }
                Outcome::Differ(values) => {
                    let case = case_of(&values)?;
                    let got = warrant(source, &[case])?;
                    return Err(Error::Refuted(format!(
                        "step/{}: outputs {:?} differ on {case:?}",
                        class.name,
                        differences(&got[0], &rust(&case, None)?)
                    )));
                }
            }
        }
        Ok(())
    })?;
    for s in sabotage {
        let differs = control(source, s, limits)?;
        let _ = writeln!(
            text,
            "control {} result=sat replayed=evaluator+rust differs={}",
            s.name,
            differs.join(",")
        );
    }
    let _ = writeln!(text, "end rows={} controls={}", rows.len(), sabotage.len());
    Ok(text)
}

/// The receipt of the committed document.
pub fn committed() -> Result<String, Error> {
    render(SOURCE, &SABOTAGE, &Limits::ROUTE)
}
