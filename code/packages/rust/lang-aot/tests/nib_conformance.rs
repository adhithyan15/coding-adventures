//! # `nib-conformance`: Nib against every backend, on full-width values
//!
//! A differential harness (issue #21487, part of epic #21471, "Nib should be
//! provably compiled to all backends; don't stop at support exists").
//!
//! For every program in the corpus it asks the **reference interpreter**
//! (`nib-semantics`, an independent implementation of NIB00) what the program
//! means, then runs the program through the compiler and each of the eight
//! backends (native, LLVM, WASM, JVM, CLR, BEAM, the VM and the JIT) and
//! compares.  The result of every `(program, column)` cell is classified and
//! written to a **ledger** that is committed to the repository.
//!
//! ```text
//!   corpus/*.nib ──► oracle (r, S) ──┐
//!        │                           ├─► compare ─► class per cell ─► ledger
//!        └─► frontend ─► IIR ─► 8 backends ┘
//! ```
//!
//! Read these modules in this order:
//!
//! 1. `corpus.rs`: what programs there are and where they come from;
//! 2. `observe.rs`: how `(r, S)` is read from a backend (the statics have no
//!    output channel, so the program is rewritten to compare them in-source);
//! 3. `runners.rs`: the eight backend runners;
//! 4. `ledger.rs`: classes, the ledger, the tables;
//! 5. `defects.rs`: which issue explains each failing cell.
//!
//! ## Modes
//!
//! ```text
//! cargo test -p lang-aot --test nib_conformance -- --nocapture             # check
//! NIB_CONFORMANCE=gen cargo test -p lang-aot --test nib_conformance -- --nocapture   # regenerate
//! ```
//!
//! * **check** (the default) re-runs every cell and fails if the regenerated
//!   ledger differs from the committed one in **either** direction: a new
//!   failure fails (a regression), and a newly passing cell fails too, until
//!   `gen` records it, so a fix is never left unwritten.
//! * **gen** rewrites `nib-conformance-results.json`,
//!   `nib-conformance-features.md` and the mirrored `corpus/edge/*.nib`.
//!
//! No cell is ignored or quarantined.  The one legitimate absence is a missing
//! toolchain (as in `lang_matrix`): such a cell is classed `not-run (tool
//! missing: X)`, **excluded** from `check` and printed as a `SKIP` line, while
//! every cell that did run must match the committed ledger exactly.  `gen`
//! refuses to run on a host with a tool missing, so the ledger is always whole.
//!
//! See `tests/nib_conformance/README.md`.

mod nib_conformance {
    pub mod corpus;
    pub mod defects;
    pub mod edge;
    pub mod ledger;
    pub mod observe;
    pub mod runners;
}

use nib_conformance::corpus::{self, Entry, Kind};
use nib_conformance::ledger::{self, Cell, Cells, Class, Prepared, FRONTEND};
use nib_conformance::runners::Backend;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const RESULTS: &str = "nib-conformance-results.json";
const FEATURES: &str = "nib-conformance-features.md";

/// Serialises the writer of `corpus/edge/` (`gen`) against the tests that read
/// the corpus files, which run on other threads of the same binary.
static CORPUS_FILES: Mutex<()> = Mutex::new(());

fn gen_mode() -> bool {
    std::env::var("NIB_CONFORMANCE").is_ok_and(|v| v == "gen")
}

/// Ask the oracle about every run row.
fn prepare_all(entries: &[Entry]) -> BTreeMap<String, Prepared> {
    let mut out = BTreeMap::new();
    for e in entries.iter().filter(|e| e.kind == Kind::Run) {
        let p = ledger::prepare(e).unwrap_or_else(|m| panic!("corpus row {}: {m}", e.id));
        out.insert(e.id.clone(), p);
    }
    out
}

/// One unit of work: a run row on a backend, or a refusal row.
enum Job<'a> {
    Run(&'a Entry, &'a Prepared, Backend),
    Refuse(&'a Entry),
}

/// Evaluate every cell, in parallel.  The subprocess backends spend nearly all
/// their time waiting on `clang`, `java`, `dotnet` and `erl`, so a few worker
/// threads are enough to use the machine.
fn evaluate(entries: &[Entry], prepared: &BTreeMap<String, Prepared>, committed: Option<&serde_json::Value>) -> Cells {
    let mut jobs: Vec<Job> = Vec::new();
    for e in entries {
        match e.kind {
            Kind::Run => {
                for b in Backend::ALL {
                    jobs.push(Job::Run(e, &prepared[&e.id], b));
                }
            }
            Kind::Refuse => jobs.push(Job::Refuse(e)),
        }
    }
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results: Mutex<Vec<(String, String, Cell)>> = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 6);
    let total = jobs.len();
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some(job) = jobs.get(i) else { break };
                let (id, col, mut cell, entry) = match job {
                    Job::Run(e, p, b) => (e.id.clone(), b.name().to_string(), ledger::eval_run(e, p, *b), *e),
                    Job::Refuse(e) => (e.id.clone(), FRONTEND.to_string(), ledger::eval_refusal(e), *e),
                };
                ledger::attribute(entry, &col, &mut cell, ledger::was_failing(committed, &id, &col));
                results.lock().expect("results").push((id, col, cell));
                let d = done.fetch_add(1, Ordering::SeqCst) + 1;
                if d.is_multiple_of(250) {
                    eprintln!("nib-conformance: {d}/{total} cells");
                }
            });
        }
    });
    let mut cells: Cells = BTreeMap::new();
    for (id, col, cell) in results.into_inner().expect("results") {
        cells.entry(id).or_default().insert(col, cell);
    }
    cells
}

