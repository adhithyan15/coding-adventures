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
//! | `budget-exhausted` | the harness stopped the run when it used up its step budget (WASM); no defect rule matches this class, so it is always `NEW` |
//! | `interpreted` | (JIT only) the value is right but **no function was compiled**: the interpreter ran it |
//! | `partial-jit` | (JIT only) the value is right but only some functions were compiled |
//! | `pass-8bit` | an exit-code column where `r` could only be checked modulo 256 (the in-source check could not be built); never plain `pass` |
//! | `refused-ok` | (refusal rows) the frontend refused the program **for the rule under test** |
//! | `refused-wrong-reason` | (refusal rows) it refused, but for another reason (a defect in the frontend: `true` unsupported, a literal that will not parse, a type error where the rule is "unknown function") |
//! | `accepted-but-should-refuse` | (refusal rows) the frontend accepted a program NIB00 refuses |
//! | `not-run (tool missing: X)` | the machine lacks the backend's toolchain |
//!
//! The JIT classes are the honesty rule of #21482: a green JIT cell is a
//! `pass` only when every function the run reaches **ran as compiled code**
//! (`exec_count > 0`); compiled-but-never-executed is `interpreted`, some
//! executed is `partial-jit`.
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
//! No cell is ignored or quarantined.  A cell whose toolchain is missing is
//! recorded as `not-run (tool missing: X)`; `check` **excludes** such a cell
//! from the comparison and prints a `SKIP` line (as `lang_matrix` skips an
//! absent tool), but every cell that ran must match exactly, and a column named
//! in `NIB_CONFORMANCE_REQUIRE_TOOLS` must run completely or the test fails.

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
    /// Stopped by the harness's step budget: a program that loops, not one
    /// that died.  No rule in `defects.rs` lists it.
    BudgetExhausted,
    Interpreted,
    PartialJit,
    /// Reserved: no row produces it (every row is observed in full), but the
    /// ledger's evidence ranking in `gen` knows it, so a committed ledger that
    /// carries it is read correctly.
    #[allow(dead_code)]
    Pass8Bit,
    RefusedOk,
    RefusedWrongReason,
    AcceptedButShouldRefuse,
    NotRun(String),
}

impl Class {
    pub fn is_good(&self) -> bool {
        matches!(self, Class::Pass | Class::RefusedOk | Class::Pass8Bit)
    }
}

impl fmt::Display for Class {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Class::Pass => f.write_str("pass"),
            Class::WrongResult => f.write_str("wrong-result"),
            Class::CompileError => f.write_str("compile-error"),
            Class::Crash => f.write_str("crash"),
            Class::BudgetExhausted => f.write_str("budget-exhausted"),
            Class::Interpreted => f.write_str("interpreted"),
            Class::PartialJit => f.write_str("partial-jit"),
            Class::Pass8Bit => f.write_str("pass-8bit"),
            Class::RefusedOk => f.write_str("refused-ok"),
            Class::RefusedWrongReason => f.write_str("refused-wrong-reason"),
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
    /// The programs rewritten to compare `r` and the statics in-source, one per
    /// block of [`OBSERVER_BLOCK`] statics (the code `main` returns names the
    /// first wrong static of its block, and a byte holds only so many).  Empty
    /// only for a void `main` with no statics, where there is nothing to
    /// observe.  A row that needs an observer and cannot get one is a corpus
    /// error ([`prepare`] fails), never a silent `pass`.
    pub observers: Vec<String>,
}

/// Statics per observer program: the observer's return code names the first
/// wrong static of its block (1..=250), leaving 254 and 255 for a wrong `r`.
pub const OBSERVER_BLOCK: usize = 250;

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
    let main_void = observe::main_is_void(&e.src);
    // The observer checks the statics and, for a non-void `main`, `r` itself.
    // A void `main` with no statics has nothing to observe.
    let want = (!main_void).then_some(r);
    let mut observers = vec![];
    if !(main_void && statics.is_empty()) {
        // At least one observer (for `r`), and one per block of statics.
        let blocks: Vec<&[StaticValue]> =
            if statics.is_empty() { vec![&statics[..]] } else { statics.chunks(OBSERVER_BLOCK).collect() };
        for block in blocks {
            let obs = observe::with_static_check(&e.src, block, want)
                .ok_or("cannot build an observer for this row: its statics and result would go unverified")?;
            observers.push(obs);
        }
    }
    Ok(Prepared { r, statics, main_void, observers })
}

