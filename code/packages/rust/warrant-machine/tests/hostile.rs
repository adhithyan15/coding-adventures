//! VER04y section 14: the hostile inputs whose diagnostic the discharge owns, one row each.
//!
//! The front end's rows are in `warrant-grammar/tests/machine_hostile.rs`. These are the ones
//! that reach the solver, the certificate checker or a discharge budget. Each row is a whole
//! document (and, for a few, different budgets or a second evaluator) and **one** expected
//! diagnostic code. The run also requires that no detail string uses a forbidden word
//! (VER04y 7.5) and that nothing panics.
//!
//! ```text
//!   document + limits (+ a lying evaluator) --discharge_document--> exactly `want`
//! ```
//!
//! Where the code that exists differs from the one section 14 names, the row says `as built`
//! and VER04y 14.1 records it.
//!
//! The certificate with one flipped literal is its own test below: it goes in through the
//! driver's certificate seam (`discharge_document_handing`), the way the lying evaluator goes
//! in through the witness seam.

mod common;

use common::*;
use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use warrant_machine::DischargeLimits;

struct Row {
    name: &'static str,
    source: String,
    claim: &'static str,
    limits: DischargeLimits,
    /// A second document whose evaluator is asked in place of the right one.
    witness: Option<String>,
    want: &'static str,
    /// Substrings the detail must have.
    needles: &'static [&'static str],
}

fn row(name: &'static str, source: impl Into<String>, want: &'static str) -> Row {
    Row {
        name,
        source: source.into(),
        claim: "acc_two_clock",
        limits: DischargeLimits::default(),
        witness: None,
        want,
        needles: &[],
    }
}

impl Row {
    fn saying(mut self, needles: &'static [&'static str]) -> Row {
        self.needles = needles;
        self
    }
    fn claim(mut self, claim: &'static str) -> Row {
        self.claim = claim;
        self
    }
    fn limits(mut self, f: impl FnOnce(&mut DischargeLimits)) -> Row {
        f(&mut self.limits);
        self
    }
    fn witness(mut self, source: String) -> Row {
        self.witness = Some(source);
        self
    }

    fn failure(&self) -> Option<String> {
        let got = catch_unwind(AssertUnwindSafe(|| match &self.witness {
            Some(w) => Err(with_witness(&self.source, w)),
            None => run_with(&self.source, self.claim, &self.limits),
        }));
        let d = match got {
            Err(_) => return Some(format!("{}: PANIC", self.name)),
            Ok(Ok(_)) => return Some(format!("{}: want {}, got ok", self.name, self.want)),
            Ok(Err(d)) => d,
        };
        let text = d.to_string();
        let said = self.needles.iter().all(|n| d.detail.contains(n));
        let clean = hw_proof::labels::forbidden_word_in(&text).is_none();
        (d.code != self.want || !said || !clean).then(|| {
            format!(
                "{}: want {} {:?}, got {text}",
                self.name, self.want, self.needles
            )
        })
    }
}