// ---------------------------------------------------------------------------
// sim/clr: the shipping IL on the in-repo machine (LANG110)
// ---------------------------------------------------------------------------

/// What `sim/clr` saw for one program, or for one row (the program and its
/// static observers).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Sim {
    /// The entry returned this value (read from the launcher's result channel).
    Value(i64),
    /// The row's result and statics equal the oracle's.
    Pass,
    /// It ran, and the result or a static differs.
    WrongResult(String),
    /// The frontend or the IL emitter refused: the stage as the ledger spells it.
    Refused(&'static str),
    /// The machine's loader rejected the emitted text.
    LoadRejected(String),
    /// A trap, a platform fault, or a frontend panic.
    Died(String),
    /// The machine could not give a verdict: an internal fault, a limit or a
    /// missing result.  This never agrees with anything.
    NoVerdict(String),
    /// Not modelled yet (LANG110 §7.2): neither a pass nor a failure.
    Unmodelled(String),
}

/// The same source and the same `lang-aot` entry point the `clr` column gives
/// `ilasm`, run on `clr-il-machine` instead.
fn sim_clr(src: &str) -> Sim {
    use clr_il_machine::{load, Fault, Host, Limits, LoadError, Outcome};
    use nib_conformance::runners::FrontendFailure;
    let module = match nib_conformance::runners::frontend(src) {
        Ok(m) => m,
        Err(FrontendFailure::Refused(_)) => return Sim::Refused("stage frontend"),
        Err(FrontendFailure::Panicked(why)) => return Sim::Died(why),
    };
    let il = match lang_aot::compile_iir_to_cil_text(module, "Main") {
        Ok(il) => il,
        Err(_) => return Sim::Refused("stage clr-emit"),
    };
    let program = match load(&il) {
        Ok(p) => p,
        Err(e @ LoadError::Unmodelled { .. }) => return Sim::Unmodelled(e.to_string()),
        Err(LoadError::Rejected { code, .. }) => return Sim::LoadRejected(format!("{code:?}")),
    };
    let (mut input, mut stdout, mut stderr): (&[u8], Vec<u8>, Vec<u8>) = (b"", Vec::new(), Vec::new());
    let report = program.run(
        Host { stdin: &mut input, stdout: &mut stdout, stderr: &mut stderr },
        Limits { steps: 50_000_000, memory: 256 << 20, frames: 100_000 },
    );
    let line = report.line;
    match report.outcome {
        Outcome::Completed => String::from_utf8_lossy(&stderr)
            .strip_prefix("<<EXIT>>")
            .and_then(|t| t.strip_suffix("<</EXIT>>"))
            .and_then(|v| v.parse().ok())
            .map_or_else(|| Sim::NoVerdict("no result".to_string()), Sim::Value),
        Outcome::Unmodelled(what) => Sim::Unmodelled(what.to_string()),
        Outcome::Fault(Fault::Internal) => Sim::NoVerdict(format!("internal fault at line {line}")),
        Outcome::Limit(kind) => Sim::NoVerdict(format!("limit {kind:?} at line {line}")),
        other => Sim::Died(format!("{other:?} at line {line}")),
    }
}

/// Fold a row's runs the way `ledger::eval_run` folds the real column's: the
/// original program first, then each observer (which returns 0 when it agrees
/// with the oracle).  A wrong original stays `wrong-result` when an observer
/// then dies.  A rejection or a missing verdict is never folded away.
fn sim_row(want: i64, original: Sim, observers: impl IntoIterator<Item = Sim>) -> Sim {
    let mut wrong = match original {
        Sim::Value(v) if v == want => None,
        Sim::Value(v) => Some(format!("want {want}, got {v}")),
        failed => return failed,
    };
    for observer in observers {
        match observer {
            Sim::Value(0) => {}
            Sim::Value(k) => {
                wrong.get_or_insert(format!("observer returned {k}"));
            }
            hard @ (Sim::LoadRejected(_) | Sim::NoVerdict(_) | Sim::Unmodelled(_)) => return hard,
            failed if wrong.is_none() => return failed,
            _ => {}
        }
    }
    wrong.map_or(Sim::Pass, Sim::WrongResult)
}

