//! # Cells, classes, and the ratchet ledger
//!
//! A **cell** is one `(program, column)` pair.  Every cell gets exactly one
//! [`Class`]:
//!
//! | Class | Meaning |
//! |-------|---------|
//! | `pass` | the backend's `(r, S)` equals the oracle's |
//! | `wrong-result` | it built and ran, and `r` or a static differs |
//! | `compile-error` | the frontend refused a valid program, or a backend failed to emit, assemble, link or load it |
//! | `crash` | it built and then died: a signal, an exception, a timeout, or a panic in a compiler |
//! | `interpreted` | (JIT only) the value is right but **no function was compiled**: the interpreter ran it |
//! | `partial-jit` | (JIT only) the value is right but only some functions were compiled |
//! | `refused-ok` | (refusal rows) the frontend refused cleanly |
//! | `accepted-but-should-refuse` | (refusal rows) the frontend accepted a program NIB00 refuses |
//! | `not-run (tool missing: X)` | the machine lacks the backend's toolchain |
//!
//! The JIT classes are the honesty rule of #21482: a green JIT cell is a
//! `pass` only when every function of the program was compiled.
//!
//! ## The ledger is a ratchet, in both directions
//!
//! `nib-conformance-results.json` lists every cell with its class and, for a
//! failing cell, the issue(s) that explain it.  `check` mode re-runs every cell
//! and requires the regenerated ledger to equal the committed one **exactly**:
//!
//! * a cell that got *worse* fails the test (a regression);
//! * a cell that got *better* also fails, until `gen` records it, so that every
//!   fix is written down and the claim "backend X supports feature F" only ever
//!   moves on executed evidence.
//!
//! No cell is skipped, ignored or quarantined.  A cell whose toolchain is
//! missing is recorded as `not-run (tool missing: X)`, which is excluded from `check` (printed as SKIP) unlike every
//! committed class, so it fails `check` loudly instead of passing silently.

use std::collections::BTreeMap;
use std::fmt;

use super::corpus::{Entry, Kind};
use super::defects;
use super::observe::{self, StaticValue};
use super::runners::{self, Backend, RunOutcome};
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Class {
    Pass,
    WrongResult,
    CompileError,
    Crash,
    Interpreted,
    PartialJit,
    RefusedOk,
    AcceptedButShouldRefuse,
    NotRun(String),
}

impl Class {
    pub fn is_good(&self) -> bool {
        matches!(self, Class::Pass | Class::RefusedOk)
    }
}

impl fmt::Display for Class {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Class::Pass => f.write_str("pass"),
            Class::WrongResult => f.write_str("wrong-result"),
            Class::CompileError => f.write_str("compile-error"),
            Class::Crash => f.write_str("crash"),
            Class::Interpreted => f.write_str("interpreted"),
            Class::PartialJit => f.write_str("partial-jit"),
            Class::RefusedOk => f.write_str("refused-ok"),
            Class::AcceptedButShouldRefuse => f.write_str("accepted-but-should-refuse"),
            Class::NotRun(t) => write!(f, "not-run (tool missing: {t})"),
        }
    }
}

/// The result of one cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub class: Class,
    /// Short, deterministic text: the stage that failed, or the values that
    /// differed.  Never a path, a timestamp or a compiler message.
    pub detail: String,
    /// The issues that explain a failure (empty for a good cell).
    pub issues: Vec<String>,
    /// The first line of the real diagnostic, for the human running `gen`.
    /// Not stored in the ledger (it can contain tool-version noise).
    pub diagnostic: String,
}

// ---------------------------------------------------------------------------
// Oracle
// ---------------------------------------------------------------------------

/// A run program together with the oracle's verdict and the rewritten
/// observer program.
pub struct Prepared {
    pub r: u8,
    pub statics: Vec<StaticValue>,
    pub main_void: bool,
    /// The program rewritten to compare the statics in-source; `None` when
    /// there are no statics.
    pub observer: Option<String>,
}

/// Ask the oracle about a run entry.  `Err` is a corpus defect, not a backend
/// result, and fails the corpus-consistency test.
pub fn prepare(e: &Entry) -> Result<Prepared, String> {
    let p = nib_semantics::check(&e.src).map_err(|r| format!("oracle refuses a run program: {r}"))?;
    let (r, finals) = match nib_semantics::run(&p, nib_semantics::DEFAULT_FUEL) {
        nib_semantics::Outcome::Finished { r, statics } => (r.n, statics),
        nib_semantics::Outcome::OutOfFuel => return Err("oracle: out of fuel".to_string()),
    };
    let statics: Vec<StaticValue> = p
        .statics()
        .into_iter()
        .map(|(name, ty)| StaticValue { name: name.to_string(), ty, n: finals[name].n })
        .collect();
    let observer = if statics.is_empty() {
        None
    } else {
        Some(observe::with_static_check(&e.src, &statics).ok_or("cannot build the static observer")?)
    };
    Ok(Prepared { r, statics, main_void: observe::main_is_void(&e.src), observer })
}

