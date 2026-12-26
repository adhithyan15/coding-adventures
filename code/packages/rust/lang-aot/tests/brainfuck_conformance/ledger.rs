//! Cells, classes, attribution and the two-way ratchet (BF08 §5).

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use super::corpus::{hex, Case, Expect};
use super::observe::{differences, Ending, Exit, Observed};

/// One class per cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Class {
    Pass,
    KnownDivergence,
    Unsupported(String),
    /// JIT only: `main` did not run compiled, so nothing is proved about it.
    InterpretedFallback,
    /// A divergence no rule attributes: it needs an issue.
    Unfiled,
    NotRun(String),
}

impl Class {
    pub fn name(&self) -> String {
        match self {
            Class::Pass => "pass".into(),
            Class::KnownDivergence => "known-divergence".into(),
            Class::Unsupported(r) => format!("unsupported: {r}"),
            Class::InterpretedFallback => "interpreted-fallback".into(),
            Class::Unfiled => "unfiled-divergence".into(),
            Class::NotRun(t) => format!("not-run (tool missing: {t})"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub class: Class,
    pub issues: Vec<&'static str>,
    /// Present whenever the cell did not match the expectation.
    pub observed: Option<Value>,
    /// `interpreted-fallback` only: was the interpreted result right anyway?
    pub matches: Option<bool>,
}

/// case id → column → cell.
pub type Cells = BTreeMap<String, BTreeMap<&'static str, Cell>>;

fn describe(o: &Observed) -> Value {
    let ending = match &o.ending {
        Ending::Returned => "returned".to_string(),
        Ending::Trapped(k) => format!("trapped {k}"),
        Ending::Refused { reason, at } => format!("refused {reason} at {at:?}"),
        Ending::Unsupported(r) => format!("unsupported {r}"),
        Ending::CompileError { stage, what } => format!("compile-error {stage}: {what}"),
        Ending::Crash { stage, what } => format!("crash {stage}: {what}"),
    };
    // Which signal or number a failing process ends with is not an observable
    // (§1.2), so only "non-zero" is recorded.
    let exit = match o.exit {
        Exit::None => Value::Null,
        Exit::Code(c) if o.ending == Ending::Returned || c == 0 => json!(c),
        _ => json!("nonzero"),
    };
    json!({ "ending": ending, "exit": exit, "stdout_hex": hex(&o.stdout) })
}

/// The open issues that explain a divergence on `column`, keyed on what was
/// observed.  An empty answer means nobody has filed it.
fn attribute(column: &str, case: &Case, o: &Observed) -> Vec<&'static str> {
    let off_tape = matches!(&case.expect, Expect::Trapped { kind, .. } if kind == "Trap.Bounds");
    // The engine carried on past the end of the tape, or failed in its own
    // untyped way instead of trapping.
    let silent = o.ending == Ending::Returned;
    let untyped = matches!(o.ending, Ending::Crash { .. });
    // What an unchecked access can do to a native process: run on, or die on a
    // signal.  A timeout, a harness panic or a spawn failure is also a `Crash`,
    // but says nothing about the access, so no issue explains it.
    let signalled = matches!(&o.ending,
        Ending::Crash { stage: "native-run" | "llvm-run", what } if what.starts_with("signal"));
    let too_large = matches!(&o.ending, Ending::CompileError { stage: "jvm-emit", what } if what.contains("ClassFileLimit"));
    let registers = matches!(&o.ending, Ending::CompileError { stage: "beam-emit", what } if what.contains("distinct variables"));
    match column {
        "jvm" if too_large => vec!["#23326"],
        // The x-register limit; filed for Nib, the same code refuses Brainfuck.
        "beam" if registers => vec!["#21505"],
        "native" | "llvm" if off_tape && (silent || signalled) => vec!["#22958"],
        "vm" | "jit" if off_tape && silent => vec!["#22978", "#23055"],
        "wasm" if off_tape && (silent || untyped) => vec!["#22995", "#23055"],
        "jvm" | "clr" | "beam" if off_tape && (silent || untyped) => vec!["#22995"],
        // CLR decodes stdin as UTF-8.
        "clr" if o.ending == Ending::Returned && case.stdin.iter().any(|b| !b.is_ascii()) => vec!["#23323"],
        _ => vec![],
    }
}

/// Judge one observation of one case on one column.  The engine is whatever
/// produced `o`; this function cannot tell, which is what lets the negative
/// controls hand it a sabotaged one.
pub fn judge(column: &'static str, case: &Case, o: &Observed, has_process: bool) -> Cell {
    let matches = differences(&case.expect, o, has_process).is_empty();
    if let Ending::Unsupported(r) = &o.ending {
        return Cell { class: Class::Unsupported(r.clone()), issues: vec![], observed: None, matches: None };
    }
    let issues = if matches { vec![] } else { attribute(column, case, o) };
    let observed = (!matches).then(|| {
        // Past the end of an unchecked native tape there is only memory: what
        // the program then prints or how it dies is not a fact to ratchet.
        if issues.contains(&"#22958") {
            json!({ "ending": "no trap: unchecked access, result undefined" })
        } else {
            describe(o)
        }
    });
    if o.jit_compiled == Some(false) {
        let mut all = vec!["#22950"];
        all.extend(&issues);
        // A wrong interpreted result with no filed cause is still unfiled.
        let class = if matches || !issues.is_empty() { Class::InterpretedFallback } else { Class::Unfiled };
        return Cell { class, issues: all, observed, matches: Some(matches) };
    }
    let class = match (matches, issues.is_empty()) {
        (true, _) => Class::Pass,
        (false, false) => Class::KnownDivergence,
        (false, true) => Class::Unfiled,
    };
    Cell { class, issues, observed, matches: None }
}

fn cell_json(c: &Cell) -> Value {
    let mut m = Map::new();
    m.insert("class".into(), json!(c.class.name()));
    if !c.issues.is_empty() {
        m.insert("issues".into(), json!(c.issues));
    }
    if let Some(o) = &c.observed {
        m.insert("observed".into(), o.clone());
    }
    if let Some(b) = c.matches {
        m.insert("matches".into(), json!(b));
    }
    Value::Object(m)
}

/// The ledger's text: one line per cell, keys sorted, so it diffs well and two
/// identical runs give identical bytes.
pub fn text(cells: &Cells) -> String {
    let cases: Vec<String> = cells
        .iter()
        .map(|(id, cols)| {
            let lines: Vec<String> = cols.iter().map(|(col, c)| format!("      \"{col}\": {}", cell_json(c))).collect();
            format!("    {}: {{\n{}\n    }}", json!(id), lines.join(",\n"))
        })
        .collect();
    format!("{{\n  \"spec\": \"BF08\",\n  \"cases\": {{\n{}\n  }}\n}}\n", cases.join(",\n"))
}

/// Every difference between the committed ledger and a fresh run, in **both**
/// directions, over the union of cases and columns.  A cell that could not run
/// for want of a tool is returned as a skip instead.
pub fn diff(committed: &Value, fresh: &Value) -> (Vec<String>, Vec<String>) {
    let (mut problems, mut skips) = (vec![], vec![]);
    let empty = Map::new();
    let old = committed["cases"].as_object().unwrap_or(&empty);
    let new = fresh["cases"].as_object().unwrap_or(&empty);
    let ids: std::collections::BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    for id in ids {
        let o = old.get(id).and_then(Value::as_object).unwrap_or(&empty);
        let n = new.get(id).and_then(Value::as_object).unwrap_or(&empty);
        let cols: std::collections::BTreeSet<&String> = o.keys().chain(n.keys()).collect();
        for col in cols {
            let (was, now) = (o.get(col), n.get(col));
            let class = |c: Option<&Value>| c.and_then(|c| c["class"].as_str()).unwrap_or("(absent)").to_string();
            if class(now).starts_with("not-run") {
                skips.push(format!("SKIP {id} [{col}]: {}", class(now)));
            } else if was != now {
                let shown = now.map_or("(absent)".to_string(), Value::to_string);
                problems.push(format!("{id} [{col}]: {} -> {}; now {shown}", class(was), class(now)));
            }
        }
    }
    (problems, skips)
}

/// Every `unfiled-divergence` cell in a ledger.  The ratchet fails on any, so a
/// divergence cannot be recorded without an issue that explains it.
pub fn unfiled(ledger: &Value) -> Vec<String> {
    let empty = Map::new();
    let name = Class::Unfiled.name();
    let mut found = vec![];
    for (id, cols) in ledger["cases"].as_object().unwrap_or(&empty) {
        for (col, cell) in cols.as_object().unwrap_or(&empty) {
            if cell["class"] == name.as_str() {
                found.push(format!("{id} [{col}]"));
            }
        }
    }
    found
}

/// Counts of each class per column, and every cell that is not a pass.
pub fn summary(cells: &Cells) -> String {
    let mut counts: BTreeMap<&str, BTreeMap<String, usize>> = BTreeMap::new();
    let mut bad = vec![];
    for (id, cols) in cells {
        for (col, c) in cols {
            *counts.entry(col).or_default().entry(c.class.name()).or_default() += 1;
            if c.class != Class::Pass {
                let matches = c.matches.map_or(String::new(), |m| format!(" matches={m}"));
                let seen = c.observed.as_ref().map_or(String::new(), |o| format!(" observed {o}"));
                bad.push(format!("{col} {id}: {} {}{matches}{seen}", c.class.name(), c.issues.join(",")));
            }
        }
    }
    bad.sort();
    let mut s = String::from("=== brainfuck-conformance: cells per column and class ===\n");
    for (col, m) in counts {
        s += &format!("{col:<9} {m:?}\n");
    }
    s + "=== cells that are not a pass ===\n" + &bad.join("\n")
}
