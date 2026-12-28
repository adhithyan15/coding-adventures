//! VER04w slice 5, section 13: the differential, its controls and its mutants.
//!
//! This binary has no libtest harness (`harness = false`): it speaks TAP through the
//! TF01 runner and accepts `--sabotage always-pass`.  BUILD runs it a second time
//! under `code/scripts/warrant_negctl.py` in that mode, which turns every verdict into
//! `Pass`; the negative controls below (a mutant that must be killed, a wrong
//! reference that must be noticed) then report `not ok`, which is what the checker
//! requires.  A differential that stays green with a planted fault is a differential
//! that tests nothing.
//!
//! ```text
//!   catalogue/<family>      every model of one operator family, exhaustive or sampled
//!   composites              the hand-written documents of code/specs/hardware/
//!   aggregate/<form>        records and tuples (VER04y 3.6), every form, both backends
//!   random                  256 seeded well-typed models (the seed is in every failure)
//!   mutant/<name>           NEGATIVE: the circuit mutant must be killed by some model
//!   source-mutant/<name>    NEGATIVE: the mutated text must disagree with the evaluator
//!   control/...             NEGATIVE: the guards (vacuity, reference, equivalence) can fail
//! ```
//!
//! Status words (VER04w 17): a run is `exhaustive` (every input) or `sampled` (corners
//! plus seeded random).  The totals are printed at the end.  Nothing here is `proved`.

use std::sync::OnceLock;

use coding_adventures_test_bootstrap::run::{self, Ctx, Suite};
use coding_adventures_test_bootstrap::tfv::Value;
use coding_adventures_test_bootstrap::Verdict;

mod support;
use support::backends::{Mutant, Sabotaged, SabotagedPrimitives};
use support::{aggregates, catalog};
use support::diff::{self, Entry, Prepared, Regime, EXHAUSTIVE_BITS};

/// The run seed.  Printed in every failure message (as part of the per-model seed).
const SEED: u64 = 0x5eed_0004_0b17_5001;

/// How many random models (13.1 item 3).
const RANDOM_MODELS: usize = 256;

fn int(n: usize) -> Value {
    Value::Int(n.to_string())
}

/// The verdict of "there were this many failures, there should be none".
fn none(ctx: &Ctx, failures: &[String]) -> Verdict {
    for f in failures.iter().take(5) {
        eprintln!("# FAIL {f}");
    }
    ctx.deep_equal(&int(failures.len()), &int(0))
}

/// A negative control: `count` is how many faults were found, and finding at least one
/// is the pass.  Under `--sabotage always-pass` the core says `Pass` for `0 == 0`-style
/// checks, so a control that needs a `Fail` reports `not ok`.
fn found(ctx: &Ctx, count: usize, what: &str) -> Verdict {
    match ctx.deep_equal(&int(count.min(1)), &int(0)) {
        Verdict::Fail { .. } => Verdict::Pass,
        Verdict::Pass => Verdict::fail("corpus-mismatch", format!("{what}: no fault was found")),
    }
}

/// The entries the mutants are tried on: every family at small widths (cheap, and the
/// models that kill a mutant are small ones), plus the composites and the nibble ALU.
fn sweep() -> &'static Vec<Prepared> {
    static SWEEP: OnceLock<Vec<Prepared>> = OnceLock::new();
    SWEEP.get_or_init(|| {
        let mut entries: Vec<Entry> = Vec::new();
        for n in [1, 2, 3, 4, 5] {
            entries.extend(catalog::one_operand(n));
            entries.extend(catalog::literals(n));
            entries.extend(catalog::two_operand(n));
        }
        entries.extend(catalog::concats().into_iter().filter(|e| e.id.len() < 14));
        entries.extend(catalog::bool_ops());
        entries.extend(catalog::composites());
        entries.extend(
            aggregates::aggregates()
                .into_iter()
                .filter(|e| !e.id.contains("wide-record")),
        );
        entries.extend(catalog::random(SEED ^ 0x77, 24));
        entries.iter().map(|e| diff::prepare(e, SEED, EXHAUSTIVE_BITS)).collect()
    })
}