/// The check that makes the rewrite trustworthy: the oracle must run the
/// observer program to `r = 0` with the same statics.
pub fn rewrite_is_faithful(e: &Entry, p: &Prepared) -> Result<(), String> {
    let Some(obs) = &p.observer else { return Ok(()) };
    let q = nib_semantics::check(obs).map_err(|r| format!("oracle refuses the observer: {r}"))?;
    match nib_semantics::run(&q, nib_semantics::DEFAULT_FUEL) {
        nib_semantics::Outcome::Finished { r, statics } => {
            if r.n != 0 {
                return Err(format!("observer returns {} on the oracle (static #{} differs)", r.n, r.n));
            }
            for s in &p.statics {
                if statics[&s.name].n != s.n {
                    return Err(format!("observer changed static {}", s.name));
                }
            }
            let _ = e;
            Ok(())
        }
        nib_semantics::Outcome::OutOfFuel => Err("observer out of fuel".to_string()),
    }
}

// ---------------------------------------------------------------------------
// Evaluating a cell
// ---------------------------------------------------------------------------

fn failing(class: Class, detail: String, diagnostic: String) -> Cell {
    Cell { class, detail, issues: vec![], diagnostic }
}

fn outcome_to_cell(o: &RunOutcome) -> Option<Cell> {
    match o {
        RunOutcome::CompileError { stage, message } => {
            Some(failing(Class::CompileError, format!("stage {stage}"), message.clone()))
        }
        RunOutcome::Crash { stage, message } => Some(failing(Class::Crash, format!("stage {stage}"), message.clone())),
        _ => None,
    }
}

/// Evaluate one run row on one backend.
pub fn eval_run(e: &Entry, p: &Prepared, backend: Backend) -> Cell {
    if let Some(tool) = runners::tool_missing(backend) {
        return failing(Class::NotRun(tool.to_string()), String::new(), String::new());
    }

    // 1. The original program gives `r`.
    let orig = runners::run(backend, &e.src);
    if let Some(c) = outcome_to_cell(&orig.outcome) {
        return c;
    }
    let want = if p.main_void { 0 } else { i64::from(p.r) };
    match &orig.outcome {
        RunOutcome::Value(v) if *v == want => {}
        RunOutcome::Void if want == 0 => {}
        RunOutcome::Value(v) => {
            return failing(Class::WrongResult, format!("r: want {want}, got {v}"), String::new());
        }
        RunOutcome::Void => {
            return failing(Class::WrongResult, format!("r: want {want}, got no value"), String::new());
        }
        _ => unreachable!("failures handled above"),
    }

    // 2. The statics, compared in-source against the oracle.
    if let Some(obs) = &p.observer {
        let run = runners::run(backend, obs);
        if let Some(mut c) = outcome_to_cell(&run.outcome) {
            // The original built and ran but the observer variant did not: the
            // extra function or the comparisons tripped a defect.  Say so.
            c.detail = format!("{} (static observer variant only)", c.detail);
            return c;
        }
        match run.outcome {
            RunOutcome::Value(0) => {}
            RunOutcome::Value(k) => {
                let idx = (k as usize).saturating_sub(1);
                let name = p.statics.get(idx).map_or("?".to_string(), |s| s.name.clone());
                return failing(Class::WrongResult, format!("static {name} differs from the oracle"), String::new());
            }
            other => {
                return failing(Class::WrongResult, format!("static observer returned {other:?}"), String::new());
            }
        }
    }

    // 3. The JIT honesty rule (#21482).
    if backend == Backend::Jit {
        if let Some(j) = &orig.jit {
            let detail = format!("{}/{} functions compiled", j.compiled, j.functions);
            return if j.compiled == 0 {
                Cell { class: Class::Interpreted, detail, issues: vec![], diagnostic: String::new() }
            } else if j.compiled < j.functions {
                Cell { class: Class::PartialJit, detail, issues: vec![], diagnostic: String::new() }
            } else {
                Cell { class: Class::Pass, detail, issues: vec![], diagnostic: String::new() }
            };
        }
    }
    Cell { class: Class::Pass, detail: String::new(), issues: vec![], diagnostic: String::new() }
}

