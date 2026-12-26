//! # `brainfuck-conformance`: is Brainfuck's end-to-end claim true?
//!
//! Spec BF08, issue #23329 (G1).  Every corpus case is compiled once by the
//! front end and run on all eight engines; stdout bytes, exit status and trap
//! kind are compared exactly, and the result must equal the committed ledger.
//!
//! ```text
//! cargo test -p lang-aot --test brainfuck_conformance -- --nocapture            # check
//! BRAINFUCK_CONFORMANCE=gen cargo test -p lang-aot --test brainfuck_conformance # record
//! ```
//!
//! The ratchet works both ways: a new failure fails, and so does a fix that is
//! not recorded.  Nothing here changes an engine.

mod brainfuck_conformance {
    pub mod corpus;
    pub mod ledger;
    pub mod observe;
    pub mod reference;
    pub mod runners;
}

use brainfuck_conformance::corpus::{self, Case, Expect};
use brainfuck_conformance::ledger::{self, Cell, Cells, Class};
use brainfuck_conformance::observe::{differences, Ending, Exit, Observed};
use brainfuck_conformance::reference::{self, Fault};
use brainfuck_conformance::runners::{self, Engine};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const LEDGER: &str = "ledger.json";
/// The column of a `refused` case: every engine shares the front end.
const FRONTEND: &str = "frontend";

fn frontend(source: &str) -> Result<interpreter_ir::IIRModule, Observed> {
    lang_aot::compile_source_to_iir(lang_aot::Language::Brainfuck, source, "main").map_err(|e| {
        let (reason, at) = refusal(&e.to_string());
        Observed::failed(Ending::Refused { reason, at })
    })
}

/// The reason and position in a front-end error, `"… Parse error at L:C: …"`.
///
/// The front end reports only text.  Just the messages known to mean one of
/// BF08 §3's reasons get its name; anything else is `other` and keeps its
/// message, so a new kind of refusal cannot pass as a bracket error.
///
/// | Parser message                              | Reason              |
/// |---------------------------------------------|---------------------|
/// | `input nests deeper than …`                 | `nesting-limit`     |
/// | `Unexpected token: "]"` (a stray `]`)       | `unmatched-bracket` |
/// | `Expected … or LOOP_END, got ""` (no `]`)   | `unmatched-bracket` |
fn refusal(text: &str) -> (String, Option<(u32, u32)>) {
    let parsed = text.split_once("Parse error at ").and_then(|(_, rest)| {
        let mut parts = rest.splitn(3, ':');
        let line: u32 = parts.next()?.parse().ok()?;
        let column: u32 = parts.next()?.parse().ok()?;
        Some(((line, column), parts.next()?.trim()))
    });
    match parsed {
        // The position of the nesting limit is not meaningful (§1.1).
        Some((_, m)) if m.starts_with("input nests deeper") => ("nesting-limit".into(), None),
        Some((at, m))
            if m == r#"Unexpected token: "]""#
                || (m.starts_with("Expected ") && m.ends_with(r#"or LOOP_END, got """#)) =>
        {
            ("unmatched-bracket".into(), Some(at))
        }
        Some((at, m)) => (format!("other: {m}"), Some(at)),
        None => (format!("other: {text}"), None),
    }
}

/// One engine's observation of one case, or why it could not be made.
fn observe(case: &Case, engine: Engine) -> Result<Observed, &'static str> {
    if let Some(tool) = runners::tool_missing(engine) {
        return Err(tool);
    }
    Ok(match frontend(&case.source) {
        Ok(module) => runners::run(engine, module, &case.stdin),
        Err(o) => o,
    })
}

fn evaluate(cases: &[Case]) -> Cells {
    let mut jobs: Vec<(&Case, Option<Engine>)> = Vec::new();
    for c in cases {
        match c.expect {
            Expect::Refused { .. } => jobs.push((c, None)),
            _ => jobs.extend(Engine::ALL.iter().map(|e| (c, Some(*e)))),
        }
    }
    let next = AtomicUsize::new(0);
    let done: Mutex<Cells> = Mutex::default();
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 6);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some(&(case, engine)) = jobs.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let (column, cell) = match engine {
                        None => {
                            let o = match frontend(&case.source) {
                                Ok(_) => Observed::failed(Ending::Returned),
                                Err(o) => o,
                            };
                            (FRONTEND, ledger::judge(FRONTEND, case, &o, false))
                        }
                        Some(e) => (
                            e.name(),
                            match observe(case, e) {
                                Ok(o) => ledger::judge(e.name(), case, &o, e.has_process()),
                                Err(tool) => Cell {
                                    class: Class::NotRun(tool.to_string()),
                                    issues: vec![],
                                    observed: None,
                                    matches: None,
                                },
                            },
                        ),
                    };
                    done.lock().expect("cells").entry(case.id.clone()).or_default().insert(column, cell);
                }
            });
        }
    });
    done.into_inner().expect("cells")
}