/// Does the machine's verdict agree with what real `dotnet` recorded?  By
/// class, never by "both failed".
fn agrees(sim: &Sim, class: &str, detail: &str) -> bool {
    match sim {
        Sim::Pass => class == "pass",
        Sim::WrongResult(_) => class == "wrong-result",
        Sim::Refused(stage) => class == "compile-error" && detail.starts_with(stage),
        Sim::Died(_) => class == "crash",
        Sim::Value(_) | Sim::LoadRejected(_) | Sim::NoVerdict(_) | Sim::Unmodelled(_) => false,
    }
}

/// The rows whose emitted IL the machine's loader rejects, with the check that
/// fired.  A rejection is not counted as agreement: an over-strict loader would
/// look the same.  So each one is listed here, must be a row real CoreCLR
/// refused to load too (`InvalidProgramException`), and the list must match
/// exactly in both directions.
const SIM_CLR_LOAD_REJECTED: &[(&str, &str)] = &[
    ("audit-bool-static-assign", "StackUnderflow"),
    ("audit-else-if-chain-all-return", "FallsOffEnd"),
    ("audit-fn-void-call-stmt", "StackUnderflow"),
    ("audit-ifelse-both-return-main", "FallsOffEnd"),
    ("audit-loop-calls-in-body", "StackUnderflow"),
    ("audit-loop-wrapping-counter-spec-ex4", "StackUnderflow"),
    ("audit-spec-ex4-wrapping-counter-VERBATIM", "StackUnderflow"),
    ("audit-spec-ex5-saturating-VERBATIM", "StackUnderflow"),
    ("audit-spec-ex5-saturating-result", "StackUnderflow"),
    ("audit-static-callee-modifies-caller-local-same-name", "StackUnderflow"),
    ("audit-static-mutation-across-calls", "StackUnderflow"),
    ("audit-void-call-in-loop-no-static", "StackUnderflow"),
    ("audit-void-call-no-static", "StackUnderflow"),
    ("audit-void-call-sidefx-static", "StackUnderflow"),
    ("audit-void-call-with-param", "StackUnderflow"),
    ("issue21475-ifelse-both-return", "FallsOffEnd"),
    ("issue21475-ifelse-both-return-low", "FallsOffEnd"),
    ("issue21475-ifelse-nested-return", "FallsOffEnd"),
    ("issue21476-void-call-static", "StackUnderflow"),
    ("issue21476-void-call-stmt", "StackUnderflow"),
    ("issue21478-bool-static-set", "StackUnderflow"),
    ("spec-accepted-programs-table-11", "FallsOffEnd"),
    ("spec-example-3-counting-loop-01", "StackUnderflow"),
    ("spec-example-4-wrapping-counter-01", "StackUnderflow"),
    ("spec-example-5-saturating-accumulator-01", "StackUnderflow"),
    ("spec-example-ex3-counting-loop", "StackUnderflow"),
    ("spec-example-ex4-wrapping-counter", "StackUnderflow"),
    ("spec-example-ex5-saturating-accumulator", "StackUnderflow"),
    ("spec-n10-functions-01", "StackUnderflow"),
    ("spec-n10-functions-04", "FallsOffEnd"),
    ("spec-n7-globals-visible-everywhere-and-calls-before-declaration-01", "StackUnderflow"),
    ("spec-n9-statics-and-consts-03", "StackUnderflow"),
];

/// `sim/clr` reaches the verdict class the committed ledger records for real
/// `dotnet`, on every run row.  It needs no toolchain.  It is not yet a ledger
/// column.
#[test]
fn sim_clr_reaches_the_recorded_clr_verdict_on_every_run_row() {
    let dir = corpus::data_dir();
    let entries = corpus::load();
    let prepared = prepare_all(&entries);
    let committed: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(RESULTS)).expect("ledger")).expect("ledger json");
    let (mut agree, mut passes) = (0usize, 0usize);
    let (mut disagree, mut rejected) = (Vec::new(), Vec::new());
    for e in entries.iter().filter(|e| e.kind == Kind::Run) {
        let p = &prepared[&e.id];
        let want = if p.main_void { 0 } else { i64::from(p.r) };
        let sim = sim_row(want, sim_clr(&e.src), p.observers.iter().map(|o| sim_clr(o)));
        let cell = &committed["programs"][e.id.as_str()]["cells"]["clr"];
        let class = cell["class"].as_str().unwrap_or("absent");
        let detail = cell["detail"].as_str().unwrap_or("");
        match &sim {
            Sim::LoadRejected(code) if class == "compile-error" && detail.starts_with("stage clr-load") => {
                rejected.push((e.id.clone(), code.clone()));
            }
            s if agrees(s, class, detail) => {
                agree += 1;
                passes += usize::from(*s == Sim::Pass);
            }
            s => disagree.push(format!("{}: ledger {class} ({detail}), sim {s:?}", e.id)),
        }
    }
    eprintln!(
        "sim/clr: {agree} rows agree with the ledger by class ({passes} pass), {} load-rejected \
         (listed, not counted), {} disagree",
        rejected.len(),
        disagree.len()
    );
    assert!(disagree.is_empty(), "{disagree:#?}");
    rejected.sort();
    let rejected: Vec<(&str, &str)> = rejected.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(rejected, SIM_CLR_LOAD_REJECTED);
    assert!(passes > 0);
}