/// Evaluate one refusal row.  The frontend is the same for every backend, so a
/// refusal row has one cell, in the `frontend` column.
pub fn eval_refusal(e: &Entry) -> Cell {
    match runners::frontend(&e.src) {
        Err(runners::FrontendFailure::Refused(m)) => {
            Cell { class: Class::RefusedOk, detail: String::new(), issues: vec![], diagnostic: m }
        }
        Err(runners::FrontendFailure::Panicked(m)) => {
            failing(Class::Crash, "stage frontend (panic)".into(), m)
        }
        Ok(_) => {
            // Whether E27 (the implementation-limit refusal) *requires* a
            // refusal for a 100,000-character identifier is a judgment call:
            // E27 permits refusing, it does not oblige it.  The row stays
            // `accepted-but-should-refuse` and says so in the ledger.
            let detail = if e.id == "synthetic-identifier-100k" { "judgment: E27" } else { "" };
            failing(Class::AcceptedButShouldRefuse, detail.to_string(), String::new())
        }
    }
}

/// Fill in the issue numbers of a failing cell.
pub fn attribute(e: &Entry, column: &str, cell: &mut Cell) {
    if cell.class.is_good() || matches!(cell.class, Class::NotRun(_)) {
        return;
    }
    cell.issues = if e.kind == Kind::Refuse {
        defects::attribute_refusal(&e.id, e.expect_refusal.as_deref().unwrap_or(""), &cell.class)
    } else {
        defects::attribute_run(e, column, &cell.class, &cell.detail, &cell.diagnostic)
    };
}

// ---------------------------------------------------------------------------
// The ledger
// ---------------------------------------------------------------------------

pub const FRONTEND: &str = "frontend";

/// All cells, keyed `program id -> column name -> cell`.
pub type Cells = BTreeMap<String, BTreeMap<String, Cell>>;

pub fn cell_json(c: &Cell) -> Value {
    let mut v = json!({ "class": c.class.to_string() });
    if !c.detail.is_empty() {
        v["detail"] = json!(c.detail);
    }
    if !c.issues.is_empty() {
        v["issues"] = json!(c.issues);
    }
    v
}

/// The full ledger as JSON.
pub fn ledger_json(entries: &[Entry], prepared: &BTreeMap<String, Prepared>, cells: &Cells) -> Value {
    let mut programs = serde_json::Map::new();
    for e in entries {
        let expect = match e.kind {
            Kind::Run => {
                let p = &prepared[&e.id];
                let s: BTreeMap<&str, u8> = p.statics.iter().map(|s| (s.name.as_str(), s.n)).collect();
                if s.len() > 16 {
                    json!({ "r": p.r, "statics": format!("{} statics", s.len()) })
                } else {
                    json!({ "r": p.r, "statics": s })
                }
            }
            Kind::Refuse => json!({ "refusal": e.expect_refusal }),
        };
        let mut row = serde_json::Map::new();
        row.insert("kind".into(), json!(if e.kind == Kind::Run { "run" } else { "refuse" }));
        row.insert("family".into(), json!(e.family));
        row.insert("origin".into(), json!(e.origin));
        row.insert("expect".into(), expect);
        let mut cs = serde_json::Map::new();
        for (col, c) in &cells[&e.id] {
            cs.insert(col.clone(), cell_json(c));
        }
        row.insert("cells".into(), Value::Object(cs));
        programs.insert(e.id.clone(), Value::Object(row));
    }
    json!({
        "schema": 1,
        "about": "Nib conformance ledger: every (program, column) cell, regenerated and compared by tests/nib_conformance.rs. Do not edit by hand; run `NIB_CONFORMANCE=gen cargo test -p lang-aot --test nib_conformance`.",
        "oracle": "nib-semantics, NIB00 0.2.3",
        "programs": Value::Object(programs),
    })
}

/// `ledger_json` as the exact text committed to the repository.
pub fn ledger_text(v: &Value) -> String {
    let mut s = serde_json::to_string_pretty(v).expect("json");
    s.push('\n');
    s
}

// ---------------------------------------------------------------------------
// Reports
// ---------------------------------------------------------------------------

/// Counts per column and class, as a markdown table.
pub fn summary_table(entries: &[Entry], cells: &Cells) -> String {
    let cols: Vec<&str> = Backend::ALL.iter().map(|b| b.name()).chain(std::iter::once(FRONTEND)).collect();
    let mut counts: BTreeMap<(&str, String), usize> = BTreeMap::new();
    for e in entries {
        for (col, c) in &cells[&e.id] {
            let col: &str = cols.iter().find(|x| **x == col.as_str()).copied().unwrap_or("?");
            *counts.entry((col, c.class.to_string())).or_default() += 1;
        }
    }
    let mut classes: Vec<String> = counts.keys().map(|(_, c)| c.clone()).collect();
    classes.sort();
    classes.dedup();
    let mut out = String::from("| class |");
    for c in &cols {
        out.push_str(&format!(" {c} |"));
    }
    out.push_str("\n|---|");
    for _ in &cols {
        out.push_str("---:|");
    }
    out.push('\n');
    for class in &classes {
        out.push_str(&format!("| {class} |"));
        for c in &cols {
            match counts.get(&(*c, class.clone())) {
                Some(n) => out.push_str(&format!(" {n} |")),
                None => out.push_str(" . |"),
            }
        }
        out.push('\n');
    }
    out
}