fn main() {
    let mut suite = Suite::new();

    // ---- 1. the per-operator catalogue, one test per family -----------------------
    let mut families: Vec<&'static str> = catalog::per_operator().iter().map(|e| e.family).collect();
    families.sort_unstable();
    families.dedup();
    for family in families {
        suite.add(format!("catalogue/{family}"), move |ctx| {
            let mut failures = Vec::new();
            for e in catalog::per_operator().iter().filter(|e| e.family == family) {
                failures.extend(diff::check(e, SEED, EXHAUSTIVE_BITS));
            }
            none(ctx, &failures)
        });
    }

    // ---- 2. composites ---------------------------------------------------------------
    suite.add("composites", |ctx| {
        let mut failures = Vec::new();
        for e in catalog::composites() {
            failures.extend(diff::check(&e, SEED, EXHAUSTIVE_BITS));
        }
        none(ctx, &failures)
    });

    // The nibble ALU, stated on its own: all 512 inputs, both honest backends.
    suite.add("composites/nibble-alu-all-512", |ctx| {
        let mut failures = Vec::new();
        for e in catalog::composites().iter().filter(|e| e.id.contains("nibble-alu")) {
            let p = diff::prepare(e, SEED, EXHAUSTIVE_BITS);
            if p.regime != Regime::Exhaustive || p.n_cases() != 512 {
                failures.push(format!("{}: {} cases, regime {}", p.id, p.n_cases(), p.regime.label()));
            }
            failures.extend(diff::check_prepared(&p));
        }
        none(ctx, &failures)
    });

    // ---- 2b. aggregates (VER04y 14): every form of 3.6, evaluator against circuit --------
    let mut forms: Vec<String> = aggregates::aggregates()
        .iter()
        .map(|e| e.id.split('/').nth(1).expect("shape").to_string())
        .collect();
    forms.sort_unstable();
    forms.dedup();
    for group in forms {
        suite.add(format!("aggregate/{group}"), move |ctx| {
            let mut failures = Vec::new();
            for e in aggregates::aggregates()
                .iter()
                .filter(|e| e.id.split('/').nth(1) == Some(group.as_str()))
            {
                failures.extend(diff::check(e, SEED, EXHAUSTIVE_BITS));
            }
            none(ctx, &failures)
        });
    }

    // ---- 3. seeded random well-typed models ------------------------------------------
    suite.add("random", |ctx| {
        let mut failures = Vec::new();
        for e in catalog::random(SEED, RANDOM_MODELS) {
            for f in diff::check(&e, SEED, EXHAUSTIVE_BITS) {
                failures.push(format!("{f}\n  model: {}", e.src.trim()));
            }
        }
        none(ctx, &failures)
    });

    // ---- 4. circuit mutants: each must be killed by at least one model ----------------
    for mutant in Mutant::ALL {
        suite.add(format!("mutant/{}", mutant.name()), move |ctx| {
            let killer = sweep().iter().find(|p| diff::killed_by(p, mutant));
            if let Some(p) = killer {
                eprintln!("# mutant {} killed by {}", mutant.name(), p.id);
            }
            found(ctx, usize::from(killer.is_some()), mutant.name())
        });
    }

    // ---- 5. source mutants ------------------------------------------------------------
    for (id, original, mutated, what) in catalog::source_mutants()
        .into_iter()
        .chain(aggregates::source_mutants())
    {
        suite.add(format!("source-mutant/{id}"), move |ctx| {
            let e = Entry {
                id: format!("source-mutant/{id}"),
                family: "source-mutant",
                src: original.clone(),
                model: "f".to_string(),
                reference: None,
                expect_const: None,
            };
            let p = diff::prepare(&e, SEED, EXHAUSTIVE_BITS);
            // the evaluator ran the ORIGINAL text; the circuit is built from the MUTANT
            let run = diff::build(diff::primary(), &mutated, "f")
                .map(|(aig, _args, out)| diff::compare(&p, &aig, &out))
                .unwrap_or_else(|e| panic!("{what}: the mutant did not lower: {e}"));
            found(ctx, run.mismatches, what)
        });
    }

    // ---- 6. the guards can fail --------------------------------------------------------
    // 6a. a wrong "constant bits" claim is reported (vacuity guard, 13.3 item 5).
    suite.add("control/vacuity-guard-sees-a-wrong-constant-mask", |ctx| {
        let mut e = catalog::one_operand(4).into_iter().find(|e| e.id == "zext/n4/m8").expect("zext");
        e.expect_const = Some(0); // zext's high bits ARE constant; claiming otherwise must fail
        found(ctx, diff::check(&e, SEED, EXHAUSTIVE_BITS).len(), "constant mask")
    });
    // 6b. a wrong third witness is reported (13.1: the u128 closure).
    suite.add("control/third-witness-sees-a-wrong-reference", |ctx| {
        let mut e = catalog::two_operand(4).into_iter().find(|e| e.id == "add/n4").expect("add");
        e.reference = Some(Box::new(|v| (v[0] + v[1] + 1) % 16));
        found(ctx, diff::check(&e, SEED, EXHAUSTIVE_BITS).len(), "reference")
    });
    // 6c. the case count is asserted: an under-sized exhaustive run is reported.
    suite.add("control/case-count-is-asserted", |ctx| {
        let e = catalog::two_operand(2).into_iter().find(|e| e.id == "add/n2").expect("add");
        let mut p = diff::prepare(&e, SEED, EXHAUSTIVE_BITS);
        let n = p.param_widths.len();
        p.expected.pop();
        p.assignments.truncate(p.assignments.len() - n);
        found(ctx, diff::check_prepared(&p).len(), "case count")
    });
    // 6d. a mutant that hash-conses into the primary is "equivalent", never "killed"
    // (13.3 item 3): `shl` off by one does nothing to a model with no shift.
    suite.add("control/equivalent-mutant-is-not-killed", |ctx| {
        let p = sweep().iter().find(|p| p.id == "add/n4").expect("add/n4");
        let killed = diff::killed_by(p, Mutant::ShlOffByOne);
        // POSITIVE: the equivalent mutant is not killed.  (Under sabotage this passes.)
        ctx.deep_equal(&Value::Bool(killed), &Value::Bool(false))
    });
    // 6f. a mutant of a PRIMITIVE is seen through the trait's default bodies and not
    // through the overriding backend (L3): `slice` off by one changes `bit` only where
    // `bit` is the default body.  This is why `killed_by` tries both shapes.
    suite.add("control/default-body-mutant-is-seen-by-the-primitives-wrapper-only", |ctx| {
        let p = sweep().iter().find(|p| p.id == "bit/n2/i0").expect("bit/n2/i0");
        let through_defaults = diff::run_on(p, SabotagedPrimitives::new(diff::primary(), Some(Mutant::SliceOffByOne)))
            .expect("lowers")
            .mismatches;
        let through_overrides = diff::run_on(p, Sabotaged::new(diff::primary(), Some(Mutant::SliceOffByOne)))
            .expect("lowers")
            .mismatches;
        let a = ctx.deep_equal(&Value::Bool(through_defaults > 0), &Value::Bool(true));
        let b = ctx.deep_equal(&Value::Bool(through_overrides == 0), &Value::Bool(true));
        if matches!(a, Verdict::Pass) { b } else { a }
    });
    // 6e. the labels are only "exhaustive" and "sampled".
    suite.add("control/labels", |ctx| {
        ctx.deep_equal(
            &Value::Text(format!("{} {}", Regime::Exhaustive.label(), Regime::Sampled.label())),
            &Value::Text("exhaustive sampled".to_string()),
        )
    });

    let code = run::main(&suite);
    let t = diff::tally();
    println!(
        "# differential: exhaustive {} models / {} cases; sampled {} models / {} cases (seed {SEED:#x})",
        t.exhaustive_models, t.exhaustive_cases, t.sampled_models, t.sampled_cases
    );
    std::process::exit(code);
}
