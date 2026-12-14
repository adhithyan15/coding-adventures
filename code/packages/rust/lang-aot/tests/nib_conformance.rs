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
//! No cell is skipped, ignored or quarantined.  A backend whose toolchain is
//! missing is recorded as `not-run (tool missing: X)`, which differs from the
//! committed class and therefore fails `check`.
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
fn evaluate(entries: &[Entry], prepared: &BTreeMap<String, Prepared>) -> Cells {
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
                ledger::attribute(entry, &col, &mut cell);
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
fn diff(old: &serde_json::Value, new: &serde_json::Value) -> Vec<String> {
    let mut out = vec![];
    let empty = serde_json::Map::new();
    let op = old["programs"].as_object().unwrap_or(&empty);
    let np = new["programs"].as_object().unwrap_or(&empty);
    for (id, nrow) in np {
        match op.get(id) {
            None => out.push(format!("{id}: new program, not in the committed ledger")),
            Some(orow) => {
                if orow["expect"] != nrow["expect"] {
                    out.push(format!("{id}: the oracle's expected value changed: {} -> {}", orow["expect"], nrow["expect"]));
                }
                let oc = orow["cells"].as_object().unwrap_or(&empty);
                let nc = nrow["cells"].as_object().unwrap_or(&empty);
                for (col, ncell) in nc {
                    let ocell = oc.get(col);
                    if ocell != Some(ncell) {
                        let was = ocell.map_or("(absent)".to_string(), |c| c["class"].as_str().unwrap_or("?").to_string());
                        let now = ncell["class"].as_str().unwrap_or("?");
                        let verdict = match (was.as_str(), now) {
                            (w, "pass" | "refused-ok") if w != now => "IMPROVED, record it with gen",
                            ("pass" | "refused-ok", _) => "REGRESSED",
                            _ => "changed",
                        };
                        out.push(format!("{id} [{col}]: {was} -> {now} ({verdict}); now {ncell}"));
                    }
                }
            }
        }
    }
    for id in op.keys() {
        if !np.contains_key(id) {
            out.push(format!("{id}: in the committed ledger but no longer in the corpus"));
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
    }
    let prepared = prepare_all(&entries);
    let cells = evaluate(&entries, &prepared);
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

    let dir = corpus::data_dir();
    if gen_mode() {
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

    let committed = std::fs::read_to_string(dir.join(RESULTS))
        .unwrap_or_else(|_| panic!("{RESULTS} is missing: run with NIB_CONFORMANCE=gen"));
    let old: serde_json::Value = serde_json::from_str(&committed).expect("committed ledger is JSON");
    let mut problems = diff(&old, &ledger);
    if problems.is_empty() && committed != results_text {
        problems.push("the ledger differs from the committed text only in formatting".to_string());
    }
    let committed_features = std::fs::read_to_string(dir.join(FEATURES)).unwrap_or_default();
    if problems.is_empty() && committed_features != features_text {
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