/// The per-backend feature table: family x column.
///
/// Each cell reads `pass n/n` when every program of the family passes on that
/// column, and otherwise `FAIL k/n #issue,#issue` (or `interp`/`partial` for a
/// JIT cell whose values were right but which did not compile everything).
pub fn feature_table(entries: &[Entry], cells: &Cells) -> String {
    let mut families: BTreeMap<(bool, String), Vec<&Entry>> = BTreeMap::new();
    for e in entries {
        families.entry((e.kind == Kind::Refuse, e.family.clone())).or_default().push(e);
    }
    let mut out = String::new();
    out.push_str("# Nib: what each backend does, from executed evidence\n\n");
    out.push_str(
        "Generated by `NIB_CONFORMANCE=gen cargo test -p lang-aot --test nib_conformance`; \
         do not edit. Each entry is `n_passing/n_programs` for a feature family on a column, \
         compared with the reference interpreter (`nib-semantics`) on `(r, S)`. A failing entry \
         lists the issues that explain the failures (`NEW` = not yet filed). On the `jit` \
         column an entry counts only programs where **every function was compiled**; `interp` \
         is the number whose value was right but ran in the interpreter (#21482).\n\n",
    );
    let cols: Vec<&str> = Backend::ALL.iter().map(|b| b.name()).collect();
    out.push_str("## Programs that run\n\n| family | programs |");
    for c in &cols {
        out.push_str(&format!(" {c} |"));
    }
    out.push_str("\n|---|---:|");
    for _ in &cols {
        out.push_str("---|");
    }
    out.push('\n');
    for ((refuse, fam), es) in &families {
        if *refuse {
            continue;
        }
        out.push_str(&format!("| {fam} | {} |", es.len()));
        for c in &cols {
            let mut pass = 0usize;
            let mut interp = 0usize;
            let mut issues: Vec<String> = vec![];
            let mut not_run = false;
            for e in es {
                let cell = &cells[&e.id][*c];
                match &cell.class {
                    Class::Pass => pass += 1,
                    Class::Interpreted | Class::PartialJit => {
                        interp += 1;
                        issues.extend(cell.issues.iter().cloned());
                    }
                    Class::NotRun(_) => not_run = true,
                    _ => issues.extend(cell.issues.iter().cloned()),
                }
            }
            issues.sort();
            issues.dedup();
            let n = es.len();
            let text = if not_run {
                "not run".to_string()
            } else if pass == n {
                format!("pass {pass}/{n}")
            } else if pass + interp == n && !issues.is_empty() && interp > 0 && pass + interp == n {
                format!("interp {interp}/{n}, pass {pass}")
            } else {
                format!("FAIL {pass}/{n} {}", issues.join(","))
            };
            out.push_str(&format!(" {text} |"));
        }
        out.push('\n');
    }
    out.push_str("\n## Programs the frontend must refuse\n\nOne frontend serves every backend, so a refusal row has one cell. ");
    out.push_str("`refused n/N` counts rows the frontend refused cleanly; a failure is `accepted` (the frontend took a program NIB00 refuses) or `crash` (it panicked).\n\n");
    out.push_str("| catalogue id | rows | frontend |\n|---|---:|---|\n");
    let mut by_id: BTreeMap<String, Vec<&Entry>> = BTreeMap::new();
    for e in entries.iter().filter(|e| e.kind == Kind::Refuse) {
        by_id.entry(e.expect_refusal.clone().unwrap_or_default()).or_default().push(e);
    }
    for (id, es) in &by_id {
        let mut ok = 0;
        let mut accepted = 0;
        let mut crash = 0;
        let mut issues: Vec<String> = vec![];
        for e in es {
            let c = &cells[&e.id][FRONTEND];
            match c.class {
                Class::RefusedOk => ok += 1,
                Class::AcceptedButShouldRefuse => {
                    accepted += 1;
                    issues.extend(c.issues.iter().cloned());
                }
                _ => {
                    crash += 1;
                    issues.extend(c.issues.iter().cloned());
                }
            }
        }
        issues.sort();
        issues.dedup();
        let n = es.len();
        let text = if ok == n {
            format!("refused {ok}/{n}")
        } else {
            let mut t = format!("refused {ok}/{n}");
            if accepted > 0 {
                t.push_str(&format!(", accepted {accepted}"));
            }
            if crash > 0 {
                t.push_str(&format!(", crash {crash}"));
            }
            format!("{t} {}", issues.join(","))
        };
        out.push_str(&format!("| `{id}` | {n} | {text} |\n"));
    }
    out.push_str("\n## Counts per column and class\n\n");
    out.push_str(&summary_table(entries, cells));
    out
}