/// The check that makes the rewrite trustworthy: the oracle must run the
/// observer program to `r = 0` with the same statics.
pub fn rewrite_is_faithful(e: &Entry, p: &Prepared) -> Result<(), String> {
    for obs in &p.observers {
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
            }
            nib_semantics::Outcome::OutOfFuel => return Err("observer out of fuel".to_string()),
        }
    }
    // A row with statics or a value-returning `main` must have an observer.
    if p.observers.is_empty() && (!p.statics.is_empty() || !p.main_void) {
        return Err(format!("{}: no observer although the row has something to observe", e.id));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Evaluating a cell
// ---------------------------------------------------------------------------

fn failing(class: Class, detail: String, diagnostic: String) -> Cell {
    Cell { class, detail, issues: vec![], diagnostic }
}

/// A short, deterministic reason for a failure, for the ledger detail.
///
/// Tool output (JVM, CLR, BEAM, clang, ilasm) is reduced to the exception or
/// error **class** it names (`InvalidProgramException`, `VerifyError`), because
/// the rest of such a message carries paths and tool-version wording.  The
/// messages of this repository's own stages (frontend, emitters) are already
/// deterministic and keep their head.  `timeout` and `signal` are spelled out.
pub fn reason(stage: &str, message: &str) -> String {
    match message {
        "timeout" => return "timeout".to_string(),
        "killed by a signal" => return "signal".to_string(),
        _ => {}
    }
    // OTP's report wording varies from run to run (an error report with a
    // timestamp appears only sometimes), so a BEAM failure is named by its
    // stage alone.
    match stage {
        "beam-load" => return "module failed to load".to_string(),
        "beam-run" => return "erl exited abnormally".to_string(),
        _ => {}
    }
    let tool_stage = ["jvm-", "clr-", "native-run", "llvm-run"]
        .iter()
        .any(|p| stage.starts_with(p));
    if tool_stage {
        let class = message
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'))
            .find(|w| w.ends_with("Exception") || w.ends_with("Error") || w.ends_with("error"));
        // Tool output with no recognisable class (an OTP report carries a
        // timestamp): say only that it failed, never quote it.
        return class.unwrap_or("failed").to_string();
    }
    let words: Vec<String> = message
        .split_whitespace()
        .map(|w| if w.contains('/') || w.contains('\\') { "<path>".to_string() } else { w.to_string() })
        .collect();
    let mut out = words.join(" ");
    if out.chars().count() > 90 {
        out = out.chars().take(90).collect::<String>() + "...";
    }
    out
}

pub fn outcome_to_cell(o: &RunOutcome) -> Option<Cell> {
    match o {
        RunOutcome::CompileError { stage, message } => Some(failing_with(
            Class::CompileError,
            format!("stage {stage}: {}", reason(stage, message)),
            message.clone(),
        )),
        RunOutcome::Crash { stage, message } => Some(failing_with(
            Class::Crash,
            format!("stage {stage}: {}", reason(stage, message)),
            message.clone(),
        )),
        RunOutcome::BudgetExhausted { stage, message } => Some(failing_with(
            Class::BudgetExhausted,
            format!("stage {stage}: {}", reason(stage, message)),
            message.clone(),
        )),
        _ => None,
    }
}

fn failing_with(class: Class, detail: String, diagnostic: String) -> Cell {
    Cell { class, detail, issues: vec![], diagnostic }
}

/// Evaluate one run row on one backend.
///
/// Two runs: the **original** program (its `r` is read from the column's own
/// channel) and the **observer** (the program rewritten to compare `r` and
/// every static against the oracle inside the compiled code).  Both are always
/// run, so a cell with a wrong `r` still reports a wrong static, and the other
/// way round.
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
    let mut problems: Vec<String> = vec![];
    match &orig.outcome {
        RunOutcome::Value(v) if *v == want => {}
        // A void entry reads as 0 (N11), but only if the program IS void: a
        // value-returning `main` that reports nothing is wrong.
        RunOutcome::Void if want == 0 && p.main_void => {}
        // A void `main` has no return value, so a backend that reports one hands
        // back whatever was left in the return register (#21480): it differs by
        // platform and run, so the ledger records only that a value came back,
        // never the number, or the committed ledger would not reproduce.
        RunOutcome::Value(_) if p.main_void => {
            problems.push(format!("r: want {want} (void main), got a nonzero value"));
        }
        RunOutcome::Value(v) => problems.push(format!("r: want {want}, got {v}")),
        RunOutcome::Void => problems.push(format!("r: want {want}, got no value")),
        _ => unreachable!("failures handled above"),
    }

    // 2. The observers: statics (and `r`, in-source) against the oracle, one
    //    run per block of statics.
    for (block, obs) in p.observers.iter().enumerate() {
        let run = runners::run(backend, obs);
        if let Some(mut c) = outcome_to_cell(&run.outcome) {
            // The original built and ran but the observer variant did not: the
            // extra function or the comparisons tripped a defect.  Say so.
            // An exhausted budget is reported as itself even when the original
            // was already wrong: folded into `wrong-result`, a rule about
            // wrong results would absorb it.
            if problems.is_empty() || c.class == Class::BudgetExhausted {
                c.detail = format!("{} (static observer variant only)", c.detail);
                return c;
            }
            problems.push(format!("observer variant did not run ({})", c.detail));
            continue;
        }
        let r_known = problems.iter().any(|m| m.starts_with("r:") || m.starts_with("r differs"));
        let note_r = |problems: &mut Vec<String>| {
            if !r_known && !problems.iter().any(|m| m.starts_with("r differs")) {
                problems.push("r differs from the oracle (in-source full-width check)".to_string());
            }
        };
        match run.outcome {
            RunOutcome::Value(0) => {}
            RunOutcome::Value(255) => note_r(&mut problems),
            RunOutcome::Value(254) => {
                note_r(&mut problems);
                problems.push(format!("a static of block {block} differs from the oracle"));
            }
            RunOutcome::Value(k) => {
                let idx = block * OBSERVER_BLOCK + (k as usize).saturating_sub(1);
                let name = p.statics.get(idx).map_or("?".to_string(), |s| s.name.clone());
                problems.push(format!("static {name} differs from the oracle"));
            }
            other => problems.push(format!("observer returned {other:?}")),
        }
    }
    if !problems.is_empty() {
        return failing(Class::WrongResult, problems.join("; "), String::new());
    }

    // 3. The JIT honesty rule (#21482): compiled code must have RUN.
    if backend == Backend::Jit {
        if let Some(j) = &orig.jit {
            let detail = format!("{}/{} reached functions ran compiled ({} cached)", j.ran_compiled, j.reached, j.cached);
            let class = if j.ran_compiled == j.reached && j.reached > 0 {
                Class::Pass
            } else if j.ran_compiled == 0 {
                Class::Interpreted
            } else {
                Class::PartialJit
            };
            return Cell { class, detail, issues: vec![], diagnostic: String::new() };
        }
    }

    Cell { class: Class::Pass, detail: String::new(), issues: vec![], diagnostic: String::new() }
}

