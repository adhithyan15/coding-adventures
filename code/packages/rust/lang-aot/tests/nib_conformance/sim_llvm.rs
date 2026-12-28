//! # `sim/llvm`: the Nib ledger's LLVM IR on the in-repo machine (LANG110)
//!
//! Each run row's program, and each of its static observers, is compiled to
//! the same text the `llvm` column gives `clang` ([`runners::llvm_text`]) and
//! interpreted by `llvm-ir-machine`.  The row's verdict must be of the class
//! the committed ledger records for real `clang`.  It needs no toolchain, and
//! it is not yet a ledger column.
//!
//! ```text
//!   corpus row ─▶ llvm_text ─┬─▶ clang + run ──▶ ledger `llvm` cell (committed)
//!                            └─▶ llvm-ir-machine ─▶ Sim  ──▶ same class?
//! ```
//!
//! | `Sim` | agrees with the cell |
//! |-------|----------------------|
//! | `Pass` | `pass` |
//! | `WrongResult` | `wrong-result` |
//! | `Refused(stage)` | `compile-error` at that stage |
//! | `Panicked` | `crash` at the frontend |
//! | `Died` | `crash` at `llvm-run` |
//! | `Crash(limit)` | `crash` at `llvm-run` (LANG110 §7.2) |
//! | `LoadRejected` | counted apart: `compile-error` at `llvm-clang`, listed exactly |
//! | `NoVerdict` | counted apart: listed exactly |
//! | `Ub` | none: `clang` compiles it into something that happens to run |
//!
//! A full heap, and only that, is `NoVerdict("no-gc")` (LANG110 SM30). Every
//! other limit is a `Crash`.
//!
//! The ledger records no trap kind for a Nib row, so a death agrees by class
//! and stage alone.

use llvm_ir_machine::{load, Host, Limit, Limits, LoadError, Outcome, UbKind};

use super::corpus::{self, Kind};
use super::runners::{self, FrontendFailure};
use crate::{prepare_all, RESULTS};

/// What the machine saw for one program, or for one row.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Sim {
    /// `main` returned; the low byte, as a process exit status shows it.
    Value(i64),
    /// The row's result and statics equal the oracle's.
    Pass,
    /// It ran, and the result or a static differs.
    WrongResult(String),
    /// The frontend or the emitter refused: the stage as the ledger spells it.
    Refused(&'static str),
    /// The Nib frontend panicked or ran out of time: the compiler's own crash.
    Panicked(String),
    /// The machine's loader rejected the text.
    LoadRejected(String),
    /// `abort` or `llvm.trap`: the process dies, as the real one would.
    Died(String),
    /// Undefined behaviour or an observed poison value.
    Ub(UbKind),
    /// A step, frame or non-heap memory limit: the class is `crash`, and the
    /// string names the limit (§7.2).
    Crash(String),
    /// Not modelled, or a full heap: never agrees with anything. A full heap's
    /// reason is exactly `no-gc` (SM30).
    NoVerdict(String),
}

/// NIB00 has no heap (every variable is static or a parameter), so the oracle
/// `nib-semantics` can never end at a heap limit.
const NIB_ORACLE_ENDS_AT_HEAP_LIMIT: bool = false;

/// The budgets every corpus program runs under.
const LIMITS: Limits = Limits { steps: 50_000_000, memory: 64 << 20, frames: 10_000 };

/// Load `ll` and run `main`.
fn sim_text(ll: &str) -> Sim {
    sim_text_with(ll, LIMITS)
}