/// The always-required engines plus those `extra` names.  An unknown name is
/// an error: a typo must not silently require nothing.
fn parse_required(extra: &str) -> Result<Vec<&'static str>, String> {
    let mut cols = vec!["vm", "jit", "wasm"];
    if runners::LEDGER_HOST {
        cols.push("native");
    }
    for name in extra.split(',').map(str::trim).filter(|c| !c.is_empty()) {
        if name == "all" {
            cols.extend(Engine::ALL.iter().map(|e| e.name()));
        } else {
            let e = Engine::ALL.iter().find(|e| e.name() == name).ok_or_else(|| format!("unknown engine {name:?}"))?;
            cols.push(e.name());
        }
    }
    // Off the ledger's host no artifact column can run, so none is required.
    cols.retain(|c| runners::LEDGER_HOST || ["vm", "jit", "wasm"].contains(c));
    cols.sort_unstable();
    cols.dedup();
    Ok(cols)
}

fn required_not_run(cells: &Cells, required: &[&str]) -> Vec<String> {
    cells
        .iter()
        .flat_map(|(id, cols)| cols.iter().map(move |(col, c)| (id, col, c)))
        .filter(|(_, col, c)| required.contains(col) && matches!(c.class, Class::NotRun(_)))
        .map(|(id, col, c)| format!("{id} [{col}]: {}", c.class.name()))
        .collect()
}

/// The ratchet: the one test that runs every cell.
#[test]
fn brainfuck_conformance_ratchet() {
    let cases = corpus::load();
    let cells = evaluate(&cases);
    println!("{}", ledger::summary(&cells));

    let extra = std::env::var("BRAINFUCK_CONFORMANCE_REQUIRE_TOOLS").unwrap_or_default();
    let required = parse_required(&extra).unwrap_or_else(|e| panic!("BRAINFUCK_CONFORMANCE_REQUIRE_TOOLS: {e}"));
    let not_run = required_not_run(&cells, &required);
    assert!(not_run.is_empty(), "required engines did not run:\n{}", not_run.join("\n"));

    let path = corpus::data_dir().join(LEDGER);
    let fresh = ledger::text(&cells);
    if std::env::var("BRAINFUCK_CONFORMANCE").is_ok_and(|v| v == "gen") {
        assert!(
            !cells.values().flat_map(|m| m.values()).any(|c| matches!(c.class, Class::NotRun(_))),
            "gen refuses to record not-run cells: use a host with every toolchain"
        );
        std::fs::write(&path, &fresh).expect("write ledger");
        return;
    }
    let committed = std::fs::read_to_string(&path).expect("ledger.json: record it with BRAINFUCK_CONFORMANCE=gen");
    let parse = |t: &str| serde_json::from_str::<serde_json::Value>(t).expect("ledger is JSON");
    let unfiled = ledger::unfiled(&parse(&committed));
    assert!(unfiled.is_empty(), "file an issue and add an attribution rule for:\n{}", unfiled.join("\n"));
    let (mut problems, skips) = ledger::diff(&parse(&committed), &parse(&fresh));
    for s in &skips {
        println!("{s}");
    }
    if skips.is_empty() && problems.is_empty() && committed != fresh {
        problems.push("the ledger differs from a fresh run only in formatting".to_string());
    }
    assert!(
        problems.is_empty(),
        "\nthe Brainfuck conformance ledger changed. A regression is a bug to fix; a fix must be recorded with \
         BRAINFUCK_CONFORMANCE=gen:\n{}",
        problems.join("\n")
    );
}