/// `s` with the text inside every pair of backticks removed (the backticks stay).
fn strip_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut inside = false;
    for c in s.chars() {
        if c == '`' {
            inside = !inside;
            out.push(c);
        } else if !inside {
            out.push(c);
        }
    }
    out
}

/// What kind of refusal the frontend's message is.  The kinds are as narrow as
/// the frontend's own wording lets them be, so that [`allowed_kinds`] can say
/// *which rule* a message is about.  The order matters: the first match wins.
fn refusal_kind(message: &str) -> &'static str {
    // Names the program chose (`let `returned` expects ...`) must not steer the
    // classification: empty every backtick-quoted span before matching.
    let m = strip_quoted(message);
    let has = |t: &str| m.contains(t);
    if has("primary: primary") {
        "unsupported-primary"
    } else if has("const-expression") {
        "const-expr"
    } else if has("nests deeper") {
        "nesting-limit"
    } else if has("Parse(") {
        "syntax"
    } else if has("unknown variable") {
        "unknown-variable"
    } else if has("unknown function") {
        "unknown-function"
    } else if has("recurs") || has("cycle") {
        "recursion"
    } else if has("call depth") {
        "call-depth"
    } else if has("arity") || has(" arguments") {
        "call-arity"
    } else if has("argument") {
        "call-arg-type"
    } else if has("duplicate") || has("already defined") {
        "duplicate"
    } else if has("loop variable") {
        "loop-variable"
    } else if has("missing return") || has("all paths") {
        "missing-return"
    } else if has("condition") {
        "condition"
    } else if has("signature") {
        "main-signature"
    } else if has("missing main") || has("no main") {
        "no-main"
    } else if has("assign to const") || has("cannot assign") || has("is a const") {
        "assign-const"
    } else if has("RAM") {
        "static-ram"
    } else if has("for bound") || has("range bound") {
        "for-bound"
    } else if has("calls main") || has("call to main") {
        "call-main"
    } else if has("void") {
        "void-value"
    } else if has("return") {
        "return-type"
    } else if has("binary expression type mismatch") {
        "binary-mismatch"
    } else if has("assignment to") {
        "assign-expects"
    } else if has("let `") {
        "let-expects"
    } else if has("const `") {
        "const-expects"
    } else if has("static `") {
        "static-expects"
    } else {
        "other"
    }
}