/// [`sim_text`] under other budgets, so a test can reach each limit cheaply.
fn sim_text_with(ll: &str, limits: Limits) -> Sim {
    let loaded = match load(ll) {
        Ok(loaded) => loaded,
        Err(e @ LoadError::Rejected { .. }) => return Sim::LoadRejected(e.to_string()),
        Err(e) => return Sim::NoVerdict(e.to_string()),
    };
    let (mut input, mut stdout, mut stderr): (&[u8], Vec<u8>, Vec<u8>) = (b"", Vec::new(), Vec::new());
    let report = loaded.run(
        "main",
        &[],
        Host { stdin: &mut input, stdout: &mut stdout, stderr: &mut stderr },
        limits,
    );
    match report.outcome {
        Outcome::Returned(v) => Sim::Value(i64::from(v as u8)),
        Outcome::Aborted | Outcome::Trapped => Sim::Died(format!("{:?}", report.outcome)),
        Outcome::Ub(kind) => Sim::Ub(kind),
        // No line number: the reason is the machine's lack of a collector,
        // not the instruction that happened to allocate last.
        Outcome::Limit(Limit::Heap) => match crate::sm30::heap_full(NIB_ORACLE_ENDS_AT_HEAP_LIMIT) {
            // `heap_full(false)` is always `Err`, and the constant is `false`
            // because NIB00 has no heap. An agreeing heap ending would also
            // not be `Pass`, which is a whole row's verdict: a corpus that
            // gains a heap needs a variant of its own here.
            Ok(()) => unreachable!("the Nib oracle cannot end at a heap limit: NIB00 has no heap"),
            Err(why) => Sim::NoVerdict(why.to_string()),
        },
        Outcome::Limit(limit) => Sim::Crash(format!("{limit:?}")),
        other => Sim::NoVerdict(format!("{other:?} at line {}", report.line)),
    }
}

fn sim_llvm(src: &str) -> Sim {
    let module = match runners::frontend_limited(src) {
        Ok(m) => m,
        Err(FrontendFailure::Refused(_)) => return Sim::Refused("stage frontend"),
        Err(FrontendFailure::Panicked(why)) => return Sim::Panicked(why),
    };
    match runners::llvm_text(module) {
        Ok(ll) => sim_text(&ll),
        Err(_) => Sim::Refused("stage llvm-emit"),
    }
}

/// Fold a row's runs the way `ledger::eval_run` folds the real column's: the
/// original program first, then each observer (which returns 0 when it agrees
/// with the oracle).  A rejection, undefined behaviour or a missing verdict
/// is never folded away.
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
            hard @ (Sim::LoadRejected(_) | Sim::Ub(_) | Sim::Crash(_) | Sim::NoVerdict(_)) => return hard,
            failed if wrong.is_none() => return failed,
            _ => {}
        }
    }
    wrong.map_or(Sim::Pass, Sim::WrongResult)
}

/// Does the machine's verdict agree with what real `clang` recorded?  By
/// class and stage, never by "both failed".
fn agrees(sim: &Sim, class: &str, detail: &str) -> bool {
    match sim {
        Sim::Pass => class == "pass",
        Sim::WrongResult(_) => class == "wrong-result",
        Sim::Refused(stage) => class == "compile-error" && detail.starts_with(stage),
        Sim::Panicked(_) => class == "crash" && detail.starts_with("stage frontend"),
        Sim::Died(_) | Sim::Crash(_) => class == "crash" && detail.starts_with("stage llvm-run"),
        Sim::Value(_) | Sim::LoadRejected(_) | Sim::Ub(_) | Sim::NoVerdict(_) => false,
    }
}

/// Run rows where `sim/llvm` and the ledger disagree, each with the issue that
/// explains it.  Exact: a row that starts or stops disagreeing fails.
///
/// All four are one back-end defect, #21480: `define void @main`, so the exit
/// status is whatever was in the register. Real `clang` shows a nonzero one;
/// the machine refuses to make one up.
const DISAGREE: &[(&str, &str)] = &[
    ("issue21480-main-void-empty", "#21480"),
    ("issue21480-main-void-static", "#21480"),
    ("spec-n11-results-01", "#21480"),
    ("spec-n11-results-04", "#21480"),
];