fn run_rows(rows: Vec<Row>) {
    let failures: Vec<String> = rows.iter().filter_map(Row::failure).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The two-clock claim with invariant `body` on the implementation machine.
fn with_inv(body: &str) -> String {
    let src = edit(
        TWO_CLOCK,
        "  machine AccCarry2:",
        &format!("  model keeps(s: Acc2State) -> Bool = {body}\n\n  machine AccCarry2:"),
    );
    edit(
        &src,
        "    out acc2_out\n",
        "    out acc2_out\n    inv keeps\n",
    )
}

const HIGH_T_CARRY: &str = "zext<3>(s.hib) + (if s.c2 then bits<3>(1) else bits<3>(0)))";

/// A claim of `steps` clocks between a machine and itself, whose `step` model is `step`;
/// `extra` declares the models `step` calls.
fn self_refines(step: &str, extra: &str, steps: u32) -> String {
    let mut models = String::new();
    let mut rows = String::new();
    for k in 1..=steps {
        let ins: Vec<String> = (1..=k).map(|j| format!("i{j}: E")).collect();
        let ins = ins.join(", ");
        let last = k == steps;
        models.push_str(&format!("  model ext{k}({ins}) -> E = i{k}\n"));
        models.push_str(&format!("  model done{k}(a: C, {ins}) -> Bool = {last}\n"));
        rows.push_str(&format!("    ext {k} ext{k}\n    done {k} done{k}\n"));
    }
    format!(
        "warrant p v1 profile machine\n  record C(n: Bits<16>)\n  record E(m: Bits<16>)\n{extra}  model step(s: C, e: E) -> C = {step}\n  model init(s: C) -> Bool = s.n == bits<16>(0)\n  machine A:\n    state C\n    inputs E\n    init init\n    step step\n  machine B:\n    state C\n    inputs E\n    init init\n    step step\n  model wire(s: C) -> C = C(s.n)\n{models}  refines c:\n    impl A\n    spec B\n    abs wire\n    steps {steps}\n{rows}"
    )
}

/// A claim of `steps` clocks in which every clock count is selected by some input (`k` is
/// chosen by the first input, `k = steps` otherwise): `k` clocks of an adder against one step of
/// adding the sum of the `k` inputs.
fn summing(steps: u32) -> String {
    let mut models = String::new();
    let mut rows = String::new();
    for k in 1..=steps {
        let ins: Vec<String> = (1..=k).map(|j| format!("i{j}: E")).collect();
        let ins = ins.join(", ");
        let sum: Vec<String> = (1..=k).map(|j| format!("i{j}.m")).collect();
        let done = if k == steps {
            "true".to_string()
        } else {
            format!("i1.m == bits<16>({k})")
        };
        models.push_str(&format!(
            "  model ext{k}({ins}) -> E = E({})\n",
            sum.join(" + ")
        ));
        models.push_str(&format!("  model done{k}(a: C, {ins}) -> Bool = {done}\n"));
        rows.push_str(&format!("    ext {k} ext{k}\n    done {k} done{k}\n"));
    }
    format!(
        "warrant p v1 profile machine\n  record C(n: Bits<16>)\n  record E(m: Bits<16>)\n  model step(s: C, e: E) -> C = C(s.n + e.m)\n  model init(s: C) -> Bool = s.n == bits<16>(0)\n  machine A:\n    state C\n    inputs E\n    init init\n    step step\n  machine B:\n    state C\n    inputs E\n    init init\n    step step\n  model wire(s: C) -> C = C(s.n)\n{models}  refines c:\n    impl A\n    spec B\n    abs wire\n    steps {steps}\n{rows}"
    )
}

/// `m0 <- m1 <- ... <- m<n-1>`, each calling the one below.
fn chain(n: usize) -> String {
    let mut extra = String::from("  model m0(x: C) -> C = x\n");
    for k in 1..n {
        extra.push_str(&format!("  model m{k}(x: C) -> C = m{}(x)\n", k - 1));
    }
    self_refines(&format!("m{}(s)", n - 1), &extra, 1)
}

/// A ladder of `n` arms over `e.m`, ending in `last`.
fn ladder(n: usize, from: usize, arm: &str, last: &str) -> String {
    (from..from + n).fold(last.to_string(), |rest, k| {
        format!("if e.m == bits<16>({k}) then {arm} else {rest}")
    })
}

#[test]
fn the_refused_edits_of_6_4_that_reach_the_solver() {
    let dropped = edit(TWO_CLOCK, HIGH_T_CARRY, "zext<3>(s.hib))");
    let all_boundary = edit(
        TWO_CLOCK,
        "model not_phase(s: Acc2State) -> Bool = not s.phase",
        "model not_phase(s: Acc2State) -> Bool = not ((s.c2 and s.cy) and ((not s.c2) and s.phase))",
    );
    let mut one_clock = edit(TWO_CLOCK, "    steps    2\n", "    steps    1\n");
    for r in ["    ext 2 ext2\n", "    done 2 always2\n", "    obs 2 obs2"] {
        one_clock = edit(&one_clock, r, "");
    }
    run_rows(vec![
        row("high_t ignores c2", dropped, "W0818").saying(&["refine (c)"]),
        row("boundary is true", all_boundary, "W0818").saying(&["refine (b')"]),
        row("steps 1, rows of clock 2 removed", one_clock, "W0818").saying(&["refine (a)"]),
    ]);
}

#[test]
fn discharge() {
    let dropped = edit(TWO_CLOCK, HIGH_T_CARRY, "zext<3>(s.hib))");
    let never_two = edit(
        TWO_CLOCK,
        "model always2(a: AccState, i1: AccIn, i2: AccIn) -> Bool = true",
        "model always2(a: AccState, i1: AccIn, i2: AccIn) -> Bool = false",
    );
    let not_inductive = edit(
        &with_inv("s.phase or s.lo == bits<2>(0)"),
        "s.acc == bits<4>(0)\n",
        "s.acc == bits<4>(0) and s.lo == bits<2>(0)\n",
    );
    run_rows(vec![
        row(
            "inv true at the start, not inductive",
            not_inductive,
            "W0818",
        )
        .saying(&["row `inv/step`", "strengthen `inv`"]),
        row("inv = false", with_inv("false"), "W0820").saying(&["vacuous claim"]),
        row("done 2 = false", never_two, "W0820").saying(&["unreachable clock count"]),
        row(
            "an unreachable conjunct",
            with_inv("not ((s.c2 and s.cy) and ((not s.c2) and s.phase))"),
            "W0820",
        )
        .saying(&["unreachable conjunct"]),
        // The circuit of the wrong document is satisfiable; the right evaluator disagrees.
        row(
            "a SAT model the evaluator does not confirm",
            dropped,
            "W0821",
        )
        .witness(TWO_CLOCK.to_string())
        .saying(&["lowering disagrees with evaluator"]),
        row(
            "the solver answers Unknown at one conflict",
            TWO_CLOCK,
            "W0819",
        )
        .limits(|l| l.hw.max_conflicts = 1)
        .saying(&["conflict budget"]),
    ]);
}

/// A claim with no `inv` has no `inv/base` or `inv/step` row, and its `iface` says so.
#[test]
fn a_claim_with_no_inv_has_no_inv_rows() {
    let r = run(TWO_CLOCK).expect("the claim holds");
    let ids: Vec<&str> = r.rows.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(ids, ["acc_two_clock/init", "acc_two_clock/refine"]);
    let iface = r.rows[1].iface.as_deref().unwrap_or_default();
    assert!(iface.split(',').any(|p| p == "inv=none"), "{iface}");
}

/// The first literal of the first added clause negated (a `d` line deletes, and `0` alone is
/// the empty clause). A proof with no literal is left as it is.
fn flip_one_literal(drat: &mut String) {
    let mut at = 0;
    for line in drat.split_inclusive('\n') {
        if line.starts_with('-') {
            drat.remove(at);
            return;
        }
        if line.starts_with(|c: char| ('1'..='9').contains(&c)) {
            drat.insert(at, '-');
            return;
        }
        at += line.len();
    }
}

/// VER04y 14: a certificate with one flipped literal is W0821, end to end.
#[test]
fn a_certificate_with_one_flipped_literal_is_w0821() {
    let limits = DischargeLimits::default();
    let seen = Cell::new(0usize);
    let claim = |hook: &warrant_machine::discharge::CertificateHook<'_>| {
        warrant_machine::discharge::discharge_document_handing(
            TWO_CLOCK.as_bytes(),
            "acc_two_clock",
            &limits,
            hook,
        )
    };
    // The control: the same seam, the text left alone, is accepted.
    assert!(claim(&|_| seen.set(seen.get() + 1)).is_ok());
    assert!(seen.get() > 0, "no certificate passed the seam");
    let d = claim(&|drat| {
        let before = drat.clone();
        flip_one_literal(drat);
        assert_ne!(*drat, before, "nothing was flipped: {before:?}");
    })
    .expect_err("an altered certificate");
    expect(&d, "W0821", &["certificate rejected"]);
}