/// The refusal kinds that count as *the rule under test* for a catalogue id.
/// A refusal of any other kind is `refused-wrong-reason`: the frontend said no,
/// but not because of this rule, so the rule is not shown to be enforced.
///
/// **There is no catch-all.**  Every id lists the messages that are about it.
/// For a rule the frontend does not implement yet, the list names the message
/// it would be expected to emit; when the frontend gains the check and words it
/// differently, the row reads `refused-wrong-reason` until the list is extended,
/// which is the ratchet doing its job.
fn allowed_kinds(id: &str) -> &'static [&'static str] {
    // The frontend reports a literal that does not fit as a typed mismatch
    // (`let a: u4 = 16` is "expects U4, got U8").
    const MISMATCH: &[&str] = &["let-expects", "assign-expects", "const-expects", "static-expects", "binary-mismatch"];
    match id.get(4..7).unwrap_or("") {
        "E01" | "E02" => MISMATCH,
        "E03" => &["binary-mismatch"],
        "E04" => &["condition"],
        "E05" => &["return-type"],
        "E06" => &["missing-return"],
        "E07" => &["call-arity"],
        "E08" => &["call-arg-type"],
        "E09" => &["unknown-variable"],
        "E10" => &["unknown-function"],
        "E11" | "E12" => &["duplicate"],
        "E13" => &["assign-const"],
        "E14" => &["loop-variable"],
        "E15" => &["recursion"],
        "E16" => &["call-depth"],
        "E17" => &["static-ram"],
        "E18" => &["for-bound"],
        "E19" => &["loop-variable"],
        "E20" => &["no-main"],
        "E21" => &["main-signature"],
        "E22" => &["call-main"],
        "E23" => &["void-value"],
        "E24" => &["const-expr"],
        "E25" | "E26" => &["syntax"],
        "E27" => &["nesting-limit", "syntax"],
        // An id this table does not know refuses for no rule.
        _ => &[],
    }
}

/// The first NIB00 rule id (`nib.E24-nonconst-init`) in `message`, if any.
///
/// Backtick-quoted spans are emptied first ([`strip_quoted`]), so a program's
/// own text (an identifier called `nib.E24-nonconst-init`) cannot make a wrong
/// refusal look right.  A token is `nib.E`, two digits, `-`, then one or more
/// of `[a-z0-9-]`, ending at the first other character (so
/// `nib.E24-nonconst-init-extra` is one token, and a truncated `nib.E2` is
/// none).  Hand-rolled on purpose: no regex dependency.
fn refusal_id(message: &str) -> Option<String> {
    let m = strip_quoted(message);
    let mut from = 0;
    while let Some(at) = m[from..].find("nib.E") {
        let start = from + at;
        let b = m.as_bytes();
        let rest = start + 5;
        let id_char = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-';
        if b.len() > rest + 2
            && b[rest].is_ascii_digit()
            && b[rest + 1].is_ascii_digit()
            && b[rest + 2] == b'-'
        {
            let mut end = rest + 3;
            while end < b.len() && id_char(b[end]) {
                end += 1;
            }
            if end > rest + 3 {
                return Some(m[start..end].to_string());
            }
        }
        from = start + 1;
    }
    None
}

/// Judge one refusal message against the row's expected id.
///
/// Returns `None` when the refusal is for the rule under test, otherwise the
/// text for the `refused as ...` detail.
///
/// **An id in the message wins over wording.**  The id is the frontend's own
/// statement of which rule it applied, so an exact match is stronger evidence
/// than inferring the rule from prose, and a *different* id fails even when the
/// wording would have matched the expected kind.  The first id is the one that
/// counts.  The wording classifier ([`refusal_kind`]) is kept only as the
/// fallback for frontends or messages without ids (parser errors, say).
fn judge_refusal(message: &str, expected_id: &str) -> Option<String> {
    if let Some(found) = refusal_id(message) {
        return if found == expected_id {
            None
        } else {
            Some(found)
        };
    }
    let kind = refusal_kind(message);
    if allowed_kinds(expected_id).contains(&kind) {
        None
    } else {
        Some(kind.to_string())
    }
}