/// The rows whose emitted text the machine's loader rejects, each with the
/// back-end defect.  Each must be a row real `clang` also refused to compile:
///
/// * #21476, a `void` call is given a result name;
/// * #21475, an `if` whose arms both return leaves an empty block;
/// * #22212, an `i64` is used where an `i1` is wanted.
const LOAD_REJECTED: &[(&str, &str)] = &[
    ("audit-bool-static-assign", "#21476"),
    ("audit-else-if-chain-all-return", "#21475"),
    ("audit-fn-void-call-stmt", "#21476"),
    ("audit-ifelse-both-return-main", "#21475"),
    ("audit-loop-calls-in-body", "#21476"),
    ("audit-loop-wrapping-counter-spec-ex4", "#21476"),
    ("audit-spec-ex4-wrapping-counter-VERBATIM", "#21476"),
    ("audit-spec-ex5-saturating-VERBATIM", "#21476"),
    ("audit-spec-ex5-saturating-result", "#21476"),
    ("audit-static-callee-modifies-caller-local-same-name", "#21476"),
    ("audit-static-mutation-across-calls", "#21476"),
    ("audit-void-call-in-loop-no-static", "#21476"),
    ("audit-void-call-no-static", "#21476"),
    ("audit-void-call-sidefx-static", "#21476"),
    ("audit-void-call-with-param", "#21476"),
    ("issue21475-ifelse-both-return", "#21475"),
    ("issue21475-ifelse-both-return-low", "#21475"),
    ("issue21475-ifelse-nested-return", "#21475"),
    ("issue21476-void-call-static", "#21476"),
    ("issue21476-void-call-stmt", "#21476"),
    ("issue21478-bool-static-set", "#21476"),
    ("spec-example-3-counting-loop-01", "#21476"),
    ("spec-example-4-wrapping-counter-01", "#21476"),
    ("spec-example-5-saturating-accumulator-01", "#21476"),
    ("spec-example-ex3-counting-loop", "#21476"),
    ("spec-example-ex4-wrapping-counter", "#21476"),
    ("spec-example-ex5-saturating-accumulator", "#21476"),
    ("spec-n10-functions-01", "#21476"),
    ("spec-n10-functions-04", "#21475"),
    ("spec-n5-comparisons-and-logic-01", "#22212"),
    ("spec-n5-comparisons-and-logic-02", "#22212"),
    ("spec-n6-precedence-08", "#22212"),
    ("spec-n7-globals-visible-everywhere-and-calls-before-declaration-01", "#21476"),
    ("spec-n9-statics-and-consts-03", "#21476"),
];

/// The rows the machine gives no verdict on.  Never counted as agreement.
const UNMODELLED: &[&str] = &[];

/// Run rows where `sim/llvm` agrees with the ledger by class, and how many of
/// those are passes.  Changes only with the corpus or the ledger.
const AGREE_AND_PASS: (usize, usize) = (392, 369);