/// VER04y 14 "a 1,100-deep chain": where the depths near the bound stand **today**. A chain
/// of 63 models lowers and the evaluator then cannot replay it: issue #24246 tracks the gap.
/// These rows pin the behaviour; a fix of #24246 changes them.
#[test]
fn chains_next_to_the_depth_bound_as_tracked_by_24246() {
    let limits = DischargeLimits::default();
    let got: Vec<String> = [61, 62, 63]
        .into_iter()
        .map(|n| match run_with(&chain(n), "c", &limits) {
            Ok(_) => format!("{n} ok"),
            Err(d) => format!("{n} {d}"),
        })
        .collect();
    assert_eq!(got[0], "61 ok");
    assert_eq!(got[1], "62 ok");
    assert_eq!(
        got[2],
        "63 W0821: the engine cannot run: internal error: the evaluator cannot replay: W0703: RecursionDepthExceeded"
    );
}

/// VER04y 9: `steps` 5 to 8 need the limit raised in the checker and in the driver.
#[test]
fn a_raised_steps_limit_reaches_the_driver() {
    let big = format!("C(s.n + {})", vec!["e.m"; 60].join(" + "));
    let doc = self_refines(&big, "", 8);
    let mut limits = DischargeLimits::default();
    limits.machine.max_steps = 8;
    limits.hw.max_refine_k = 8;
    let d = run_with(&doc, "c", &limits).unwrap_err();
    expect(&d, "W0819", &["unrolling 8 clocks"]);
    // A refutation at `steps 8` comes back confirmed: the checker, the driver and the
    // evaluator, which replays all eight clocks, took the raised limit. The claim is false on
    // purpose (no boundary, so every state in between is one: obligation (b')).
    let d = run_with(&summing(8), "c", &limits).unwrap_err();
    expect(&d, "W0818", &["refine (b')", "inputs[8]"]);
    // Under the default limits the same document is refused by the checker.
    let d = run_with(&summing(8), "c", &DischargeLimits::default()).unwrap_err();
    expect(&d, "W0816", &["outside 1..=4"]);
    // The checker's ceiling still holds.
    limits.machine.max_steps = 9;
    let d = run_with(&doc, "c", &limits).unwrap_err();
    expect(&d, "W0602", &[]);
}