/// Negative controls for the comparison itself.
#[test]
fn sim_clr_agreement_is_by_class() {
    let why = String::new;
    let classes = ["pass", "wrong-result", "compile-error", "crash"];
    let only = |sim: Sim, class: &str| {
        for c in classes {
            assert_eq!(agrees(&sim, c, "stage frontend"), c == class, "{sim:?} vs {c}");
        }
    };
    only(Sim::Pass, "pass");
    only(Sim::WrongResult(why()), "wrong-result");
    only(Sim::Refused("stage frontend"), "compile-error");
    only(Sim::Died(why()), "crash");
    assert!(!agrees(&Sim::Refused("stage clr-emit"), "compile-error", "stage clr-load"));
    for never in [Sim::LoadRejected(why()), Sim::NoVerdict(why()), Sim::Unmodelled(why())] {
        only(never.clone(), "");
        // Not hidden behind an earlier wrong answer either.
        assert_eq!(sim_row(1, Sim::Value(2), [never.clone()]), never);
    }
    assert_eq!(sim_row(1, Sim::Value(1), [Sim::Value(0)]), Sim::Pass);
    assert_eq!(sim_row(1, Sim::Value(1), [Sim::Died(why())]), Sim::Died(why()));
    assert!(matches!(sim_row(1, Sim::Value(2), [Sim::Died(why())]), Sim::WrongResult(_)));
    assert!(matches!(sim_row(1, Sim::Value(1), [Sim::Value(3)]), Sim::WrongResult(_)));
}

/// The edge programs mirrored on disk, as `(relative path, text)`.
fn edge_files() -> Vec<(String, String)> {
    nib_conformance::edge::programs()
        .into_iter()
        .map(|p| (format!("corpus/edge/{}.nib", p.id), p.src))
        .collect()
}

fn report(entries: &[Entry], cells: &Cells) {
    eprintln!("\n=== nib-conformance: cells per column and class ===\n{}", ledger::summary_table(entries, cells));
    let mut new_cells = vec![];
    let mut missing: Vec<String> = vec![];
    for e in entries {
        for (col, c) in &cells[&e.id] {
            if c.issues.iter().any(|i| i == "NEW") {
                new_cells.push((e, col, c));
            }
            if let Class::NotRun(t) = &c.class {
                if !missing.contains(t) {
                    missing.push(t.clone());
                }
            }
        }
    }
    if !missing.is_empty() {
        eprintln!("NOT RUN (tool missing): {}", missing.join(", "));
    }
    if !new_cells.is_empty() {
        eprintln!("\n=== failing cells with no known issue (NEW) ===");
        for (e, col, c) in new_cells {
            eprintln!("- {} on {}: {} {} | {}", e.id, col, c.class, c.detail, c.diagnostic);
        }
    }
}

/// Describe how the regenerated ledger differs from the committed one.
///
/// The walk is over the **union** of rows and columns of both ledgers, so a
/// row or column that exists on only one side is a difference, not something
/// the loop silently never visits.  Every field is compared (kind, family,
/// origin, the oracle's expectation, and each cell's class, detail and issues).
///
/// Returns `(problems, skips)`.  A cell whose *new* class is `not-run (tool
/// missing: X)` is **excluded** from the comparison and listed in `skips`: the
/// only legitimate reason not to run a cell is that this host lacks the tool,
/// and a host without clang must not fail the ledger of a host that has it.
/// Every cell that did run is compared exactly, in both directions.
fn diff(old: &serde_json::Value, new: &serde_json::Value) -> (Vec<String>, Vec<String>) {
    let mut out = vec![];
    let mut skips = vec![];
    let empty = serde_json::Map::new();
    let op = old["programs"].as_object().unwrap_or(&empty);
    let np = new["programs"].as_object().unwrap_or(&empty);
    let ids: std::collections::BTreeSet<&String> = op.keys().chain(np.keys()).collect();
    for id in ids {
        let (orow, nrow) = match (op.get(id), np.get(id)) {
            (None, Some(_)) => {
                out.push(format!("{id}: new program, not in the committed ledger"));
                continue;
            }
            (Some(_), None) => {
                out.push(format!("{id}: in the committed ledger but no longer in the corpus"));
                continue;
            }
            (Some(o), Some(n)) => (o, n),
            (None, None) => continue,
        };
        for field in ["kind", "family", "origin", "expect"] {
            if orow[field] != nrow[field] {
                out.push(format!("{id}: {field} changed: {} -> {}", orow[field], nrow[field]));
            }
        }
        let oc = orow["cells"].as_object().unwrap_or(&empty);
        let nc = nrow["cells"].as_object().unwrap_or(&empty);
        let cols: std::collections::BTreeSet<&String> = oc.keys().chain(nc.keys()).collect();
        for col in cols {
            let (ocell, ncell) = (oc.get(col), nc.get(col));
            if let Some(n) = ncell {
                if n["class"].as_str().is_some_and(|c| c.starts_with("not-run")) {
                    skips.push(format!("SKIP {id} [{col}]: {}", n["class"].as_str().unwrap_or("")));
                    continue;
                }
            }
            if ocell == ncell {
                continue;
            }
            let class_of = |c: Option<&serde_json::Value>| c.map_or("(absent)".to_string(), |c| c["class"].as_str().unwrap_or("?").to_string());
            let (was, now) = (class_of(ocell), class_of(ncell));
            let verdict = match (was.as_str(), now.as_str()) {
                (w, "pass" | "refused-ok") if w != now => "IMPROVED, record it with gen",
                ("pass" | "refused-ok", _) => "REGRESSED",
                _ => "changed",
            };
            let shown = ncell.map_or("(absent)".to_string(), |c| c.to_string());
            out.push(format!("{id} [{col}]: {was} -> {now} ({verdict}); now {shown}"));
        }
    }
    (out, skips)
}