/// Evaluate one refusal row.  The frontend is the same for every backend, so a
/// refusal row has one cell, in the `frontend` column.
pub fn eval_refusal(e: &Entry) -> Cell {
    match runners::frontend_limited(&e.src) {
        Err(runners::FrontendFailure::Refused(m)) => {
            match judge_refusal(&m, e.expect_refusal.as_deref().unwrap_or("")) {
                None => Cell { class: Class::RefusedOk, detail: String::new(), issues: vec![], diagnostic: m },
                Some(found) => failing_with(Class::RefusedWrongReason, format!("refused as {found}"), m),
            }
        }
        Err(runners::FrontendFailure::Panicked(m)) => {
            failing_with(Class::Crash, format!("stage frontend: {}", reason("frontend", &m)), m)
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
///
/// A rule attributes a cell **only if that cell was already failing in the
/// committed ledger** (`was_failing`).  A cell that has just started to fail is
/// `NEW` however well a rule seems to fit it: a regression must be looked at by
/// a person, not absorbed by an existing issue number.  (`gen` refuses to
/// record regressions unless `NIB_CONFORMANCE_ACCEPT_REGRESSIONS=1`.)
pub fn attribute(e: &Entry, column: &str, cell: &mut Cell, was_failing: bool) {
    if cell.class.is_good() || matches!(cell.class, Class::NotRun(_)) {
        return;
    }
    cell.issues = if !was_failing {
        vec!["NEW".to_string()]
    } else if e.kind == Kind::Refuse {
        defects::attribute_refusal(&e.id, e.expect_refusal.as_deref().unwrap_or(""), &cell.class, &e.src)
    } else {
        defects::attribute_run(e, column, &cell.class, &cell.detail, &cell.diagnostic)
    };
}

/// Was this cell failing in the committed ledger?
pub fn was_failing(committed: Option<&Value>, id: &str, column: &str) -> bool {
    committed
        .and_then(|l| l["programs"][id]["cells"][column]["class"].as_str())
        .is_some_and(|c| !matches!(c, "pass" | "refused-ok" | "pass-8bit") && !c.starts_with("not-run"))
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
        "oracle": "nib-semantics, NIB00 0.3.0",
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
         column an entry counts as a pass only for programs where **every function the run \
         reaches executed as compiled code**; `not run compiled` is the number whose value was \
         right but which ran (wholly or partly) in the interpreter (#21482).\n\n",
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
            let mut eight = 0usize;
            let mut fail = 0usize;
            let mut issues: Vec<String> = vec![];
            let mut not_run = false;
            for e in es {
                let cell = &cells[&e.id][*c];
                match &cell.class {
                    Class::Pass => pass += 1,
                    Class::Pass8Bit => eight += 1,
                    Class::Interpreted | Class::PartialJit => {
                        interp += 1;
                        issues.extend(cell.issues.iter().cloned());
                    }
                    Class::NotRun(_) => not_run = true,
                    _ => {
                        fail += 1;
                        issues.extend(cell.issues.iter().cloned());
                    }
                }
            }
            issues.sort();
            issues.dedup();
            let n = es.len();
            let text = if not_run {
                "not run".to_string()
            } else if pass == n {
                format!("pass {pass}/{n}")
            } else {
                let mut t = format!("{pass}/{n} pass");
                if interp > 0 {
                    t.push_str(&format!(", {interp} not run compiled"));
                }
                if eight > 0 {
                    t.push_str(&format!(", {eight} 8-bit only"));
                }
                if fail > 0 {
                    t.push_str(&format!(", {fail} FAIL"));
                }
                format!("{t} {}", issues.join(","))
            };
            out.push_str(&format!(" {text} |"));
        }
        out.push('\n');
    }
    out.push_str("\n## Programs the frontend must refuse\n\nOne frontend serves every backend, so a refusal row has one cell. ");
    out.push_str("`refused n/N` counts **only** rows the frontend refused for the rule under test (`refused-ok`): that is the only class that shows the rule is enforced. `wrong-reason` rows were refused, but for another reason, so they prove nothing about the rule; `accepted` rows were taken although NIB00 refuses them; `crash` rows panicked or hung.\n\n");
    out.push_str("| catalogue id | rows | frontend |\n|---|---:|---|\n");
    let mut by_id: BTreeMap<String, Vec<&Entry>> = BTreeMap::new();
    for e in entries.iter().filter(|e| e.kind == Kind::Refuse) {
        by_id.entry(e.expect_refusal.clone().unwrap_or_default()).or_default().push(e);
    }
    for (id, es) in &by_id {
        let mut ok = 0;
        let mut accepted = 0;
        let mut wrong = 0;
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
                Class::RefusedWrongReason => {
                    wrong += 1;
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
            if wrong > 0 {
                t.push_str(&format!(", wrong-reason {wrong}"));
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_program_chose_do_not_steer_the_kind() {
        // An identifier called `returned` or `argument` must not make a plain
        // `let` mismatch look like a return-type or call-argument refusal.
        let m = "FrontendError { message: \"Type([\\\"let `returned` expects U4, got U8\\\"])\" }";
        assert_eq!(refusal_kind(m), "let-expects");
        let m = "Type([\"static `argument` expects U4, got U8\"])";
        assert_eq!(refusal_kind(m), "static-expects");
        let m = "Type([\"unknown variable `void`\"])";
        assert_eq!(refusal_kind(m), "unknown-variable");
        assert_eq!(refusal_kind("Type([\"binary expression type mismatch: U8 vs U4\"])"), "binary-mismatch");
        assert_eq!(strip_quoted("a `b c` d `e`"), "a `` d ``");
    }

    const E24: &str = "nib.E24-nonconst-init";
    const E24_WORDING: &str = "a const-expression is required here";

    #[test]
    fn exact_id_is_ok() {
        let m = format!(
            "TypeCheck([\"{E24}: a call cannot appear in a const or static initialiser\"])"
        );
        assert_eq!(judge_refusal(&m, E24), None);
    }

    #[test]
    fn a_different_id_fails_even_when_the_wording_matches() {
        assert_eq!(refusal_kind(E24_WORDING), "const-expr");
        let m = format!("nib.E07-call-arity: {E24_WORDING}");
        assert_eq!(
            judge_refusal(&m, E24),
            Some("nib.E07-call-arity".to_string())
        );
    }

    #[test]
    fn an_id_inside_backticks_is_ignored() {
        let m = format!("unknown variable `{E24}`");
        assert_eq!(refusal_id(&m), None);
        // And so the wording classifier decides: not a const-expr refusal.
        assert!(judge_refusal(&m, E24).is_some());
        // A quoted right id cannot rescue a wrong real one.
        let m = format!("nib.E07-call-arity: bad `{E24}`");
        assert_eq!(
            judge_refusal(&m, E24),
            Some("nib.E07-call-arity".to_string())
        );
    }

    #[test]
    fn the_first_of_two_ids_wins() {
        let m = format!("{E24}: x (also nib.E07-call-arity)");
        assert_eq!(judge_refusal(&m, E24), None);
        let m = format!("nib.E07-call-arity: x (also {E24})");
        assert_eq!(
            judge_refusal(&m, E24),
            Some("nib.E07-call-arity".to_string())
        );
    }

    #[test]
    fn a_truncated_prefix_is_not_an_id() {
        assert_eq!(refusal_id("nib.E2"), None);
        assert_eq!(refusal_id("nib.E24"), None);
        assert_eq!(refusal_id("nib.E24-"), None);
        assert_eq!(refusal_id("nib.E2x-foo"), None);
        // A later valid id is still found after a bogus prefix.
        assert_eq!(
            refusal_id("nib.E2 then nib.E24-nonconst-init"),
            Some(E24.to_string())
        );
    }

    #[test]
    fn the_token_runs_to_the_first_non_matching_char() {
        let m = format!("{E24}-extra: x");
        assert_eq!(refusal_id(&m), Some(format!("{E24}-extra")));
        assert_eq!(judge_refusal(&m, E24), Some(format!("{E24}-extra")));
        // Punctuation ends the token.
        assert_eq!(refusal_id(&format!("({E24}).")), Some(E24.to_string()));
    }

    #[test]
    fn no_id_falls_back_to_the_wording_classifier() {
        assert_eq!(judge_refusal(E24_WORDING, E24), None);
        assert_eq!(
            judge_refusal("binary expression type mismatch: U8 vs U4", E24),
            Some("binary-mismatch".to_string())
        );
    }
}