/// A **true** claim that needs `steps` clocks: a phase-counter adder.
///
/// The implementation gathers one input per clock into `part`, adds the whole into `n` on the
/// last clock, and counts the clocks still owed in `left` (0 between instructions, which is the
/// boundary). The first input picks how long the instruction is: `m = k` below `steps` means
/// `k` clocks, anything else means `steps`. The specification adds the sum of those inputs in
/// one step, and `done k` selects the same `k`, so every clock count from 1 to `steps` is
/// reachable and none is a boundary before it ends.
///
/// ```text
///   left = 0, input m   --> total = m,          owed = (if m = k < steps then k else steps) - 1
///   left = j > 0, m     --> total = part + m,   owed = j - 1
///   owed = 0            --> n + total,  part = 0,      left = 0
///   owed > 0            --> n,          part = total,  left = owed
/// ```
///
/// Both sides then add `n` to the same left-associated sum, so the miter is small. (Adding into
/// `n` on every clock is also true, but then the two sides associate the sum differently, and
/// at 5 clocks that miter is past the default conflict budget.)
///
/// The data is 4 bits wide. The unrolled clocks choose their adder through `left`, and at 8
/// bits and wider the certificate of this miter needs more checker work than the default.
///
/// `sabotage` makes the specification forget the last input of the longest instruction, which
/// is false, and only an unrolling of all `steps` clocks can show it.
fn phase_adder(steps: u32, sabotage: bool) -> String {
    let first = (1..steps)
        .rev()
        .fold(format!("bits<4>({})", steps - 1), |rest, k| {
            format!("if e.m == bits<4>({k}) then bits<4>({}) else {rest}", k - 1)
        });
    let mut models = String::new();
    let mut rows = String::new();
    for k in 1..=steps {
        let ins: Vec<String> = (1..=k).map(|j| format!("i{j}: E")).collect();
        let ins = ins.join(", ");
        let added = if sabotage && k == steps { k - 1 } else { k };
        let sum: Vec<String> = (1..=added).map(|j| format!("i{j}.m")).collect();
        let done = if k == steps {
            "true".to_string()
        } else {
            format!("i1.m == bits<4>({k})")
        };
        models.push_str(&format!(
            "  model ext{k}({ins}) -> E = E({})\n",
            sum.join(" + ")
        ));
        models.push_str(&format!("  model done{k}(a: C, {ins}) -> Bool = {done}\n"));
        rows.push_str(&format!("    ext {k} ext{k}\n    done {k} done{k}\n"));
    }
    format!(
        "warrant p v1 profile machine
  record C(n: Bits<4>)
  record P(n: Bits<4>, part: Bits<4>, left: Bits<4>)
  record E(m: Bits<4>)
  model owed(s: P, e: E) -> Bits<4> = (
    if s.left == bits<4>(0) then ({first}) else s.left - bits<4>(1))
  model total(s: P, e: E) -> Bits<4> = if s.left == bits<4>(0) then e.m else s.part + e.m
  model tick(s: P, e: E) -> P = (
    if owed(s, e) == bits<4>(0) then P(s.n + total(s, e), bits<4>(0), bits<4>(0))
    else P(s.n, total(s, e), owed(s, e)))
  model start(s: P) -> Bool = s.n == bits<4>(0) and s.part == bits<4>(0) and s.left == bits<4>(0)
  model add(s: C, e: E) -> C = C(s.n + e.m)
  model zero(s: C) -> Bool = s.n == bits<4>(0)
  model between(s: P) -> Bool = s.left == bits<4>(0) and s.part == bits<4>(0)
  machine A:
    state P
    inputs E
    init start
    step tick
  machine B:
    state C
    inputs E
    init zero
    step add
  model wire(s: P) -> C = C(s.n)
{models}  refines c:
    impl A
    spec B
    abs wire
    boundary between
    control part
    control left
    steps {steps}
{rows}"
    )
}