/// The cells that got worse: good before and not good now, or failing before
/// in one class and now in another.  `gen` prints these and refuses to record
/// them unless the regression is accepted on purpose.
fn regressions(old: &serde_json::Value, new: &serde_json::Value) -> Vec<String> {
    // How much evidence a class carries: a full pass is 2, a pass that proved
    // less (`pass-8bit`) is 1, anything else is a failure, 0.  Losing evidence
    // is a regression even when the cell still "passes".
    let rank = |c: &str| match c {
        "pass" | "refused-ok" => 2,
        "pass-8bit" => 1,
        _ => 0,
    };
    let empty = serde_json::Map::new();
    let op = old["programs"].as_object().unwrap_or(&empty);
    let np = new["programs"].as_object().unwrap_or(&empty);
    let mut out = vec![];
    for (id, nrow) in np {
        let Some(orow) = op.get(id) else { continue };
        let (oc, nc) = (orow["cells"].as_object().unwrap_or(&empty), nrow["cells"].as_object().unwrap_or(&empty));
        for (col, ncell) in nc {
            let (Some(o), Some(n)) = (oc.get(col).and_then(|c| c["class"].as_str()), ncell["class"].as_str()) else { continue };
            if o == n || n.starts_with("not-run") {
                continue;
            }
            if rank(n) < rank(o) {
                out.push(format!("REGRESSED {id} [{col}]: {o} -> {n} (less evidence)"));
            } else if rank(o) == 0 && rank(n) == 0 {
                out.push(format!("REGRESSED {id} [{col}]: failure class changed {o} -> {n}"));
            }
        }
    }
    out
}

/// The columns this host must run completely.
///
/// `lang_matrix` skips an absent toolchain but holds a column to a floor
/// wherever its toolchain is present (`proven_columns_do_not_silently_skip`):
/// the in-process columns (wasm, vm, jit) are always required, and so is native
/// on x86-64 Linux and macOS.  `NIB_CONFORMANCE_REQUIRE_TOOLS` adds columns:
/// a comma-separated list of column names, or `all`.
fn required_columns() -> Vec<String> {
    let extra = std::env::var("NIB_CONFORMANCE_REQUIRE_TOOLS").unwrap_or_default();
    parse_required(&extra).unwrap_or_else(|e| panic!("NIB_CONFORMANCE_REQUIRE_TOOLS: {e}"))
}

/// The always-required columns plus the ones `extra` names.  An unknown name is
/// an error: a typo must not silently require nothing.
fn parse_required(extra: &str) -> Result<Vec<String>, String> {
    let mut cols: Vec<String> = ["wasm", "vm", "jit"].iter().map(|s| s.to_string()).collect();
    // native is required where the ledger's native column was recorded: an
    // x86-64 Linux or macOS host (see `runners::tool_missing`, #21688).
    if cfg!(all(any(target_os = "linux", target_os = "macos"), target_arch = "x86_64")) {
        cols.push("native".into());
    }
    for c in extra.split(',').map(str::trim).filter(|c| !c.is_empty()) {
        if c == "all" || c == "1" {
            cols.extend(Backend::ALL.iter().map(|b| b.name().to_string()));
        } else if Backend::ALL.iter().any(|b| b.name() == c) {
            cols.push(c.to_string());
        } else {
            let known: Vec<&str> = Backend::ALL.iter().map(|b| b.name()).collect();
            return Err(format!("unknown column {c:?}; known: all, {}", known.join(", ")));
        }
    }
    cols.sort();
    cols.dedup();
    Ok(cols)
}