#[test]
fn sim_llvm_reaches_the_recorded_llvm_verdict_on_every_run_row() {
    let entries = corpus::load();
    let prepared = prepare_all(&entries);
    let committed: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(corpus::data_dir().join(RESULTS)).expect("ledger"),
    )
    .expect("ledger json");
    let (mut agree, mut passes) = (0usize, 0usize);
    let (mut disagree, mut rejected, mut unmodelled) = (Vec::new(), Vec::new(), Vec::new());
    for e in entries.iter().filter(|e| e.kind == Kind::Run) {
        let p = &prepared[&e.id];
        let want = if p.main_void { 0 } else { i64::from(p.r) };
        let sim = sim_row(want, sim_llvm(&e.src), p.observers.iter().map(|o| sim_llvm(o)));
        let cell = &committed["programs"][e.id.as_str()]["cells"]["llvm"];
        let class = cell["class"].as_str().unwrap_or("absent");
        let detail = cell["detail"].as_str().unwrap_or("");
        match sim {
            Sim::LoadRejected(_) if class == "compile-error" && detail.starts_with("stage llvm-clang") => {
                rejected.push(e.id.clone());
            }
            Sim::NoVerdict(why) => unmodelled.push((e.id.clone(), why, class.to_string())),
            sim if agrees(&sim, class, detail) => {
                agree += 1;
                passes += usize::from(sim == Sim::Pass);
            }
            sim => disagree.push((e.id.clone(), format!("ledger {class} ({detail}), sim {sim:?}"))),
        }
    }
    eprintln!(
        "sim/llvm (nib): {agree} rows agree with the ledger by class ({passes} pass), {} load-rejected, \
         {} unmodelled, {} disagree",
        rejected.len(),
        unmodelled.len(),
        disagree.len()
    );
    disagree.sort();
    let ids: Vec<&str> = disagree.iter().map(|(id, _)| id.as_str()).collect();
    let listed: Vec<&str> = DISAGREE.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, listed, "{disagree:#?}");
    rejected.sort();
    let listed: Vec<&str> = LOAD_REJECTED.iter().map(|(id, _)| *id).collect();
    assert_eq!(rejected, listed);
    // The issue beside each row is the one the ledger gives it.
    for (id, issue) in LOAD_REJECTED.iter().chain(DISAGREE) {
        let issues = committed["programs"][id]["cells"]["llvm"]["issues"].as_array();
        assert!(issues.is_some_and(|i| i.iter().any(|i| i == issue)), "{id}: {issue} is not in the ledger");
    }
    unmodelled.sort();
    let ids: Vec<&str> = unmodelled.iter().map(|(id, _, _)| id.as_str()).collect();
    assert_eq!(ids, UNMODELLED, "{unmodelled:#?}");
    // Exact counts: a row that stops being run or compared must be noticed.
    assert_eq!((agree, passes), AGREE_AND_PASS);
}

/// Negative controls for the comparison itself.
#[test]
fn sim_llvm_agreement_is_by_class() {
    let why = String::new;
    let classes = ["pass", "wrong-result", "compile-error", "crash"];
    let only = |sim: Sim, class: &str, stage: &str| {
        for c in classes {
            assert_eq!(agrees(&sim, c, stage), c == class, "{sim:?} vs {c}");
        }
    };
    only(Sim::Pass, "pass", "");
    only(Sim::WrongResult(why()), "wrong-result", "");
    only(Sim::Refused("stage frontend"), "compile-error", "stage frontend: x");
    only(Sim::Died(why()), "crash", "stage llvm-run: x");
    only(Sim::Panicked(why()), "crash", "stage frontend: x");
    assert!(!agrees(&Sim::Died(why()), "crash", "stage frontend: x"));
    assert!(!agrees(&Sim::Refused("stage llvm-emit"), "compile-error", "stage llvm-clang: x"));
    only(Sim::Crash(why()), "crash", "stage llvm-run: x");
    // A crash at a limit is never folded into an observer's wrong result.
    let crash = Sim::Crash(why());
    assert_eq!(sim_row(1, Sim::Value(2), [crash.clone()]), crash);
    // Undefined behaviour, a rejection and a missing verdict agree with no
    // cell, and no observer folds them away.
    for never in [Sim::Ub(UbKind::NoExitStatus), Sim::LoadRejected(why()), Sim::NoVerdict(why())] {
        only(never.clone(), "", "");
        assert_eq!(sim_row(1, never.clone(), []), never);
        assert_eq!(sim_row(1, Sim::Value(2), [never.clone()]), never);
    }
    assert_eq!(sim_row(1, Sim::Value(1), [Sim::Value(0)]), Sim::Pass);
    assert!(matches!(sim_row(1, Sim::Value(1), [Sim::Value(3)]), Sim::WrongResult(_)));
    assert!(matches!(sim_row(1, Sim::Value(2), []), Sim::WrongResult(_)));
    // Through the real loader and interpreter: a program that traps dies, and
    // one that divides by zero is undefined behaviour.
    let main = |body: &str| {
        let triple = crate::sm03a::PINNED_TRIPLE;
        format!("target triple = \"{triple}\"\ndeclare void @abort() noreturn\ndefine i64 @main() {{\n{body}\n}}\n")
    };
    assert!(matches!(sim_text(&main("  call void @abort()\n  unreachable")), Sim::Died(_)));
    assert_eq!(sim_text(&main("  %q = sdiv i64 1, 0\n  ret i64 %q")), Sim::Ub(UbKind::DivideByZero));
    assert_eq!(sim_text(&main("  ret i64 258")), Sim::Value(2));
}