/// The two halves of a raised `steps`, the checker's and the driver's. The conflict budget of a
/// solve is raised to its ceiling too: at 8 clocks the default 10,000 is not enough.
fn raised(machine: bool, hw: bool) -> DischargeLimits {
    let mut limits = DischargeLimits::default();
    if machine {
        limits.machine.max_steps = 8;
    }
    if hw {
        limits.hw.max_refine_k = 8;
    }
    limits.hw.max_conflicts = 50_000;
    limits
}

/// VER04y 9: above 4 clocks a claim discharges at rung `checked` when both `steps` limits are
/// raised, its sabotaged twin is refuted, and raising one of the two alone is refused by the
/// other side.
#[test]
fn a_claim_above_four_clocks_needs_both_limits_and_is_then_checked() {
    let both = raised(true, true);
    for steps in [5, 8] {
        let report = run_with(&phase_adder(steps, false), "c", &both)
            .unwrap_or_else(|d| panic!("steps {steps}: {d}"));
        assert_eq!(report.rung, hw_proof::Rung::Checked, "steps {steps}");
        let d = run_with(&phase_adder(steps, true), "c", &both).unwrap_err();
        expect(&d, "W0818", &["refine"]);
        // The checker takes it and the driver stops at 4 clocks.
        let d = run_with(&phase_adder(steps, false), "c", &raised(true, false)).unwrap_err();
        expect(&d, "W0819", &[]);
        // The driver would take it and the checker does not.
        let d = run_with(&phase_adder(steps, false), "c", &raised(false, true)).unwrap_err();
        expect(&d, "W0816", &["outside 1..=4"]);
    }
}

#[test]
fn budgets_and_depth() {
    let big = format!("C(s.n + {})", vec!["e.m"; 60].join(" + "));
    let ok = chain(60);
    assert!(run_with(&ok, "c", &DischargeLimits::default()).is_ok());
    // The discouraged way: one ladder in `step` whose last arm calls a second ladder.  The
    // depth of the two together is what the lowering counts.
    let inner = format!(
        "  model inner(s: C, e: E) -> C = {}\n",
        ladder(40, 0, "s", "s")
    );
    let one_ladder = self_refines(&ladder(40, 100, "s", "inner(s, e)"), &inner, 1);
    run_rows(vec![
        row("a chain of 64 models", chain(64), "W0813")
            .claim("c")
            .saying(&["lowering depth"]),
        // As built: the checker's own depth budget refuses first.
        row("a chain of 1,100 models (as built)", chain(1100), "W0602").claim("c"),
        // Under the default limits `steps` is at most 4 (raised limits: the test above).
        row(
            "steps 8 over a large step (as built)",
            self_refines(&big, "", 8),
            "W0816",
        )
        .claim("c"),
        row(
            "steps 4 over a large step: AND gates",
            self_refines(&big, "", 4),
            "W0813",
        )
        .claim("c")
        .limits(|l| l.blast.max_ands = 3000)
        .saying(&["AND gates"]),
        // As built: the unroll's own AND budget is the driver's, so W0819.
        row(
            "steps 4 over a large step: the unroll (as built)",
            self_refines(&big, "", 4),
            "W0819",
        )
        .claim("c")
        .saying(&["unrolling 4 clocks"]),
        row("a one-ladder step", one_ladder, "W0813")
            .claim("c")
            .saying(&["lowering depth"]),
    ]);
}
