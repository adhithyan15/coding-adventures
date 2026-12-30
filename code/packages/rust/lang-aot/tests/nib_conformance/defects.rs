//! # Which known defect explains a failing cell
//!
//! The ratchet ledger must carry an issue number on **every failing cell**.
//! A failing cell is attributed here, by rule, to the issues of epic #21471, or
//! reported as `NEW` when no rule explains it (and the harness's report lists
//! every `NEW` cell, with its reproducer, to be filed).
//!
//! A rule says: *on these backends, a cell of this class, for a program with
//! one of these features, is explained by this issue*.  The features are
//! small tags in the corpus manifest (`paren-var`, `shift`, `void-call`, ...)
//! that a reproducer program has because it contains that shape.  The rules
//! were written from the hostile audit's report and then **checked against the
//! executed results**: a rule that explained nothing, or a failure no rule
//! explained, was investigated by running the minimal reproducer, and the
//! investigation is recorded next to the rule.
//!
//! A cell matched by two rules lists both issues (`#21472+#21477`).  That is
//! honest where a program really exercises two defects; the minimal reproducer
//! of each defect carries only its own tag, so each issue still has a row that
//! isolates it.

use super::corpus::Entry;
use super::ledger::Class;

/// Backend names as the ledger spells them.
const ANY: &[&str] = &[];

struct Rule {
    issue: u32,
    /// Backends the defect appears on (`ANY` = all).
    backends: &'static [&'static str],
    classes: &'static [Class],
    /// The program needs at least one of these features (`&[]` = any program).
    features: &'static [&'static str],
    /// If set, the cell's detail must contain this text (a stage name).
    detail: Option<&'static str>,
}

use Class::{CompileError, Crash, Interpreted, PartialJit, WrongResult};

const RULES: &[Rule] = &[
    // #21472: a parenthesised expression keeps only its first variable.
    Rule { issue: 21472, backends: ANY, classes: &[WrongResult], features: &["paren-var"], detail: None },
    // #21473: bcd arithmetic (+? clamp, + never decimal-adjusts, statics).
    Rule { issue: 21473, backends: ANY, classes: &[WrongResult], features: &["bcd-arith"], detail: None },
    // #21474: a `for` variable clobbers an outer variable of the same name.
    Rule { issue: 21474, backends: ANY, classes: &[WrongResult], features: &["for-var-shadow"], detail: None },
    // #21475: if/else with `return` in both branches is invalid code.
    Rule { issue: 21475, backends: &["llvm", "jvm", "clr", "beam"], classes: &[CompileError, Crash], features: &["else-branch"], detail: None },
    // #21476: a void function called as a statement is invalid code.
    Rule { issue: 21476, backends: &["llvm", "wasm", "clr"], classes: &[CompileError, Crash], features: &["void-call"], detail: None },
    // #21480: void `main` gives garbage on native, LLVM, WASM and JVM; no `main` dies at run time.
    Rule { issue: 21480, backends: &["native", "llvm", "wasm", "jvm"], classes: &[WrongResult, Crash, CompileError], features: &["void-main"], detail: None },
    // #21482: a JIT cell that ran in the interpreter is not evidence of compiled code.
    Rule { issue: 21482, backends: &["jit"], classes: &[Interpreted, PartialJit], features: &[], detail: None },
];

/// A defect found by this harness, pinned to one program.
struct Found {
    issue: u32,
    program: &'static str,
    backends: &'static [&'static str],
    classes: &'static [Class],
    detail: Option<&'static str>,
}

const FOUND: &[Found] = &[
    // #21502: u8 subtraction is not wrapped to 8 bits (visible once `r` is read at full width).
    Found { issue: 21502, program: "spec-n6-evaluation-order-01", backends: ANY, classes: &[WrongResult], detail: None },
    // #21503: `x == 15 + 1` with x: u4 (literal sibling arithmetic is not wrapped).
    Found { issue: 21503, program: "spec-accepted-programs-table-04", backends: ANY, classes: &[WrongResult], detail: None },
    // #21504: `~0` literal typed wrongly in a comparison.
    Found { issue: 21504, program: "spec-accepted-programs-table-06", backends: ANY, classes: &[WrongResult], detail: None },
    // #21506: CLR rejects a statement after `return`.
    Found { issue: 21506, program: "spec-accepted-programs-table-11", backends: &["clr"], classes: &[CompileError], detail: None },
    // #21507: the frontend's nesting limit (200) is below the guaranteed minimum.
    Found { issue: 21507, program: "spec-guaranteed-minimums-are-accepted-04", backends: ANY, classes: &[CompileError], detail: Some("frontend") },
    Found { issue: 21507, program: "spec-guaranteed-minimums-are-accepted-07", backends: ANY, classes: &[CompileError], detail: Some("frontend") },
    // -06 was hidden behind #21479 (it uses `true`) until bool literals lowered.
    Found { issue: 21507, program: "spec-guaranteed-minimums-are-accepted-06", backends: ANY, classes: &[CompileError], detail: Some("frontend") },
    // #22212: `==` / `!=` on `bool` operands emit i64-typed code on LLVM and WASM.
    // These programs were hidden behind #21479 until bool literals lowered.
    Found { issue: 22212, program: "spec-n5-comparisons-and-logic-01", backends: &["llvm"], classes: &[CompileError], detail: None },
    Found { issue: 22212, program: "spec-n5-comparisons-and-logic-02", backends: &["llvm"], classes: &[CompileError], detail: None },
    Found { issue: 22212, program: "spec-n6-precedence-08", backends: &["llvm", "wasm"], classes: &[CompileError], detail: None },
    // #24369: the rv32 starter ABI has no stack-passed arguments (hard limit
    // of 8 registers; Nib pairs each parameter).  The detail is matched on
    // the error type, not the message tail: the ledger caps details at 90
    // chars, which cuts the argument counts off.
    Found { issue: 24369, program: "audit-fn-7-params", backends: &["rv32"], classes: &[CompileError], detail: Some("RiscvBackendError") },
    Found { issue: 24369, program: "audit-fn-10-params-weighted", backends: &["rv32"], classes: &[CompileError], detail: Some("RiscvBackendError") },
    // #24370: the rv32 runner sizes memory from the image alone, so an image
    // that fits with frames that do not trips the stack guard.  Scoped to the
    // exact observer variants that overflow the 64 KiB reference machine; a
    // new resource exit elsewhere still reports NEW.
    Found { issue: 24370, program: "edge-bcd-cmp-gt-ge-ne-var", backends: &["rv32"], classes: &[Crash], detail: Some("resource exit with status 2") },
    Found { issue: 24370, program: "edge-bcd-cmp-lt-le-eq-var", backends: &["rv32"], classes: &[Crash], detail: Some("resource exit with status 2") },
    Found { issue: 24370, program: "edge-u4-cmp-gt-ge-ne-var", backends: &["rv32"], classes: &[Crash], detail: Some("resource exit with status 2") },
    Found { issue: 24370, program: "edge-u4-cmp-lt-le-eq-var", backends: &["rv32"], classes: &[Crash], detail: Some("resource exit with status 2") },
    Found { issue: 24370, program: "edge-u8-cmp-gt-ge-ne-lit", backends: &["rv32"], classes: &[Crash], detail: Some("resource exit with status 2") },
    Found { issue: 24370, program: "edge-u8-cmp-gt-ge-ne-var", backends: &["rv32"], classes: &[Crash], detail: Some("resource exit with status 2") },
    Found { issue: 24370, program: "edge-u8-cmp-lt-le-eq-lit", backends: &["rv32"], classes: &[Crash], detail: Some("resource exit with status 2") },
    Found { issue: 24370, program: "edge-u8-cmp-lt-le-eq-var", backends: &["rv32"], classes: &[Crash], detail: Some("resource exit with status 2") },
];