// ---------------------------------------------------------------------------
// The corpus is sound
// ---------------------------------------------------------------------------

/// Every expectation equals what BF08 §1, written as code, says.
#[test]
fn corpus_agrees_with_the_reference_interpreter() {
    for case in corpus::load() {
        let o = reference::run(&case.source, &case.stdin, Fault::None);
        assert_eq!(differences(&case.expect, &o, true), Vec::<&str>::new(), "{}: {o:?}", case.id);
    }
}

// ---------------------------------------------------------------------------
// Negative controls (BF08 §6)
// ---------------------------------------------------------------------------

/// The cases a given engine turns red.  The engine is a parameter.
fn red_cases(engine: &dyn Fn(&Case) -> Observed) -> Vec<String> {
    corpus::load()
        .iter()
        .filter(|c| !matches!(c.expect, Expect::Refused { .. }))
        .filter(|c| ledger::judge("control", c, &engine(c), true).class != Class::Pass)
        .map(|c| c.id.clone())
        .collect()
}

fn sabotaged(fault: Fault) -> Vec<String> {
    red_cases(&move |c| reference::run(&c.source, &c.stdin, fault))
}

#[test]
fn control_the_unfaulted_engine_is_all_green() {
    assert_eq!(sabotaged(Fault::None), Vec::<String>::new());
}

#[test]
fn control_a_wrong_wrap_turns_cells_red() {
    let red = sabotaged(Fault::Saturate);
    assert!(red.iter().any(|c| c == "wrap-down") && red.iter().any(|c| c == "wrap-up"), "{red:?}");
}

#[test]
fn control_a_missing_bounds_trap_turns_cells_red() {
    let red = sabotaged(Fault::NoBoundsTrap);
    for id in ["bounds-write-left", "bounds-read-left", "bounds-write-30000-walk"] {
        assert!(red.iter().any(|c| c == id), "{id} stayed green: {red:?}");
    }
}

#[test]
fn control_an_extra_newline_turns_cells_red() {
    let red = sabotaged(Fault::ExtraNewline);
    for id in ["hello-world", "output-newlines-only", "no-output"] {
        assert!(red.iter().any(|c| c == id), "{id} stayed green: {red:?}");
    }
}

#[test]
fn control_utf8_decoded_input_turns_cells_red() {
    let red = sabotaged(Fault::Utf8Input);
    for id in ["input-utf8", "input-invalid-utf8", "echo-all-256"] {
        assert!(red.iter().any(|c| c == id), "{id} stayed green: {red:?}");
    }
}

/// Each observable is load-bearing on its own: change one field of a right
/// answer and the comparator names it.
#[test]
fn control_each_observable_is_compared() {
    let expect = Expect::Returned { stdout: b"A \n".to_vec() };
    let good = Observed { ending: Ending::Returned, stdout: b"A \n".to_vec(), exit: Exit::Code(0), jit_compiled: None };
    assert!(differences(&expect, &good, true).is_empty());
    let trimmed = Observed { stdout: b"A".to_vec(), ..good.clone() };
    assert_eq!(differences(&expect, &trimmed, true), ["stdout"]);
    let status = Observed { exit: Exit::Code(1), ..good.clone() };
    assert_eq!(differences(&expect, &status, true), ["exit"]);

    let trap = Expect::Trapped { stdout: vec![], kind: "Trap.Bounds".into() };
    let kind = |k: &str, exit| Observed { ending: Ending::Trapped(k.into()), stdout: vec![], exit, jit_compiled: None };
    assert!(differences(&trap, &kind("Trap.Bounds", Exit::Signal(6)), true).is_empty());
    assert_eq!(differences(&trap, &kind("Trap.Null", Exit::Code(1)), true), ["trap"]);
    assert_eq!(differences(&trap, &kind("Trap.Bounds", Exit::Code(0)), true), ["exit"]);
}