/// One line per required column that has a `not-run` cell.
fn required_columns_not_run(cells: &Cells, required: &[String]) -> Vec<String> {
    let mut out = vec![];
    for col in required {
        let missing: Vec<&str> = cells
            .values()
            .filter_map(|m| m.get(col))
            .filter_map(|c| match &c.class {
                Class::NotRun(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        if let Some(t) = missing.first() {
            out.push(format!("column {col}: {} cell(s) not run (tool missing: {t})", missing.len()));
        }
    }
    out
}

/// The ratchet.  This is the one test that runs every cell.
#[test]
fn nib_conformance_ratchet() {
    let started = std::time::Instant::now();
    let mut entries = corpus::load();
    // Development aid, not a mode of the ratchet: `NIB_CONFORMANCE=probe` with
    // `NIB_CONFORMANCE_FILTER=<substring>` runs only the matching rows and
    // prints every cell with its diagnostic.  It never passes or fails.
    let probe = std::env::var("NIB_CONFORMANCE").is_ok_and(|v| v == "probe");
    if probe {
        let f = std::env::var("NIB_CONFORMANCE_FILTER").unwrap_or_default();
        entries.retain(|e| e.id.contains(&f));
        if let Ok(k) = std::env::var("NIB_CONFORMANCE_KIND") {
            entries.retain(|e| (e.kind == Kind::Refuse) == (k == "refuse"));
        }
    }
    let prepared = prepare_all(&entries);
    let dir = corpus::data_dir();
    // The committed ledger, if there is one: it says which cells were already
    // failing (only those may be attributed to an issue by a rule) and is what
    // `check` compares against and `gen` guards.
    let committed_text = std::fs::read_to_string(dir.join(RESULTS)).ok();
    let committed: Option<serde_json::Value> = committed_text.as_deref().and_then(|t| serde_json::from_str(t).ok());
    let cells = evaluate(&entries, &prepared, committed.as_ref());
    if probe {
        for e in &entries {
            for (col, c) in &cells[&e.id] {
                eprintln!("{:<48} {:<9} {:<26} {} | {} | {:?}", e.id, col, c.class.to_string(), c.detail, c.diagnostic, c.issues);
            }
        }
        return;
    }
    let ledger = ledger::ledger_json(&entries, &prepared, &cells);
    let results_text = ledger::ledger_text(&ledger);
    let features_text = ledger::feature_table(&entries, &cells);
    report(&entries, &cells);
    eprintln!("nib-conformance: {} programs, {} cells, {:.1?}", entries.len(), cells.values().map(|m| m.len()).sum::<usize>(), started.elapsed());

    // Columns that must have run completely on this host.
    let not_run = required_columns_not_run(&cells, &required_columns());
    assert!(
        not_run.is_empty(),
        "NIB_CONFORMANCE_REQUIRE_TOOLS names columns that could not run on this host:\n{}",
        not_run.join("\n")
    );

    if gen_mode() {
        assert!(
            !cells.values().flat_map(|m| m.values()).any(|c| matches!(c.class, Class::NotRun(_))),
            "gen refuses to record a ledger with not-run cells: run it on a host with every toolchain"
        );
        // Never record a worse ledger by accident: every REGRESSED cell is
        // printed, and gen refuses unless the regression is accepted on purpose.
        if let Some(old) = &committed {
            let regressions = regressions(old, &ledger);
            if !regressions.is_empty() {
                eprintln!("\n=== REGRESSED cells ({}) ===", regressions.len());
                for r in &regressions {
                    eprintln!("{r}");
                }
                assert!(
                    std::env::var("NIB_CONFORMANCE_ACCEPT_REGRESSIONS").is_ok_and(|v| v == "1"),
                    "gen refuses to record {} regressed cell(s) (listed above). Fix them, or accept them on \
                     purpose with NIB_CONFORMANCE_ACCEPT_REGRESSIONS=1",
                    regressions.len()
                );
            }
        }
        let _files = CORPUS_FILES.lock().unwrap_or_else(|e| e.into_inner());
        std::fs::write(dir.join(RESULTS), &results_text).expect("write results");
        std::fs::write(dir.join(FEATURES), &features_text).expect("write features");
        std::fs::create_dir_all(dir.join("corpus/edge")).expect("edge dir");
        for stale in std::fs::read_dir(dir.join("corpus/edge")).expect("edge dir").flatten() {
            std::fs::remove_file(stale.path()).expect("remove stale edge file");
        }
        for (path, text) in edge_files() {
            std::fs::write(dir.join(path), text).expect("write edge file");
        }
        eprintln!("nib-conformance: ledger, feature table and edge corpus regenerated");
        return;
    }

    let committed_text = committed_text.unwrap_or_else(|| panic!("{RESULTS} is missing: run with NIB_CONFORMANCE=gen"));
    let old = committed.expect("committed ledger is JSON");
    let (mut problems, skips) = diff(&old, &ledger);
    // A SKIP line per cell the host could not run; the rest is compared exactly.
    // Whole-file text comparisons only make sense when nothing was skipped.
    for l in &skips {
        eprintln!("{l}");
    }
    if !skips.is_empty() {
        eprintln!("nib-conformance: {} cell(s) SKIPPED, tool missing on this host", skips.len());
    }
    if skips.is_empty() && problems.is_empty() && committed_text != results_text {
        problems.push("the ledger differs from the committed text only in formatting".to_string());
    }
    let committed_features = std::fs::read_to_string(dir.join(FEATURES)).unwrap_or_default();
    if skips.is_empty() && problems.is_empty() && committed_features != features_text {
        problems.push(format!("{FEATURES} is out of date"));
    }
    assert!(
        problems.is_empty(),
        "\nthe Nib conformance ledger changed ({} difference(s)). A regression is a bug to fix; an \
         improvement must be recorded with:\n    NIB_CONFORMANCE=gen cargo test -p lang-aot --test nib_conformance -- --nocapture\n\n{}\n",
        problems.len(),
        problems.iter().take(60).cloned().collect::<Vec<_>>().join("\n")
    );
}

// ---------------------------------------------------------------------------
// Fast checks that the corpus itself is sound
// ---------------------------------------------------------------------------

/// The manifest and the files agree, and every file is listed once.
#[test]
fn corpus_manifest_matches_the_files_on_disk() {
    let _files = CORPUS_FILES.lock().unwrap_or_else(|e| e.into_inner());
    let on_disk = corpus::nib_files_on_disk();
    let listed = corpus::manifest_paths();
    let unlisted: Vec<_> = on_disk.difference(&listed).collect();
    let missing: Vec<_> = listed.difference(&on_disk).collect();
    assert!(unlisted.is_empty(), ".nib files not in manifest.tsv: {unlisted:?}");
    assert!(missing.is_empty(), "manifest rows with no file: {missing:?}");
}

/// The oracle agrees with the corpus about every row: a run row is accepted
/// and finishes, a refusal row is refused with the id the manifest records, and
/// the static-observer rewrite is faithful.  A disagreement here is a corpus
/// defect, never a backend result.
#[test]
fn corpus_agrees_with_the_oracle() {
    let entries = corpus::load();
    let mut errors = vec![];
    for e in &entries {
        match e.kind {
            Kind::Run => match ledger::prepare(e) {
                Err(m) => errors.push(format!("{}: {m}", e.id)),
                Ok(p) => {
                    if let Err(m) = ledger::rewrite_is_faithful(e, &p) {
                        errors.push(format!("{}: {m}", e.id));
                    }
                    // A run row must not use what v1 refuses.
                    if e.src.contains(" while ") || e.src.contains('*') && !e.src.contains("//") {
                        errors.push(format!("{}: a run row uses `while` or `*`", e.id));
                    }
                }
            },
            Kind::Refuse => {
                let want = e.expect_refusal.clone().unwrap_or_default();
                match nib_semantics::check(&e.src) {
                    Ok(_) => errors.push(format!("{}: oracle accepts a refusal row", e.id)),
                    Err(r) if r.id_str() != want => {
                        errors.push(format!("{}: oracle gives {}, manifest says {want}", e.id, r.id_str()))
                    }
                    Err(_) => {}
                }
            }
        }
    }
    assert!(errors.is_empty(), "{} corpus row(s) disagree with the oracle:\n{}", errors.len(), errors.join("\n"));
}

/// The `corpus/edge/*.nib` mirror is byte-identical to the generator.
#[test]
fn edge_corpus_files_are_current() {
    let _files = CORPUS_FILES.lock().unwrap_or_else(|e| e.into_inner());
    let dir = corpus::data_dir();
    let mut stale = vec![];
    let want = edge_files();
    for (path, text) in &want {
        match std::fs::read_to_string(dir.join(path)) {
            Ok(on_disk) if on_disk == *text => {}
            _ => stale.push(path.clone()),
        }
    }
    let on_disk: Vec<String> = std::fs::read_dir(dir.join("corpus/edge"))
        .map(|d| d.flatten().map(|e| format!("corpus/edge/{}", e.file_name().to_string_lossy())).collect())
        .unwrap_or_default();
    for p in &on_disk {
        if !want.iter().any(|(w, _)| w == p) {
            stale.push(format!("{p} (no longer generated)"));
        }
    }
    assert!(stale.is_empty(), "edge corpus out of date, run NIB_CONFORMANCE=gen: {stale:?}");
}

// ---------------------------------------------------------------------------
// The comparison rule
// ---------------------------------------------------------------------------

#[cfg(test)]
mod diff_rule {
    use super::diff;
    use serde_json::json;

    fn ledger(class: &str) -> serde_json::Value {
        json!({"programs": {"p": {"expect": 1, "cells": {"llvm": {"class": class}, "vm": {"class": "pass"}}}}})
    }

    #[test]
    fn a_cell_that_ran_must_match_in_both_directions() {
        let (problems, skips) = diff(&ledger("pass"), &ledger("wrong-result"));
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("REGRESSED"));
        let (problems, _) = diff(&ledger("wrong-result"), &ledger("pass"));
        assert!(problems[0].contains("IMPROVED"));
        assert!(skips.is_empty());
        assert!(diff(&ledger("pass"), &ledger("pass")).0.is_empty());
    }

    #[test]
    fn a_cell_whose_tool_is_missing_is_skipped_not_failed() {
        let (problems, skips) = diff(&ledger("pass"), &ledger("not-run (tool missing: clang)"));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(skips, vec!["SKIP p [llvm]: not-run (tool missing: clang)".to_string()]);
    }

    #[test]
    fn a_row_or_column_on_one_side_only_is_a_difference() {
        let mut new = ledger("pass");
        new["programs"]["p"]["cells"]["beam"] = json!({"class": "pass"});
        let (problems, _) = diff(&ledger("pass"), &new);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("(absent) -> pass"));
        let mut gone = ledger("pass");
        gone["programs"]["p"]["cells"].as_object_mut().unwrap().remove("vm");
        let (problems, _) = diff(&ledger("pass"), &gone);
        assert!(problems[0].contains("pass -> (absent)"), "{problems:?}");
        let mut other = ledger("pass");
        other["programs"]["q"] = other["programs"]["p"].clone();
        assert!(diff(&ledger("pass"), &other).0[0].contains("new program"));
        assert!(diff(&other, &ledger("pass")).0[0].contains("no longer in the corpus"));
    }

    #[test]
    fn metadata_changes_are_differences() {
        let mut new = ledger("pass");
        new["programs"]["p"]["family"] = json!("loops");
        new["programs"]["p"]["origin"] = json!("elsewhere");
        let (problems, _) = diff(&ledger("pass"), &new);
        assert_eq!(problems.len(), 2, "{problems:?}");
    }

    #[test]
    fn regressions_are_good_to_bad_or_a_changed_failure() {
        use super::regressions;
        assert_eq!(regressions(&ledger("pass"), &ledger("wrong-result")).len(), 1);
        assert_eq!(regressions(&ledger("crash"), &ledger("wrong-result")).len(), 1);
        assert!(regressions(&ledger("wrong-result"), &ledger("pass")).is_empty());
        assert!(regressions(&ledger("pass"), &ledger("not-run (tool missing: clang)")).is_empty());
    }

    #[test]
    fn losing_evidence_is_a_regression_even_while_passing() {
        use super::regressions;
        assert_eq!(regressions(&ledger("pass"), &ledger("pass-8bit")).len(), 1);
        assert!(regressions(&ledger("pass-8bit"), &ledger("pass")).is_empty());
        assert_eq!(regressions(&ledger("pass-8bit"), &ledger("crash")).len(), 1);
        assert_eq!(regressions(&ledger("refused-ok"), &ledger("refused-wrong-reason")).len(), 1);
    }

    #[test]
    fn require_tools_names_are_validated() {
        use super::parse_required;
        assert!(parse_required("jvm,clr").unwrap().contains(&"jvm".to_string()));
        assert!(parse_required("all").unwrap().contains(&"llvm".to_string()));
        assert!(parse_required("").unwrap().contains(&"wasm".to_string()));
        assert!(parse_required("jvm, nope").unwrap_err().contains("nope"));
    }

    #[test]
    fn a_required_column_must_have_run() {
        use super::{required_columns_not_run, Cell, Class, Cells};
        use std::collections::BTreeMap;
        let cell = |c| Cell { class: c, detail: String::new(), issues: vec![], diagnostic: String::new() };
        let mut cells: Cells = BTreeMap::new();
        cells.entry("p".into()).or_default().insert("llvm".into(), cell(Class::NotRun("clang".into())));
        cells.entry("p".into()).or_default().insert("vm".into(), cell(Class::Pass));
        assert!(required_columns_not_run(&cells, &["vm".to_string()]).is_empty());
        let out = required_columns_not_run(&cells, &["vm".to_string(), "llvm".to_string()]);
        assert_eq!(out.len(), 1);
        assert!(out[0].contains("llvm") && out[0].contains("clang"));
    }

    #[test]
    fn skipping_one_cell_does_not_excuse_the_others() {
        let mut new = ledger("not-run (tool missing: clang)");
        new["programs"]["p"]["cells"]["vm"] = json!({"class": "wrong-result"});
        let (problems, skips) = diff(&ledger("pass"), &new);
        assert_eq!(problems.len(), 1);
        assert_eq!(skips.len(), 1);
    }
}