/// The issues that explain a failing run cell, or `["NEW"]`.
pub fn attribute_run(entry: &Entry, backend: &str, class: &Class, detail: &str, diagnostic: &str) -> Vec<String> {
    let mut issues: Vec<String> = RULES
        .iter()
        .filter(|r| r.backends.is_empty() || r.backends.contains(&backend))
        .filter(|r| r.classes.contains(class))
        .filter(|r| r.features.is_empty() || r.features.iter().any(|f| entry.features.contains(*f)))
        .filter(|r| r.detail.is_none_or(|d| detail.contains(d)))
        .map(|r| format!("#{}", r.issue))
        .collect();
    // Defects found by this harness itself (filed after its first run), each
    // pinned to a program, the backends it shows on and the class it shows as.
    let id = entry.id.as_str();
    for f in FOUND {
        if f.program == id
            && (f.backends.is_empty() || f.backends.contains(&backend))
            && f.classes.contains(class)
            && f.detail.is_none_or(|d| detail.contains(d))
        {
            issues.push(format!("#{}", f.issue));
        }
    }
    // #21505: BEAM x-register limit (255 distinct variables in one function,
    // or no scratch register left below x255 when a global-heavy function
    // needs one — same ceiling, hit from the other side).
    if backend == "beam"
        && *class == CompileError
        && (diagnostic.contains("too many distinct variables")
            || diagnostic.contains("scratch register"))
    {
        issues.push("#21505".to_string());
    }
    if issues.is_empty() {
        issues.push("NEW".to_string());
    }
    issues
}

/// The issue that explains a refusal row the frontend got wrong.  The row's
/// catalogue id says which rule the frontend failed to enforce.
pub fn attribute_refusal(row_id: &str, expected_id: &str, class: &Class, src: &str) -> Vec<String> {
    let issue = if row_id == "synthetic-identifier-100k" {
        // E27 permits but does not oblige a refusal: a judgment call, filed as #21509.
        "#21509"
    } else if *class == Crash {
        // A panic anywhere in the frontend: the lexer panics on bad bytes.
        "#21040"
    } else if *class == Class::RefusedWrongReason {
        // Refused, but not for the rule under test.  `true`/`false` in the row
        // is the unsupported-literal defect; anything else (a literal that
        // will not parse, a type error where the rule says "unknown function")
        // is the checker's wrong diagnosis.
        if src.contains("true") || src.contains("false") {
            "#21479"
        } else {
            "#21481"
        }
    } else {
        match expected_id.get(4..7).unwrap_or("") {
            // The type checker's gaps: return types, arity, argument and
            // operand types, names, duplicates, literal ranges, conditions.
            "E01" | "E02" | "E03" | "E04" | "E05" | "E06" | "E07" | "E08" | "E09" | "E10" | "E11" | "E12" | "E13"
            | "E14" | "E19" | "E20" | "E21" | "E22" | "E23" | "E24" => "#21481",
            // Recursion and call depth are tracked apart from #21481.
            "E15" | "E16" => "#21454",
            // `while`, `*`, `/`, static RAM and non-const `for` bounds.
            "E17" | "E18" | "E25" => "#21486",
            // Syntax rows the frontend accepts: break/continue, reserved names, bidi/zero-width comments.
            "E26" => "#21508",
            // E28 (NIB00 0.3.0 N17, 14b) is enforced since #21520: a row of it
            // that stops being refused is a regression with no known issue,
            // so it falls through to `NEW`.
            _ => "NEW",
        }
    };
    vec![issue.to_string()]
}