/// A JIT result from the interpreter is never a pass, and a wrong one that no
/// issue explains stays visible.
#[test]
fn control_interpreted_fallback_is_not_a_pass() {
    let case = corpus::load().into_iter().find(|c| c.id == "echo-one").expect("case");
    let mut o = reference::run(&case.source, &case.stdin, Fault::None);
    o.jit_compiled = Some(false);
    assert_eq!(ledger::judge("jit", &case, &o, false).class, Class::InterpretedFallback);
    o.stdout.push(b'!');
    assert_eq!(ledger::judge("jit", &case, &o, false).class, Class::Unfiled);
}

#[test]
fn the_ratchet_fails_in_both_directions() {
    let ledger = |class: &str| serde_json::json!({"cases": {"c": {"vm": {"class": class}}}});
    assert_eq!(ledger::diff(&ledger("pass"), &ledger("known-divergence")).0.len(), 1);
    assert_eq!(ledger::diff(&ledger("known-divergence"), &ledger("pass")).0.len(), 1);
    assert_eq!(ledger::diff(&ledger("pass"), &serde_json::json!({"cases": {}})).0.len(), 1);
    let (problems, skips) = ledger::diff(&ledger("pass"), &ledger("not-run (tool missing: erl)"));
    assert!(problems.is_empty() && skips.len() == 1);
}

/// Only what an unchecked access can do is #22958.  Any other way of failing
/// to finish on an off-tape case stays visible.
#[test]
fn control_only_a_return_or_a_signal_is_the_unchecked_tape() {
    let case = corpus::load().into_iter().find(|c| c.id == "bounds-write-left").expect("case");
    for (column, run) in [("native", "native-run"), ("llvm", "llvm-run")] {
        let class = |ending| {
            let cell = ledger::judge(column, &case, &Observed::failed(ending), true);
            (cell.class, cell.issues)
        };
        let crash = |stage, what: &str| Ending::Crash { stage, what: what.to_string() };
        let filed = (Class::KnownDivergence, vec!["#22958"]);
        assert_eq!(class(Ending::Returned), filed);
        assert_eq!(class(crash(run, "signal 11")), filed);
        for (stage, what) in [
            (run, "timeout"),
            (run, "spawn: No such file or directory"),
            (run, "unrecognised failure"),
            ("harness", "panic"),
            ("harness", "timeout"),
        ] {
            assert_eq!(class(crash(stage, what)), (Class::Unfiled, vec![]), "{column} {stage}: {what}");
        }
    }
}

#[test]
fn a_ledger_with_an_unfiled_cell_is_rejected() {
    let ledger = |class: Class| serde_json::json!({"cases": {"c": {"vm": {"class": class.name()}}}});
    assert_eq!(ledger::unfiled(&ledger(Class::Unfiled)), ["c [vm]"]);
    assert!(ledger::unfiled(&ledger(Class::KnownDivergence)).is_empty());
}

#[test]
fn front_end_refusals_are_labelled_by_kind() {
    let of = |source: &str| match frontend(source) {
        Err(Observed { ending: Ending::Refused { reason, at }, .. }) => (reason, at),
        other => panic!("{source:?} was not refused: {other:?}"),
    };
    assert_eq!(of("]"), ("unmatched-bracket".into(), Some((1, 1))));
    assert_eq!(of("+["), ("unmatched-bracket".into(), Some((1, 3))));
    assert_eq!(of(&"[".repeat(200)), ("nesting-limit".into(), None));
    let (reason, at) = refusal("x: Parse error at 2:7: parse tree too large: 9 nodes");
    assert_eq!((reason.as_str(), at), ("other: parse tree too large: 9 nodes", Some((2, 7))));
    assert_eq!(refusal("out of cheese"), ("other: out of cheese".into(), None));
}

#[test]
fn required_engine_names_are_validated() {
    assert_eq!(parse_required("jvm, clr").expect("names").contains(&"clr"), runners::LEDGER_HOST);
    assert_eq!(parse_required("all").expect("all").contains(&"llvm"), runners::LEDGER_HOST);
    assert!(parse_required("jmv").is_err());
}