/// SM30: a program that fills the heap gets the reason `no-gc` and agrees
/// with no ledger cell, not even a `crash` one.
#[test]
fn a_full_heap_on_sim_llvm_is_unmodelled_no_gc() {
    let triple = crate::sm03a::PINNED_TRIPLE;
    // One request past the 64 MiB ceiling `sim_text` gives a run.
    let ll = format!(
        "target triple = \"{triple}\"\ndeclare i64 @__twig_gc_alloc(i64)\ndefine i64 @main() {{\n  \
         %p = call i64 @__twig_gc_alloc(i64 134217728)\n  ret i64 0\n}}\n"
    );
    let sim = sim_text(&ll);
    assert_eq!(sim, Sim::NoVerdict("no-gc".to_string()));
    for class in ["pass", "wrong-result", "compile-error", "crash"] {
        assert!(!agrees(&sim, class, "stage llvm-run: x"), "{class}");
    }
}

/// SM30, the other half: every other limit is a `crash`, never `no-gc`.
#[test]
fn any_other_limit_on_sim_llvm_is_a_crash() {
    let triple = crate::sm03a::PINNED_TRIPLE;
    let main = |top: &str, body: &str| {
        format!("target triple = \"{triple}\"\n{top}\ndefine i64 @main() {{\n{body}\n}}\n")
    };
    let crash = |limit: &str| Sim::Crash(limit.to_string());
    // Under the corpus budgets: `alloca` in a loop fills the 64 MiB ceiling.
    let leak = main("", "  br label %l\nl:\n  %p = alloca [1048576 x i8]\n  br label %l");
    assert_eq!(sim_text(&leak), crash("Memory"));
    // A frame (2000 registers) and a global, each past a 32 KiB ceiling.
    let small = Limits { memory: 32 << 10, ..LIMITS };
    let values: String = (0..2000).map(|i| format!("  %v{i} = add i64 1, 1\n")).collect();
    assert_eq!(sim_text_with(&main("", &format!("{values}  ret i64 0")), small), crash("Memory"));
    let bytes = "a".repeat(20_000);
    let global = main(&format!("@g = internal global [20000 x i8] c\"{bytes}\""), "  ret i64 0");
    assert_eq!(sim_text_with(&global, small), crash("Memory"));
    // Controls: the other two limits are not the heap either.
    let spin = main("", "  br label %l\nl:\n  br label %l");
    assert_eq!(sim_text_with(&spin, Limits { steps: 1_000, ..LIMITS }), crash("Steps"));
    let deep = main("define void @f() {\n  call void @f()\n  ret void\n}", "  call void @f()\n  ret i64 0");
    assert_eq!(sim_text(&deep), crash("Frames"));
}

/// SM03a: the text the `llvm` column and `sim/llvm` share names the pinned
/// triple, whatever this host is.
#[test]
fn the_llvm_column_compiles_for_the_pinned_triple() {
    let module = runners::frontend_limited("fn main() -> u8 { return 1; }").expect("accepts");
    let ll = runners::llvm_text(module).expect("emits");
    assert!(ll.contains("target triple = \"x86_64-unknown-linux-gnu\"\n"), "{ll}");
}
